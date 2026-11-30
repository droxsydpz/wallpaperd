use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};
use wp_protocol::client::{is_running, request};
use wp_protocol::{Fit, PluginInfo, Request, Status, Wallpaper};

const USAGE: &str = "\
wallpaperctl: change your wallpapers from the command line

USAGE:
  wallpaperctl set <source> [options]   put something on your desktop
      -m, --monitor <N|all|ID>          which monitor (all of them if you leave it out)
      -p, --plugin <name>               pick who shows it: image, slideshow, color or a plugin
      -f, --fit <mode>                  fill, fit, stretch, center, tile or span
      -o, --option <key=value>          an extra setting; use it as many times as you like
  wallpaperctl clear [-m <N|all|ID>]    take a wallpaper off
  wallpaperctl status [--json]          what's on each monitor right now
  wallpaperctl plugins                  the plugins you have installed
  wallpaperctl pause | resume           pause or resume every live wallpaper
  wallpaperctl reload                   pick up config edits and new plugins
  wallpaperctl start | quit             start or stop wallpaperd
  wallpaperctl autostart <on|off>       start wallpaperd when you sign in
  wallpaperctl log [-n <lines>]         see what wallpaperd has been up to

WHAT YOU CAN SHOW:
  a picture (jpg, png, bmp, webp, ...)    Windows draws it, so it costs nothing
  a folder of pictures                    a slideshow (-o interval=600 -o shuffle=true)
  a colour like #1e1e2e                   a plain background
  a video, a web page, a URL...           handled by a plugin (see `wallpaperctl plugins`)
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let Some(cmd) = args.first() else {
        print!("{USAGE}");
        return Ok(());
    };
    let rest = &args[1..];
    match cmd.as_str() {
        "set" => cmd_set(rest),
        "clear" => {
            let monitor = flag_value(rest, &["-m", "--monitor"]).unwrap_or_else(|| "all".into());
            send(Request::Clear { monitor }).map(drop)
        }
        "status" => cmd_status(rest.iter().any(|a| a == "--json")),
        "plugins" => cmd_plugins(),
        "pause" => send(Request::Pause).map(drop),
        "resume" => send(Request::Resume).map(drop),
        "reload" => send(Request::Reload).map(drop),
        "quit" | "stop" => send(Request::Quit).map(drop),
        "start" => cmd_start(),
        "autostart" => cmd_autostart(rest.first().map(String::as_str)),
        "log" => cmd_log(flag_value(rest, &["-n"]).and_then(|n| n.parse().ok()).unwrap_or(40)),
        "-h" | "--help" | "help" => {
            print!("{USAGE}");
            Ok(())
        }
        other => Err(format!("unknown command '{other}' (try --help)")),
    }
}

fn send(req: Request) -> Result<serde_json::Value, String> {
    let resp = request(&req).map_err(|e| e.to_string())?;
    if resp.ok {
        Ok(resp.data)
    } else {
        Err(resp.error.unwrap_or_else(|| "unknown error".into()))
    }
}

fn flag_value(args: &[String], names: &[&str]) -> Option<String> {
    args.windows(2).find(|w| names.contains(&w[0].as_str())).map(|w| w[1].clone())
}

fn cmd_set(args: &[String]) -> Result<(), String> {
    let mut source = None;
    let mut monitor = "all".to_string();
    let mut wp = Wallpaper::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().cloned().ok_or_else(|| format!("missing value for {a}"));
        match a.as_str() {
            "-m" | "--monitor" => monitor = val()?,
            "-p" | "--plugin" => wp.plugin = Some(val()?),
            "-f" | "--fit" => {
                let v = val()?;
                wp.fit = Some(Fit::parse(&v).ok_or_else(|| format!("unknown fit '{v}'"))?);
            }
            "-o" | "--option" => {
                let v = val()?;
                let (k, v) = v.split_once('=').ok_or("options look like key=value")?;
                wp.options.insert(k.trim().into(), v.trim().into());
            }
            s if source.is_none() && !s.starts_with('-') => source = Some(s.to_string()),
            s => return Err(format!("unexpected argument '{s}'")),
        }
    }
    let source = source.ok_or("set needs a source (try --help)")?;
    wp.source = absolutize(&source);
    send(Request::Set { monitor, wallpaper: wp }).map(drop)
}

/// The daemon has its own working directory, so send absolute paths.
fn absolutize(src: &str) -> String {
    if src.contains("://") || src.starts_with('#') {
        return src.to_string();
    }
    std::path::absolute(src).map(|p| p.display().to_string()).unwrap_or_else(|_| src.to_string())
}

fn cmd_status(json: bool) -> Result<(), String> {
    let data = send(Request::Status)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&data).unwrap_or_default());
        return Ok(());
    }
    let s: Status = serde_json::from_value(data).map_err(|e| e.to_string())?;
    println!("wallpaperd {}{}", s.version, if s.paused { "  [paused]" } else { "" });
    println!("autostart: {}", if s.autostart { "on" } else { "off" });
    println!("config:    {}", s.config_path);
    for m in &s.monitors {
        println!();
        println!("monitor {}  {}x{} at {},{}", m.index, m.width, m.height, m.x, m.y);
        println!("  id:     {}", m.id);
        println!("  kind:   {}  ({})", m.kind, m.state);
        if let Some(w) = &m.wallpaper {
            println!("  source: {}", w.source);
            if !w.options.is_empty() {
                let opts: Vec<String> = w.options.iter().map(|(k, v)| format!("{k}={v}")).collect();
                println!("  opts:   {}", opts.join(" "));
            }
        }
    }
    Ok(())
}

fn cmd_plugins() -> Result<(), String> {
    let data = send(Request::Plugins)?;
    let plugins: Vec<PluginInfo> = serde_json::from_value(data).map_err(|e| e.to_string())?;
    if plugins.is_empty() {
        println!("no plugins installed");
    }
    for p in plugins {
        let m = &p.manifest;
        println!("{} {}  {}", m.name, m.version, m.description);
        if !m.extensions.is_empty() {
            println!("    files:   {}", m.extensions.join(", "));
        }
        if !m.schemes.is_empty() {
            println!("    urls:    {}", m.schemes.join(", "));
        }
        println!("    path:    {}", p.dir);
    }
    Ok(())
}

fn daemon_exe() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let d = exe.with_file_name("wallpaperd.exe");
    if d.is_file() {
        Ok(d)
    } else {
        Err(format!("wallpaperd.exe not found next to {}", exe.display()))
    }
}

fn cmd_start() -> Result<(), String> {
    if is_running() {
        println!("already running");
        return Ok(());
    }
    const DETACHED_PROCESS: u32 = 0x8;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
    std::process::Command::new(daemon_exe()?)
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .map_err(|e| e.to_string())?;
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(5) {
        if is_running() {
            println!("started");
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("daemon did not come up; see `wallpaperctl log`".into())
}

fn cmd_autostart(arg: Option<&str>) -> Result<(), String> {
    let flag = match arg {
        Some("on") => "--install",
        Some("off") => "--uninstall",
        _ => return Err("usage: wallpaperctl autostart <on|off>".into()),
    };
    let ok = std::process::Command::new(daemon_exe()?).arg(flag).status().map_err(|e| e.to_string())?.success();
    if ok {
        println!("autostart {}", arg.unwrap_or_default());
        Ok(())
    } else {
        Err("could not change the Run registry key".into())
    }
}

fn cmd_log(n: usize) -> Result<(), String> {
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA not set")?)
        .join("wallpaperd")
        .join("wallpaperd.log");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let lines: Vec<&str> = text.lines().collect();
    for l in &lines[lines.len().saturating_sub(n)..] {
        println!("{l}");
    }
    Ok(())
}
