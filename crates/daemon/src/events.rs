//! Messages from worker threads to the main (UI) thread.
//!
//! All daemon state lives on the main thread. Worker threads (pipe server, plugin
//! readers) push a [`MainMsg`] into a channel and post `WM_APP_WAKE` so the main
//! thread's message loop drains it.

use std::sync::mpsc::Sender;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use wp_protocol::plugin::PluginEvent;
use wp_protocol::{Request, Response};

pub const WM_APP_WAKE: u32 = WM_APP + 1;
/// System notifications, re-posted from the window procedure. `wParam` is an `EV_*`.
pub const WM_APP_EVENT: u32 = WM_APP + 2;

pub const EV_DISPLAY: usize = 1;
pub const EV_EXPLORER: usize = 2;
pub const EV_FOREGROUND: usize = 3;
pub const EV_POWER: usize = 4;
pub const EV_LOCK: usize = 5;
pub const EV_UNLOCK: usize = 6;
pub const EV_QUIT: usize = 7;
/// The tray icon was clicked (open settings) or right-clicked (show the menu).
pub const EV_TRAY_OPEN: usize = 8;
pub const EV_TRAY_MENU: usize = 9;
/// A command picked from the tray menu; `lParam` is a `tray::CMD_*`.
pub const EV_TRAY_CMD: usize = 10;

pub const TIMER_POLL: usize = 1;
pub const TIMER_SLIDESHOW: usize = 2;
pub const TIMER_REAPPLY: usize = 3;
pub const TIMER_RETRY: usize = 4;

pub enum MainMsg {
    Ipc(Request, Sender<Response>),
    Plugin { gen: u64, event: PluginEvent },
    Exited { gen: u64, code: Option<u32> },
    /// A stopped plugin is gone; its host window can now be destroyed safely.
    HostDone(isize),
}

#[derive(Clone)]
pub struct Waker {
    tx: Sender<MainMsg>,
    hwnd: isize,
}

impl Waker {
    pub fn new(tx: Sender<MainMsg>, hwnd: HWND) -> Waker {
        Waker { tx, hwnd: hwnd.0 as isize }
    }

    pub fn send(&self, msg: MainMsg) {
        if self.tx.send(msg).is_ok() {
            unsafe {
                let _ = PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_APP_WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

pub fn post_event(hwnd: HWND, ev: usize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_APP_EVENT, WPARAM(ev), LPARAM(0));
    }
}
