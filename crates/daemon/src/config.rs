//! `%APPDATA%\wallpaperd\config.toml`

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use wp_protocol::Wallpaper;

pub use wp_protocol::{PauseWhen, Settings as General};

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Config {
    #[serde(default)]
    pub general: General,
    /// Key: `"all"`, a monitor index (`"0"`), or a monitor device path.
    #[serde(default)]
    pub wallpapers: BTreeMap<String, Wallpaper>,
}

const TEMPLATE: &str = r#"# wallpaperd settings.
#
# These are normally changed with the settings app or `wallpaperctl`. After editing
# this file by hand, run `wallpaperctl reload`. Comments are not kept when the app
# saves the file.

[general]
# When live wallpapers pause:
#   never, fullscreen, maximized (a window covers the screen) or focused (any app has focus)
pause_when = "maximized"
pause_on_battery = true
pause_on_lock = true
# An icon in the notification area to open settings, pause or quit.
tray_icon = true

# One section per monitor. The name is "all", a monitor number ("0" is the first),
# or the device name shown by `wallpaperctl status`. A specific monitor takes
# priority over "all".
#
# [wallpapers.all]
# source = 'C:\Users\me\Pictures\mountain.jpg'
# fit = "fill"               # fill | fit | stretch | center | tile | span (images only)
#
# [wallpapers."1"]
# source = 'C:\Users\me\Videos\rain.mp4'
# options = { mute = "true", hwdec = "auto-safe" }
#
# A folder of pictures becomes a slideshow:
# [wallpapers."2"]
# source = 'C:\Users\me\Pictures\Wallpapers'
# options = { interval = "600", shuffle = "true" }
"#;

impl Config {
    pub fn default_path() -> PathBuf {
        let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| ".".into());
        base.join("wallpaperd").join("config.toml")
    }

    /// Load the config, creating a commented template if there is none.
    pub fn load(path: &Path) -> Result<Config, String> {
        match std::fs::read_to_string(path) {
            Ok(s) => toml::from_str(&s).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(path, TEMPLATE);
                Ok(Config::default())
            }
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let s = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        let s = format!("# wallpaperd configuration (written by wallpaperd)\n\n{s}");
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, s).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    /// The wallpaper for a monitor: by device path, then index, then `"all"`.
    pub fn wallpaper_for(&self, id: &str, index: usize) -> Option<&Wallpaper> {
        self.wallpapers
            .get(id)
            .or_else(|| self.wallpapers.get(&index.to_string()))
            .or_else(|| self.wallpapers.get("all"))
            .filter(|w| !w.source.is_empty())
    }
}
