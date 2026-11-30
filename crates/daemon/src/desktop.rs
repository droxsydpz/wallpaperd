//! Finding the window layer that sits between the wallpaper and the desktop icons,
//! and creating per-monitor host windows in it.
//!
//! Sending Progman the undocumented message 0x052C makes Explorer split the desktop
//! into a window for the icons (`SHELLDLL_DefView`) and a `WorkerW` behind it. Two
//! layouts exist:
//!
//! * **Legacy** (Windows 10 to Windows 11 23H2): the `WorkerW` is a top-level window
//!   directly behind the one holding `SHELLDLL_DefView`. We parent our hosts to it.
//! * **Raised** (Windows 11 24H2 and later): `SHELLDLL_DefView` and `WorkerW` are
//!   both children of Progman. We parent hosts to Progman, put them between the icons
//!   and the WorkerW, and make them layered, because Progman has no redirection surface.

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetStockObject, MapWindowPoints, BLACK_BRUSH, HBRUSH};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const HOST_CLASS: PCWSTR = w!("wallpaperd_host");

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub parent: HWND,
    pub defview: Option<HWND>,
    pub workerw: Option<HWND>,
    pub raised: bool,
}

impl Layer {
    pub fn alive(&self) -> bool {
        unsafe { IsWindow(Some(self.parent)).as_bool() }
    }
}

pub fn find_layer() -> Option<Layer> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), PCWSTR::null()).ok()?;
        let mut res = 0usize;
        for (wp, lp) in [(0xD, 0x1), (0, 0)] {
            SendMessageTimeoutW(progman, 0x052C, WPARAM(wp), LPARAM(lp), SMTO_NORMAL, 1000, Some(&mut res));
        }

        // Raised layout: both live under Progman.
        let defview = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), PCWSTR::null()).ok();
        if let Some(defview) = defview {
            if let Ok(workerw) = FindWindowExW(Some(progman), None, w!("WorkerW"), PCWSTR::null()) {
                return Some(Layer { parent: progman, defview: Some(defview), workerw: Some(workerw), raised: true });
            }
        }

        // Legacy layout: the WorkerW after the top-level window that owns the icons.
        let mut found = HWND::default();
        let _ = EnumWindows(Some(find_workerw), LPARAM(&mut found as *mut HWND as isize));
        if !found.is_invalid() {
            return Some(Layer { parent: found, defview: None, workerw: Some(found), raised: false });
        }

        // Last resort: draw into Progman itself, behind the icons.
        Some(Layer { parent: progman, defview, workerw: None, raised: defview.is_some() })
    }
}

unsafe extern "system" fn find_workerw(hwnd: HWND, lp: LPARAM) -> BOOL {
    if FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), PCWSTR::null()).is_ok() {
        if let Ok(w) = FindWindowExW(None, Some(hwnd), w!("WorkerW"), PCWSTR::null()) {
            *(lp.0 as *mut HWND) = w;
            return BOOL(0);
        }
    }
    BOOL(1)
}

pub fn register_host_class(hinst: HINSTANCE) {
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(host_proc),
            hInstance: hinst,
            lpszClassName: HOST_CLASS,
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
    }
}

unsafe extern "system" fn host_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Create a black host window covering `rect` (screen coordinates) in the desktop layer.
pub fn create_host(layer: &Layer, rect: RECT, hinst: HINSTANCE) -> windows::core::Result<HWND> {
    unsafe {
        let mut pt = [POINT { x: rect.left, y: rect.top }];
        MapWindowPoints(None, Some(layer.parent), &mut pt);
        let mut ex = WS_EX_NOACTIVATE;
        if layer.raised {
            ex |= WS_EX_LAYERED;
        }
        let hwnd = CreateWindowExW(
            ex,
            HOST_CLASS,
            w!("wallpaperd"),
            WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            pt[0].x,
            pt[0].y,
            rect.right - rect.left,
            rect.bottom - rect.top,
            Some(layer.parent),
            None,
            Some(hinst),
            None,
        )?;
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        if layer.raised {
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            // Just below the icons...
            if let Some(dv) = layer.defview {
                let _ = SetWindowPos(hwnd, Some(dv), 0, 0, 0, 0, flags);
            }
            // ...and the WorkerW (static wallpaper) below us.
            if let Some(ww) = layer.workerw {
                let _ = SetWindowPos(ww, Some(hwnd), 0, 0, 0, 0, flags);
            }
        } else {
            let _ = SetWindowPos(hwnd, Some(HWND_TOP), 0, 0, 0, 0, flags);
        }
        Ok(hwnd)
    }
}

pub fn hide(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

pub fn destroy(hwnd: HWND) {
    unsafe {
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }
}

pub fn alive(hwnd: HWND) -> bool {
    unsafe { IsWindow(Some(hwnd)).as_bool() }
}
