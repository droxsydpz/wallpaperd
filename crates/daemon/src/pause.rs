//! Which monitors are hidden behind application windows, so their live wallpapers
//! can be paused.

use crate::config::PauseWhen;
use crate::shellwp::Monitor;
use std::collections::HashSet;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONULL};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::WindowsAndMessaging::*;

const SHELL_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
    "TopLevelWindowForOverflowXamlIsland",
];

pub fn on_battery() -> bool {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).is_ok() && s.ACLineStatus == 0 }
}

/// IDs of monitors whose wallpaper is hidden according to `policy`.
pub fn covered(policy: PauseWhen, monitors: &[Monitor]) -> HashSet<String> {
    let mut out = HashSet::new();
    unsafe {
        match policy {
            PauseWhen::Never => {}
            PauseWhen::Focused | PauseWhen::Fullscreen => {
                let fg = GetForegroundWindow();
                if is_app_window(fg) {
                    if let Some(m) = monitor_of(fg, monitors) {
                        if policy == PauseWhen::Focused || covers(fg, &m.rect) {
                            out.insert(m.id.clone());
                        }
                    }
                }
            }
            PauseWhen::Maximized => {
                let mut ctx = (monitors, &mut out);
                let _ = EnumWindows(Some(check_window), LPARAM(&mut ctx as *mut _ as isize));
            }
        }
    }
    out
}

type Ctx<'a> = (&'a [Monitor], &'a mut HashSet<String>);

unsafe extern "system" fn check_window(hwnd: HWND, lp: LPARAM) -> BOOL {
    let (monitors, out) = &mut *(lp.0 as *mut Ctx);
    if is_app_window(hwnd) && !IsIconic(hwnd).as_bool() {
        if let Some(m) = monitor_of(hwnd, monitors) {
            if IsZoomed(hwnd).as_bool() || covers(hwnd, &m.rect) {
                out.insert(m.id.clone());
            }
        }
    }
    BOOL(1)
}

unsafe fn is_app_window(hwnd: HWND) -> bool {
    if hwnd.is_invalid() || !IsWindowVisible(hwnd).as_bool() {
        return false;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == std::process::id() {
        return false;
    }
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4);
    if cloaked != 0 {
        return false;
    }
    let mut buf = [0u16; 64];
    let n = GetClassNameW(hwnd, &mut buf) as usize;
    let class = String::from_utf16_lossy(&buf[..n]);
    !SHELL_CLASSES.contains(&class.as_str())
}

unsafe fn monitor_of(hwnd: HWND, monitors: &[Monitor]) -> Option<&Monitor> {
    let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
    if hmon.is_invalid() {
        return None;
    }
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
        return None;
    }
    monitors.iter().find(|m| m.rect == mi.rcMonitor)
}

unsafe fn covers(hwnd: HWND, m: &RECT) -> bool {
    let mut r = RECT::default();
    GetWindowRect(hwnd, &mut r).is_ok()
        && r.left <= m.left
        && r.top <= m.top
        && r.right >= m.right
        && r.bottom >= m.bottom
}
