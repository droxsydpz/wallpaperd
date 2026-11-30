//! Video wallpaper plugin: runs mpv embedded in the host window (`--wid`) and
//! drives it over mpv's JSON IPC pipe for pause/resume.

#![windows_subsystem = "windows"]

use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;
use wp_protocol::plugin::{emit, spawn_command_reader, HostCommand, PluginArgs, PluginEvent};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn main() {
    let args = match PluginArgs::from_env() {
        Ok(a) => a,
        Err(e) => return fail(&e),
    };
    let ipc = format!(r"\\.\pipe\wallpaperd-mpv-{}", std::process::id());
    let mut mpv = match start_mpv(&args, &ipc) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    emit(&PluginEvent::Ready);

    let (tx, rx) = mpsc::channel();
    spawn_command_reader(move |c| {
        let _ = tx.send(c);
    });

    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(HostCommand::Pause) => mpv_set(&ipc, "pause", "true"),
            Ok(HostCommand::Resume) => mpv_set(&ipc, "pause", "false"),
            Ok(HostCommand::Resize { .. }) => {} // mpv follows the window size itself
            Ok(HostCommand::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if let Ok(Some(status)) = mpv.try_wait() {
            fail(&format!("mpv exited ({status})"));
            std::process::exit(1);
        }
    }
    let _ = mpv.kill();
    let _ = mpv.wait();
}

fn fail(msg: &str) {
    eprintln!("{msg}");
    emit(&PluginEvent::Error { message: msg.to_string() });
}

fn find_mpv(args: &PluginArgs) -> PathBuf {
    if let Some(p) = args.option("mpv_path") {
        return PathBuf::from(p);
    }
    let mut cands = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        cands.push(dir.join("mpv.exe"));
        cands.push(dir.join("mpv").join("mpv.exe"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        cands.extend(std::env::split_paths(&path).map(|d| d.join("mpv.exe")));
    }
    // Where the common installers put it. These matter because the daemon's PATH is
    // whatever it was at login, so an mpv installed since then isn't on it yet.
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    for (var, rel) in [
        ("ProgramFiles", r"MPV Player\mpv.exe"), // winget shinchiro.mpv
        ("ProgramFiles", r"mpv\mpv.exe"),
        ("LOCALAPPDATA", r"Programs\mpv\mpv.exe"),
        ("LOCALAPPDATA", r"Microsoft\WinGet\Links\mpv.exe"),
        ("USERPROFILE", r"scoop\apps\mpv\current\mpv.exe"),
        ("USERPROFILE", r"scoop\shims\mpv.exe"),
        ("ProgramData", r"chocolatey\bin\mpv.exe"),
    ] {
        if let Some(base) = env(var) {
            cands.push(base.join(rel));
        }
    }
    cands.into_iter().find(|p| p.is_file()).unwrap_or_else(|| PathBuf::from("mpv.exe"))
}

fn is_url(s: &str) -> bool {
    s.split_once("://").is_some_and(|(scheme, _)| scheme.len() > 1 && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)))
}

/// yt-dlp: next to this plugin (where releases put it), then the usual install places.
fn find_ytdlp(args: &PluginArgs) -> Option<PathBuf> {
    if let Some(p) = args.option("ytdl_path") {
        return Some(PathBuf::from(p));
    }
    let mut cands = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        cands.push(dir.join("yt-dlp.exe"));
        cands.push(dir.join("mpv").join("yt-dlp.exe"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        cands.extend(std::env::split_paths(&path).map(|d| d.join("yt-dlp.exe")));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        cands.push(PathBuf::from(local).join(r"Microsoft\WinGet\Links\yt-dlp.exe"));
    }
    cands.into_iter().find(|p| p.is_file())
}

fn start_mpv(a: &PluginArgs, ipc: &str) -> Result<Child, String> {
    let mute = a.flag("mute", true);
    let mut argv = vec![
        format!("--wid={}", a.hwnd),
        format!("--input-ipc-server={ipc}"),
        "--loop-file=inf".into(),
        "--no-osc".into(),
        "--no-osd-bar".into(),
        "--osd-level=0".into(),
        "--no-input-default-bindings".into(),
        "--input-cursor=no".into(),
        "--input-vo-keyboard=no".into(),
        "--cursor-autohide=always".into(),
        "--force-window=yes".into(),
        "--idle=no".into(),
        "--no-terminal".into(),
        "--msg-level=all=error".into(),
        "--background-color=#000000".into(),
        "--framedrop=vo".into(),
        format!("--hwdec={}", a.option("hwdec").unwrap_or("auto-safe")),
        // mpv's extras (on-screen controller, stats, console, menus...) each load a Lua
        // script with its own thread, and a wallpaper never shows them. Each has its own
        // switch; --load-scripts only covers user scripts.
        "--load-scripts=no".into(),
        "--load-stats-overlay=no".into(),
        "--load-console=no".into(),
        "--load-positioning=no".into(),
        "--load-select=no".into(),
        "--load-commands=no".into(),
        "--load-auto-profiles=no".into(),
        "--load-context-menu=no".into(),
        format!("--mute={}", if mute { "yes" } else { "no" }),
        format!("--volume={}", a.option("volume").unwrap_or("50")),
        format!("--speed={}", a.option("speed").unwrap_or("1.0")),
    ];
    if mute {
        // Don't decode audio or open an audio device at all. Unmuting restarts mpv
        // (option changes respawn the plugin), so nothing is lost.
        argv.push("--aid=no".into());
    }
    if is_url(&a.source) {
        // Web links (YouTube, Twitch, live streams...) go through yt-dlp, which finds the
        // actual video. Ask for no more than the monitor's height, and skip the audio
        // track entirely while muted.
        argv.push("--ytdl=yes".into());
        if let Some(ytdl) = find_ytdlp(a) {
            argv.push(format!("--script-opts=ytdl_hook-ytdl_path={}", ytdl.display()));
        }
        let h = a.height.max(360);
        argv.push(if mute {
            format!("--ytdl-format=bestvideo[height<=?{h}]/best[height<=?{h}]/best")
        } else {
            format!("--ytdl-format=bestvideo[height<=?{h}]+bestaudio/best[height<=?{h}]/best")
        });
    } else {
        argv.push("--ytdl=no".into());
    }
    match a.option("fit").unwrap_or("fill") {
        "fit" => {}
        "stretch" => argv.push("--keepaspect=no".into()),
        _ => argv.push("--panscan=1.0".into()),
    }
    if let Some(extra) = a.option("mpv_args") {
        argv.extend(extra.split_whitespace().map(String::from));
    }
    argv.push("--".into());
    argv.push(a.source.clone());

    let exe = find_mpv(a);
    Command::new(&exe)
        .args(&argv)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("can't start {} ({e}). Install mpv (winget install shinchiro.mpv) or set -o mpv_path=...", exe.display()))
}

/// One short connection per command: write it, read mpv's reply line, disconnect.
/// (Keeping a connection open would need a reader for the replies mpv sends.)
fn mpv_set(ipc: &str, prop: &str, value: &str) {
    let cmd = format!("{{\"command\":[\"set_property\",\"{prop}\",{value}]}}\n");
    for _ in 0..30 {
        if let Ok(mut p) = std::fs::OpenOptions::new().read(true).write(true).open(ipc) {
            if p.write_all(cmd.as_bytes()).is_ok() {
                let mut reply = String::new();
                let _ = BufReader::new(p).read_line(&mut reply);
                return;
            }
        }
        // mpv creates the pipe shortly after starting.
        std::thread::sleep(Duration::from_millis(100));
    }
    eprintln!("could not reach mpv IPC at {ipc}");
}
