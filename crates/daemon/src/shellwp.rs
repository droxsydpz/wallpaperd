//! Static wallpapers through the shell's `IDesktopWallpaper`. Explorer draws them,
//! so they cost nothing at runtime.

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
