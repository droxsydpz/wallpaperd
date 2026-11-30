//! Shared types for `wallpaperd`.
//!
//! * [`Request`] / [`Response`]: the control protocol spoken over the named pipe
//!   [`PIPE_NAME`] (one JSON object per line, one request per connection).
//! * [`Manifest`]: the `plugin.toml` a plugin ships with.
//! * [`plugin`]: a tiny SDK for writing plugins in Rust.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod client;
pub mod plugin;

/// Named pipe the daemon listens on.
pub const PIPE_NAME: &str = r"\\.\pipe\wallpaperd";

/// How a static image is laid out on the monitor.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    #[default]
    Fill,
    Fit,
    Stretch,
    Center,
    Tile,
    Span,
}

impl Fit {
    pub const ALL: [Fit; 6] = [Fit::Fill, Fit::Fit, Fit::Stretch, Fit::Center, Fit::Tile, Fit::Span];

    pub fn as_str(self) -> &'static str {
        match self {
            Fit::Fill => "fill",
            Fit::Fit => "fit",
            Fit::Stretch => "stretch",
            Fit::Center => "center",
            Fit::Tile => "tile",
            Fit::Span => "span",
        }
    }

    pub fn parse(s: &str) -> Option<Fit> {
        Fit::ALL.into_iter().find(|f| f.as_str().eq_ignore_ascii_case(s))
    }
}

/// A wallpaper assignment.
///
/// `source` is a file, a folder (slideshow, or a web wallpaper folder with `index.html`),
/// a URL, or a colour like `#1e1e2e`. `plugin` forces a specific handler; otherwise the
/// daemon picks one from the source's extension or URL scheme.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct Wallpaper {
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<Fit>,
    /// Free-form options forwarded to the handler (e.g. `interval = "300"` for slideshows,
    /// `mute = "false"` for video).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
}

/// When live wallpapers are paused automatically.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PauseWhen {
    /// Never pause live wallpapers.
    Never,
    /// Pause a monitor's wallpaper when the focused window is fullscreen on it.
    Fullscreen,
    /// Pause when any window is maximized or fullscreen on the monitor.
    #[default]
    Maximized,
    /// Pause whenever any application window has focus on the monitor.
    Focused,
}

/// Daemon behaviour: the `[general]` table of the config.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Settings {
    #[serde(default)]
    pub pause_when: PauseWhen,
    #[serde(default = "yes")]
    pub pause_on_battery: bool,
    #[serde(default = "yes")]
    pub pause_on_lock: bool,
    /// Show an icon in the notification area while wallpaperd is running.
    #[serde(default = "yes")]
    pub tray_icon: bool,
}

fn yes() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Settings { pause_when: PauseWhen::default(), pause_on_battery: true, pause_on_lock: true, tray_icon: true }
    }
}

/// Control requests. `monitor` is `"all"`, a monitor index (`"0"`), or a device path.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Request {
    Status,
    Plugins,
    Set { monitor: String, wallpaper: Wallpaper },
    Clear { monitor: String },
    Pause,
    Resume,
    /// Re-read the config file and rescan plugins.
    Reload,
    Autostart { enabled: bool },
    /// Change daemon behaviour; saved to the config.
    SetSettings { settings: Settings },
    Quit,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Response {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub data: serde_json::Value,
}

impl Response {
    pub fn ok() -> Self {
        Response { ok: true, ..Default::default() }
    }
    pub fn data<T: Serialize>(data: &T) -> Self {
        Response { ok: true, error: None, data: serde_json::to_value(data).unwrap_or_default() }
    }
    pub fn err(msg: impl Into<String>) -> Self {
        Response { ok: false, error: Some(msg.into()), data: serde_json::Value::Null }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Status {
    pub version: String,
    /// Paused by the user (`wallpaperctl pause`).
    pub paused: bool,
    pub autostart: bool,
    pub config_path: String,
    pub plugin_dirs: Vec<String>,
    pub monitors: Vec<MonitorStatus>,
    #[serde(default)]
    pub settings: Settings,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct MonitorStatus {
    pub index: usize,
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub wallpaper: Option<Wallpaper>,
    /// `none`, `image`, `slideshow`, `color`, or `plugin:<name>`.
    pub kind: String,
    /// `idle`, `starting`, `running`, `paused`, `restarting`, `stopped` or `error: ...`.
    pub state: String,
}

/// `plugin.toml`. Lives in `<plugins dir>/<name>/plugin.toml`.
#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Manifest {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub version: String,
    /// Executable, relative to the manifest's folder (or an absolute path, or a name on PATH).
    pub exec: String,
    /// Arguments. Placeholders: `{hwnd}`, `{width}`, `{height}`, `{source}`, `{monitor}`,
    /// `{plugin_dir}`. Defaults to
    /// `--hwnd {hwnd} --width {width} --height {height} --source {source} --monitor {monitor}`.
    #[serde(default)]
    pub args: Option<Vec<String>>,
    /// File extensions this plugin claims (lowercase, no dot). `"dir"` claims folders.
    #[serde(default)]
    pub extensions: Vec<String>,
    /// URL schemes this plugin claims, e.g. `["http", "https"]`.
    #[serde(default)]
    pub schemes: Vec<String>,
    /// Websites this plugin claims, e.g. `["youtube.com"]`. Subdomains match too. A link
    /// is matched by website first, then by the file type in its path, then by scheme.
    #[serde(default)]
    pub hosts: Vec<String>,
    /// The plugin wants mouse input when the cursor is over the bare desktop.
    /// (Informational: the plugin does its own input capture, see the web plugin.)
    #[serde(default)]
    pub interactive: bool,
    /// `stdio` (default) speaks the JSON-lines protocol in [`plugin`]; `none` is for
    /// plain programs that just render into `{hwnd}` and can't be paused.
    #[serde(default)]
    pub protocol: PluginProtocol,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PluginProtocol {
    #[default]
    Stdio,
    None,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct PluginInfo {
    pub manifest: Manifest,
    pub dir: String,
}
