//! Plugin discovery and plugin processes.
//!
//! Every plugin runs as its own process, assigned to a Job Object that kills it when
//! the daemon exits, even if the daemon crashes. A crashing plugin can't take the
//! daemon down, and the daemon only pays for plugins that are actually in use.

use crate::events::{MainMsg, Waker};
use crate::log;
use crate::shellwp::Monitor;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::*;
use wp_protocol::plugin::{HostCommand, PluginEvent, OPTIONS_ENV};
use wp_protocol::{Manifest, PluginInfo, PluginProtocol, Wallpaper};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Wallpapers yield to whatever you're actually using. Children (mpv, WebView2's
/// browser processes) inherit below-normal priority from the plugin.
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

#[derive(Default)]
pub struct Registry {
    pub plugins: Vec<PluginInfo>,
}

impl Registry {
    /// Scan each dir for `*/plugin.toml`. Later dirs override earlier ones by name.
    pub fn scan(dirs: &[PathBuf]) -> Registry {
        let mut plugins: Vec<PluginInfo> = Vec::new();
        for dir in dirs {
            let Ok(entries) = std::fs::read_dir(dir) else { continue };
            for e in entries.flatten() {
                let manifest_path = e.path().join("plugin.toml");
                let Ok(text) = std::fs::read_to_string(&manifest_path) else { continue };
                match toml::from_str::<Manifest>(&text) {
                    Ok(m) => {
                        log!("plugin '{}' found in {}", m.name, e.path().display());
                        plugins.retain(|p| !p.manifest.name.eq_ignore_ascii_case(&m.name));
                        plugins.push(PluginInfo { manifest: m, dir: e.path().display().to_string() });
                    }
                    Err(err) => log!("bad manifest {}: {err}", manifest_path.display()),
                }
            }
        }
        plugins.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
        Registry { plugins }
    }

    pub fn by_name(&self, name: &str) -> Option<&PluginInfo> {
        self.plugins.iter().find(|p| p.manifest.name.eq_ignore_ascii_case(name))
    }

    pub fn by_extension(&self, ext: &str) -> Option<&PluginInfo> {
        self.plugins.iter().find(|p| p.manifest.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)))
    }

    pub fn by_host(&self, host: &str) -> Option<&PluginInfo> {
        let host = host.to_ascii_lowercase();
        self.plugins.iter().find(|p| {
            p.manifest.hosts.iter().any(|h| {
                let h = h.to_ascii_lowercase();
                host == h || host.ends_with(&format!(".{h}"))
            })
        })
    }

    pub fn by_scheme(&self, scheme: &str) -> Option<&PluginInfo> {
        self.plugins.iter().find(|p| p.manifest.schemes.iter().any(|s| s.eq_ignore_ascii_case(scheme)))
    }
}

/// Kills every process assigned to it when the daemon exits.
pub struct Job(HANDLE);

impl Job {
    pub fn new() -> Job {
        unsafe {
            let h = CreateJobObjectW(None, windows::core::PCWSTR::null()).unwrap_or_default();
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let _ = SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of_val(&info) as u32,
            );
            Job(h)
        }
    }

    fn assign(&self, child: &Child) {
        unsafe {
            if let Err(e) = AssignProcessToJobObject(self.0, HANDLE(child.as_raw_handle())) {
                log!("could not add plugin to job object: {e}");
            }
        }
    }
}

/// A running plugin process.
pub struct Running {
    pub gen: u64,
    pub ready: bool,
    child: Child,
    stdin: Option<ChildStdin>,
}

impl Running {
    pub fn send(&mut self, cmd: &HostCommand) {
        if let Some(stdin) = &mut self.stdin {
            let mut line = serde_json::to_string(cmd).unwrap_or_default();
            line.push('\n');
            if stdin.write_all(line.as_bytes()).and_then(|_| stdin.flush()).is_err() {
                self.stdin = None;
            }
        }
    }

    /// Ask the plugin to quit, then kill it if it hasn't after a grace period.
    /// Runs off the main thread; `then` is posted back once the process is gone.
    pub fn stop(mut self, waker: Waker, then: MainMsg) {
        self.send(&HostCommand::Shutdown);
        drop(self.stdin.take());
        let mut child = self.child;
        spawn_small(move || {
            wait_or_kill(&mut child, Duration::from_millis(1500));
            waker.send(then);
        });
    }

    /// Synchronous variant used at daemon shutdown.
    pub fn stop_now(mut self) {
        self.send(&HostCommand::Shutdown);
        drop(self.stdin.take());
        wait_or_kill(&mut self.child, Duration::from_millis(800));
    }
}

fn wait_or_kill(child: &mut Child, grace: Duration) {
    let deadline = Instant::now() + grace;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return;
            }
        }
    }
}

fn spawn_small(f: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(f);
}

pub struct Spawner {
    pub job: Job,
    pub waker: Waker,
    pub next_gen: u64,
}

impl Spawner {
    pub fn spawn(&mut self, info: &PluginInfo, wp: &Wallpaper, host: HWND, m: &Monitor) -> Result<Running, String> {
        let man = &info.manifest;
        let dir = Path::new(&info.dir);
        let exe = resolve_exec(dir, &man.exec);
        let (w, h) = (m.rect.right - m.rect.left, m.rect.bottom - m.rect.top);
        let vars = [
            ("{hwnd}", (host.0 as isize).to_string()),
            ("{width}", w.to_string()),
            ("{height}", h.to_string()),
            ("{source}", wp.source.clone()),
            ("{monitor}", m.index.to_string()),
            ("{plugin_dir}", info.dir.clone()),
        ];
        let default_args = [
            "--hwnd", "{hwnd}", "--width", "{width}", "--height", "{height}", "--source", "{source}", "--monitor",
            "{monitor}",
        ];
        let templates: Vec<String> = match &man.args {
            Some(a) => a.clone(),
            None => default_args.iter().map(|s| s.to_string()).collect(),
        };
        let args: Vec<String> = templates
            .iter()
            .map(|t| vars.iter().fold(t.clone(), |acc, (k, v)| acc.replace(k, v)))
            .collect();

        let mut options = wp.options.clone();
        if let Some(fit) = wp.fit {
            options.entry("fit".into()).or_insert_with(|| fit.as_str().into());
        }

        let stdio = man.protocol == PluginProtocol::Stdio;
        let mut child = Command::new(&exe)
            .args(&args)
            .current_dir(dir)
            .env(OPTIONS_ENV, serde_json::to_string(&options).unwrap_or_default())
            .stdin(if stdio { Stdio::piped() } else { Stdio::null() })
            .stdout(if stdio { Stdio::piped() } else { Stdio::null() })
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
            .spawn()
            .map_err(|e| format!("failed to start {}: {e}", exe.display()))?;
        self.job.assign(&child);

        self.next_gen += 1;
        let gen = self.next_gen;
        let tag = format!("[{}#{}]", man.name, m.index);
        log!("{tag} started pid {} ({})", child.id(), exe.display());

        // stderr -> log
        if let Some(err) = child.stderr.take() {
            let tag = tag.clone();
            spawn_small(move || {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    log!("{tag} {line}");
                }
            });
        }

        // stdout events, then wait for exit.
        let stdout = child.stdout.take();
        let proc = unsafe {
            OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, child.id())
                .map(|h| h.0 as isize)
                .unwrap_or(0)
        };
        let waker = self.waker.clone();
        spawn_small(move || {
            if let Some(out) = stdout {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    match serde_json::from_str::<PluginEvent>(&line) {
                        Ok(event) => waker.send(MainMsg::Plugin { gen, event }),
                        Err(_) => log!("{tag} stdout: {line}"),
                    }
                }
            }
            let mut code = None;
            if proc != 0 {
                unsafe {
                    let h = HANDLE(proc as *mut _);
                    WaitForSingleObject(h, INFINITE);
                    let mut c = 0u32;
                    if GetExitCodeProcess(h, &mut c).is_ok() {
                        code = Some(c);
                    }
                    let _ = CloseHandle(h);
                }
            }
            waker.send(MainMsg::Exited { gen, code });
        });

        let stdin = child.stdin.take();
        Ok(Running { gen, ready: !stdio, child, stdin })
    }
}

fn resolve_exec(dir: &Path, exec: &str) -> PathBuf {
    let p = Path::new(exec);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    for cand in [dir.join(p), dir.join(p).with_extension("exe")] {
        if cand.is_file() {
            return cand;
        }
    }
    p.to_path_buf() // let Windows search PATH
}
