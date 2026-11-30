//! Minimal SDK for plugins written in Rust.
//!
//! The daemon creates a borderless window covering one monitor, inside the desktop
//! layer behind the icons, and launches the plugin with:
//!
//! ```text
//! plugin.exe --hwnd <HWND> --width <px> --height <px> --source <path-or-url> --monitor <index>
//! ```
//!
//! Options from the config arrive as a JSON object in the `WALLPAPERD_OPTIONS`
//! environment variable. The plugin renders into a child window of `hwnd` (or into
//! `hwnd` directly) and must keep pumping window messages.
//!
//! The daemon writes [`HostCommand`]s to the plugin's stdin, one JSON object per line.
//! The plugin may write [`PluginEvent`]s to stdout. stderr goes to the daemon log.
//! When stdin closes, the plugin should exit.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};

pub const OPTIONS_ENV: &str = "WALLPAPERD_OPTIONS";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum HostCommand {
    /// Stop rendering (a fullscreen app covers the monitor, the session is locked, ...).
    Pause,
    Resume,
    /// The host window changed size.
    Resize { width: i32, height: i32 },
    /// Exit now. The daemon kills the process if it's still alive shortly after.
    Shutdown,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum PluginEvent {
    Ready,
    Error { message: String },
    Log { message: String },
}

#[derive(Debug, Clone, Default)]
pub struct PluginArgs {
    pub hwnd: isize,
    pub width: i32,
    pub height: i32,
    pub source: String,
    pub monitor: usize,
    pub options: BTreeMap<String, String>,
}

impl PluginArgs {
    /// Parse the standard arguments and `WALLPAPERD_OPTIONS`.
    pub fn from_env() -> Result<Self, String> {
        let mut a = PluginArgs::default();
        let mut it = std::env::args().skip(1);
        while let Some(flag) = it.next() {
            let mut val = || it.next().ok_or_else(|| format!("missing value for {flag}"));
            match flag.as_str() {
                "--hwnd" => a.hwnd = val()?.parse().map_err(|_| "bad --hwnd")?,
                "--width" => a.width = val()?.parse().map_err(|_| "bad --width")?,
                "--height" => a.height = val()?.parse().map_err(|_| "bad --height")?,
                "--source" => a.source = val()?,
                "--monitor" => a.monitor = val()?.parse().map_err(|_| "bad --monitor")?,
                _ => {} // ignore unknown flags for forward compatibility
            }
        }
        if a.hwnd == 0 {
            return Err("--hwnd is required".into());
        }
        if let Ok(json) = std::env::var(OPTIONS_ENV) {
            a.options = serde_json::from_str(&json).unwrap_or_default();
        }
        Ok(a)
    }

    pub fn option(&self, key: &str) -> Option<&str> {
        self.options.get(key).map(String::as_str)
    }

    /// Boolean option: `true/1/yes/on` (any case) is true.
    pub fn flag(&self, key: &str, default: bool) -> bool {
        match self.option(key) {
            Some(v) => matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on"),
            None => default,
        }
    }
}

/// Read host commands from stdin on a background thread and hand each one to `f`.
/// EOF on stdin (the daemon went away) is delivered as [`HostCommand::Shutdown`].
pub fn spawn_command_reader<F>(f: F) -> std::thread::JoinHandle<()>
where
    F: Fn(HostCommand) + Send + 'static,
{
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<HostCommand>(&line) {
                Ok(HostCommand::Shutdown) => break,
                Ok(cmd) => f(cmd),
                Err(e) => eprintln!("ignoring bad host command {line:?}: {e}"),
            }
        }
        f(HostCommand::Shutdown);
    })
}

/// Send an event to the daemon.
pub fn emit(ev: &PluginEvent) {
    if let Ok(s) = serde_json::to_string(ev) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{s}");
        let _ = out.flush();
    }
}
