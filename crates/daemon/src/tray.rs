//! The notification-area (tray) icon. Clicking it opens the settings app; right-clicking
//! shows a small menu to pause live wallpapers, toggle starting with Windows, or quit.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Message the shell sends us for clicks on the icon.
pub const WM_APP_TRAY: u32 = WM_APP + 3;
const ICON_ID: u32 = 1;

pub const CMD_OPEN: usize = 1;
pub const CMD_PAUSE: usize = 2;
pub const CMD_AUTOSTART: usize = 3;
pub const CMD_QUIT: usize = 4;

fn base(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    }
}

fn copy_tip(dst: &mut [u16; 128], text: &str) {
    for (d, s) in dst.iter_mut().zip(text.encode_utf16().take(127).chain(std::iter::once(0))) {
        *d = s;
    }
}

/// Add the icon. Returns false if the taskbar isn't there (yet); it's added again when
/// Explorer announces itself with `TaskbarCreated`.
pub fn add(hwnd: HWND, tip: &str) -> bool {
    unsafe {
        let mut nid = base(hwnd);
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        let size = GetSystemMetrics(SM_CXSMICON);
        nid.hIcon = GetModuleHandleW(None)
            .ok()
            .and_then(|m| LoadImageW(Some(m.into()), PCWSTR(1 as _), IMAGE_ICON, size, size, LR_DEFAULTCOLOR).ok())
            .map(|h| HICON(h.0))
            .unwrap_or_default();
        copy_tip(&mut nid.szTip, tip);
        let _ = Shell_NotifyIconW(NIM_DELETE, &base(hwnd)); // in case it's still there
        let ok = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
        ok
    }
}

pub fn set_tip(hwnd: HWND, tip: &str) {
    unsafe {
        let mut nid = base(hwnd);
        nid.uFlags = NIF_TIP | NIF_SHOWTIP;
        copy_tip(&mut nid.szTip, tip);
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

pub fn remove(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &base(hwnd));
    }
}

/// What a `WM_APP_TRAY` message means. With `NOTIFYICON_VERSION_4` the event is in
/// the low word of `lParam`.
pub enum Click {
    Open,
    Menu,
    Other,
}

pub fn classify(lp: LPARAM) -> Click {
    // From shellapi.h: a click or Enter/Space on the icon.
    const SELECT: u32 = WM_USER;
    const KEY_SELECT: u32 = WM_USER + 1;
    match (lp.0 & 0xFFFF) as u32 {
        SELECT | KEY_SELECT => Click::Open,
        WM_CONTEXTMENU => Click::Menu,
        _ => Click::Other,
    }
}

/// Show the right-click menu at the cursor on a thread of its own, then post the chosen
/// command back to the daemon window as `EV_TRAY_CMD`. A menu runs a modal loop; on the
/// daemon's thread that loop would swallow the daemon's own wake-up messages, and the
/// settings app and wallpaperctl would get no answer for as long as the menu is open.
pub fn show_menu(daemon: HWND, paused: bool, autostart: bool) {
    let daemon = daemon.0 as isize;
    let _ = std::thread::Builder::new().name("tray-menu".into()).stack_size(128 * 1024).spawn(move || unsafe {
        // A menu needs a window on its own thread to belong to.
        let Ok(owner) = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        ) else {
            return;
        };
        let cmd = menu(owner, paused, autostart);
        let _ = DestroyWindow(owner);
        if cmd != 0 {
            let _ = PostMessageW(
                Some(HWND(daemon as *mut _)),
                crate::events::WM_APP_EVENT,
                WPARAM(crate::events::EV_TRAY_CMD),
                LPARAM(cmd as isize),
            );
        }
    });
}

/// Show the menu at the cursor and return the chosen command (0 if none).
fn menu(hwnd: HWND, paused: bool, autostart: bool) -> usize {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN, w!("Open wallpaperd settings"));
        let _ = SetMenuDefaultItem(menu, CMD_OPEN as u32, 0);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING | check(paused), CMD_PAUSE, w!("Pause live wallpapers"));
        let _ = AppendMenuW(menu, MF_STRING | check(autostart), CMD_AUTOSTART, w!("Start with Windows"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT, w!("Quit wallpaperd"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        // Without this the menu doesn't close when clicking elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY).0, pt.x, pt.y, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        cmd.0.max(0) as usize
    }
}
