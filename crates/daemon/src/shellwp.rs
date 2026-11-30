//! Static wallpapers through the shell's `IDesktopWallpaper`. Explorer draws them,
//! so they cost nothing at runtime.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::UI::Shell::*;
use wp_protocol::Fit;

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub index: usize,
    /// Device path, stable across reboots.
    pub id: String,
    pub rect: RECT,
}

pub struct Shell(IDesktopWallpaper);

fn take(p: PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

impl Shell {
    pub fn new() -> windows::core::Result<Shell> {
        unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).map(Shell) }
    }

    /// Attached monitors, primary first, then left to right.
    pub fn monitors(&self) -> Vec<Monitor> {
        let mut out = Vec::new();
        unsafe {
            let n = self.0.GetMonitorDevicePathCount().unwrap_or(0);
            for i in 0..n {
                let Ok(p) = self.0.GetMonitorDevicePathAt(i) else { continue };
                let id = take(p);
                // Fails for monitors that are known but not attached.
                let Ok(rect) = self.0.GetMonitorRECT(&HSTRING::from(&id)) else { continue };
                if rect.right <= rect.left || rect.bottom <= rect.top {
                    continue;
                }
                out.push(Monitor { index: 0, id, rect });
            }
        }
        out.sort_by_key(|m| (!(m.rect.left == 0 && m.rect.top == 0), m.rect.left, m.rect.top));
        for (i, m) in out.iter_mut().enumerate() {
            m.index = i;
        }
        out
    }

    pub fn image(&self, id: &str) -> Option<String> {
        unsafe { self.0.GetWallpaper(&HSTRING::from(id)).ok().map(take) }
    }

    pub fn set_image(&self, id: &str, path: &str) -> windows::core::Result<()> {
        if self.image(id).is_some_and(|cur| cur.eq_ignore_ascii_case(path)) {
            return Ok(());
        }
        unsafe { self.0.SetWallpaper(&HSTRING::from(id), &HSTRING::from(path)) }
    }

    /// Re-apply the current image so Explorer repaints the area a host window covered.
    pub fn refresh(&self, id: &str) {
        if let Some(cur) = self.image(id) {
            unsafe {
                let _ = self.0.SetWallpaper(&HSTRING::from(id), &HSTRING::from(cur));
            }
        }
    }

    /// Image layout. Windows applies it to every monitor.
    pub fn set_fit(&self, fit: Fit) {
        let pos = match fit {
            Fit::Fill => DWPOS_FILL,
            Fit::Fit => DWPOS_FIT,
            Fit::Stretch => DWPOS_STRETCH,
            Fit::Center => DWPOS_CENTER,
            Fit::Tile => DWPOS_TILE,
            Fit::Span => DWPOS_SPAN,
        };
        unsafe {
            if self.0.GetPosition().ok() != Some(pos) {
                let _ = self.0.SetPosition(pos);
            }
        }
    }

    /// Solid colour. The shell has no per-monitor "no image" setting, so we set a tiny
    /// generated bitmap of that colour as the image, and the shared background colour
    /// too so that center/tile layouts look the same.
    pub fn set_color(&self, id: &str, rgb: (u8, u8, u8)) -> Result<(), String> {
        let path = color_bitmap(rgb)?;
        let c = COLORREF(rgb.0 as u32 | (rgb.1 as u32) << 8 | (rgb.2 as u32) << 16);
        unsafe {
            let _ = self.0.SetBackgroundColor(c);
        }
        self.set_image(id, &path).map_err(|e| e.to_string())
    }
}

/// What Windows showed before wallpaperd put a picture or colour on a monitor, so it can
/// be put back when that wallpaper is removed. Saved to disk, so a restart in between
/// doesn't lose it (or, worse, mistake wallpaperd's own picture for the original).
#[derive(Serialize, Deserialize, Default)]
pub struct Originals {
    /// Monitor device path -> what it showed before, and what wallpaperd set last.
    #[serde(default)]
    monitors: BTreeMap<String, Original>,
    /// The fit and background colour are shared by all monitors, so they're saved once.
    #[serde(default)]
    position: Option<i32>,
    #[serde(default)]
    background: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct Original {
    /// The image Windows showed. Empty when it was showing a plain colour.
    image: String,
    /// The image wallpaperd set most recently (for colours, the generated bitmap).
    ours: String,
}

impl Originals {
    fn path() -> Option<PathBuf> {
        let local = std::env::var_os("LOCALAPPDATA")?;
        Some(PathBuf::from(local).join("wallpaperd").join("original-wallpaper.json"))
    }

    pub fn load() -> Originals {
        Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save(&self) {
        if let Some(p) = Self::path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(s) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(p, s);
            }
        }
    }

    /// Call before wallpaperd changes a monitor's image. Only the first call counts;
    /// after that the monitor is already showing something of ours.
    pub fn remember(&mut self, shell: &Shell, id: &str) {
        if self.monitors.contains_key(id) {
            return;
        }
        let image = shell.image(id).unwrap_or_default();
        self.monitors.insert(id.to_string(), Original { image, ours: String::new() });
        unsafe {
            if self.position.is_none() {
                self.position = shell.0.GetPosition().ok().map(|p| p.0);
            }
            if self.background.is_none() {
                self.background = shell.0.GetBackgroundColor().ok().map(|c| c.0);
            }
        }
        self.save();
    }

    /// Call after wallpaperd sets an image, so that a change made later in Windows
    /// Settings can be told apart from ours.
    pub fn set_ours(&mut self, shell: &Shell, id: &str) {
        if let Some(o) = self.monitors.get_mut(id) {
            o.ours = shell.image(id).unwrap_or_default();
            self.save();
        }
    }

    pub fn is_saved(&self, id: &str) -> bool {
        self.monitors.contains_key(id)
    }

    /// Put back what the monitor showed before and return it. If the wallpaper was
    /// changed in Windows Settings in the meantime, that choice is kept and `None`
    /// is returned.
    pub fn restore(&mut self, shell: &Shell, id: &str) -> Option<String> {
        let o = self.monitors.remove(id)?;
        let current = shell.image(id).unwrap_or_default();
        let changed_elsewhere = !o.ours.is_empty() && !current.eq_ignore_ascii_case(&o.ours);
        let restored = if changed_elsewhere {
            None
        } else {
            unsafe {
                let _ = shell.0.SetWallpaper(&HSTRING::from(id), &HSTRING::from(o.image.as_str()));
            }
            Some(o.image)
        };
        // The shared settings go back once no monitor shows anything of ours.
        if self.monitors.is_empty() {
            unsafe {
                if let Some(p) = self.position.take() {
                    let _ = shell.0.SetPosition(DESKTOP_WALLPAPER_POSITION(p));
                }
                if let Some(c) = self.background.take() {
                    let _ = shell.0.SetBackgroundColor(COLORREF(c));
                }
            }
        }
        self.save();
        restored
    }
}

/// `%LOCALAPPDATA%\wallpaperd\colors\rrggbb.bmp`, an 8x8 24-bit bitmap.
fn color_bitmap((r, g, b): (u8, u8, u8)) -> Result<String, String> {
    let dir = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA not set")?)
        .join("wallpaperd")
        .join("colors");
    let path = dir.join(format!("{r:02x}{g:02x}{b:02x}.bmp"));
    if !path.is_file() {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        const SIDE: u32 = 8;
        let pixels = SIDE * SIDE * 3; // 24 bytes per row: already 4-byte aligned
        let mut bmp = Vec::with_capacity(54 + pixels as usize);
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&(54 + pixels).to_le_bytes());
        bmp.extend_from_slice(&[0; 4]);
        bmp.extend_from_slice(&54u32.to_le_bytes());
        bmp.extend_from_slice(&40u32.to_le_bytes()); // BITMAPINFOHEADER
        bmp.extend_from_slice(&SIDE.to_le_bytes());
        bmp.extend_from_slice(&SIDE.to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&24u16.to_le_bytes());
        bmp.extend_from_slice(&[0; 24]); // no compression, sizes/resolution/palette unused
        for _ in 0..SIDE * SIDE {
            bmp.extend_from_slice(&[b, g, r]);
        }
        std::fs::write(&path, bmp).map_err(|e| e.to_string())?;
    }
    Ok(path.display().to_string())
}

pub fn parse_color(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.trim().strip_prefix('#')?;
    let v = u32::from_str_radix(h, 16).ok()?;
    match h.len() {
        6 => Some(((v >> 16) as u8, (v >> 8) as u8, v as u8)),
        3 => {
            let x = |n: u32| ((n & 0xF) * 17) as u8;
            Some((x(v >> 8), x(v >> 4), x(v)))
        }
        _ => None,
    }
}
