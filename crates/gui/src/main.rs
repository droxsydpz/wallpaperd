//! Optional GUI for wallpaperd.
//!
//! A native window with a WebView2 page (see `ui/`). The page talks to Rust through
//! `window.ipc` ([`bridge`]), and Rust talks to the daemon over its control pipe.
//! Thumbnails come from the Windows shell ([`thumbs`]). Closing this window doesn't
//! affect the daemon.

#![windows_subsystem = "windows"]

mod bridge;
mod protocol;
mod thumbs;

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use std::cell::RefCell;
use std::num::NonZeroIsize;
use std::sync::atomic::{AtomicI8, AtomicIsize, Ordering};
use std::sync::Mutex;
use windows::core::{w, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_MAINWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWM_SYSTEMBACKDROP_TYPE,
};
use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{DragDropEvent, Rect, WebContext, WebViewBuilder};

const CLASS: PCWSTR = w!("wallpaperd_gui");
const WM_APP_EVAL: u32 = WM_APP + 1;
const WM_APP_THEME: u32 = WM_APP + 2;
pub const ORIGIN: &str = "http://wp.localhost";

static MAIN: AtomicIsize = AtomicIsize::new(0);
/// The app's own light/dark choice: -1 follows Windows, 0 light, 1 dark.
static THEME: AtomicI8 = AtomicI8::new(-1);
static SCRIPTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

thread_local! {
    static WEBVIEW: RefCell<Option<wry::WebView>> = const { RefCell::new(None) };
}

/// Run `js` in the page on the UI thread. Callable from any thread.
pub fn eval_later(js: String) {
    SCRIPTS.lock().unwrap().push(js);
    unsafe {
        let _ = PostMessageW(Some(main_hwnd()), WM_APP_EVAL, WPARAM(0), LPARAM(0));
    }
}

/// Set the app theme (None = follow Windows). Callable from any thread.
pub fn set_theme(dark: Option<bool>) {
    THEME.store(dark.map_or(-1, |d| d as i8), Ordering::Relaxed);
    unsafe {
        let _ = PostMessageW(Some(main_hwnd()), WM_APP_THEME, WPARAM(0), LPARAM(0));
    }
}

fn effective_dark() -> bool {
    match THEME.load(Ordering::Relaxed) {
        -1 => system_dark_mode(),
        v => v == 1,
    }
}

pub fn main_hwnd() -> HWND {
    HWND(MAIN.load(Ordering::Relaxed) as *mut _)
}

/// A borrowed HWND for wry and rfd.
pub struct Parent(pub isize);

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let h = Win32WindowHandle::new(NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?);
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(h)) })
    }
}

impl HasDisplayHandle for Parent {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // One window: a second launch brings the first one forward.
        if let Ok(existing) = FindWindowW(CLASS, PCWSTR::null()) {
            if !existing.is_invalid() {
                let _ = ShowWindow(existing, SW_RESTORE);
                let _ = SetForegroundWindow(existing);
                return;
            }
        }
    }
    if let Err(e) = run() {
        let text = HSTRING::from(format!("The wallpaperd GUI couldn't start:\n\n{e}"));
        unsafe {
            MessageBoxW(None, PCWSTR(text.as_ptr()), w!("wallpaperd"), MB_ICONERROR);
        }
    }
}

/// Is the WebView2 runtime installed? Same registry check Microsoft documents for
/// installers: a per-machine or per-user client entry with a version.
fn webview2_installed() -> bool {
    const KEYS: [PCWSTR; 3] = [
        w!(r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"),
        w!(r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"),
        w!(r"Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"),
    ];
    let roots = [HKEY_LOCAL_MACHINE, HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER];
    roots.iter().zip(KEYS).any(|(root, key)| {
        let mut buf = [0u16; 64];
        let mut size = std::mem::size_of_val(&buf) as u32;
        let ok = unsafe {
            RegGetValueW(*root, key, w!("pv"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)).is_ok()
        };
        let version = String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]);
        ok && !version.is_empty() && version != "0.0.0.0"
    })
}

/// Offer to install WebView2 with the installer shipped in `dependencies\`, then start
/// this app again. Returns once the user has decided.
fn offer_webview2() {
    let installer = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("dependencies").join("MicrosoftEdgeWebview2Setup.exe")))
        .filter(|p| p.is_file());
    let Some(installer) = installer else {
        unsafe {
            MessageBoxW(
                None,
                w!("The wallpaperd settings app needs the Microsoft WebView2 runtime, which isn't installed.

It's free from Microsoft: search for \"WebView2 runtime\", or download wallpaperd again to get the bundled installer."),
                w!("wallpaperd"),
                MB_ICONINFORMATION,
            );
        }
        return;
    };
    unsafe {
        let answer = MessageBoxW(
            None,
            w!("The wallpaperd settings app and web wallpapers need the Microsoft WebView2 runtime, which isn't installed on this PC.

Install it now? It's a small, free download from Microsoft."),
            w!("wallpaperd"),
            MB_YESNO | MB_ICONQUESTION,
        );
        if answer != IDYES {
            return;
        }
    }
    let installed = std::process::Command::new(&installer).arg("/install").status().map(|s| s.success()).unwrap_or(false);
    if installed || webview2_installed() {
        if let Ok(me) = std::env::current_exe() {
            let _ = std::process::Command::new(me).spawn();
        }
    } else {
        unsafe {
            MessageBoxW(None, w!(r"WebView2 wasn't installed. You can run dependencies\MicrosoftEdgeWebview2Setup.exe yourself."), w!("wallpaperd"), MB_ICONWARNING);
        }
    }
}

fn run() -> Result<(), String> {
    if !webview2_installed() {
        offer_webview2();
        return Ok(());
    }
    // OLE, not just COM: wry's file-drop support calls RegisterDragDrop, which fails
    // silently without it (tao would normally do this for wry).
    unsafe {
        OleInitialize(None).map_err(|e| format!("OleInitialize: {e}"))?;
    }
    let hwnd = create_window()?;
    let dark = system_dark_mode();
    set_dark_titlebar(hwnd, dark);
    let mica = enable_mica(hwnd);

    let data_dir = std::env::var_os("LOCALAPPDATA").map(|d| std::path::Path::new(&d).join("wallpaperd").join("gui-webview2"));
    let mut ctx = WebContext::new(data_dir);
    let env = serde_json::json!({
        "mica": mica,
        "dark": dark,
        "accent": accent_color(),
        "version": env!("CARGO_PKG_VERSION"),
    });
    let bg = if mica { (0, 0, 0, 0) } else if dark { (32, 32, 32, 255) } else { (243, 243, 243, 255) };

    let webview = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_url(format!("{ORIGIN}/"))
        .with_bounds(client_bounds(hwnd))
        .with_transparent(mica)
        .with_background_color(bg)
        .with_devtools(cfg!(debug_assertions))
        .with_initialization_script(format!("window.__WP_ENV = {env};"))
        .with_asynchronous_custom_protocol("wp".into(), protocol::handle)
        .with_ipc_handler(|req| bridge::handle(req.into_body()))
        .with_navigation_handler(|url| url.starts_with(ORIGIN))
        .with_drag_drop_handler(|ev| {
            match ev {
                DragDropEvent::Enter { paths, .. } => {
                    eval_later(format!("wp.onDrag({})", serde_json::json!(paths)));
                }
                DragDropEvent::Drop { paths, .. } => {
                    eval_later(format!("wp.onDrop({})", serde_json::json!(paths)));
                }
                DragDropEvent::Leave => eval_later("wp.onDrag(null)".into()),
                _ => {}
            }
            true // don't let the page navigate to the dropped file
        })
        .build_as_child(&Parent(hwnd.0 as isize))
        .map_err(|e| format!("WebView2 failed to start: {e}\nIs the WebView2 runtime installed?"))?;
    WEBVIEW.with(|w| *w.borrow_mut() = Some(webview));

    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    WEBVIEW.with(|w| drop(w.borrow_mut().take()));
    drop(ctx);
    Ok(())
}

fn create_window() -> Result<HWND, String> {
    unsafe {
        let hinst = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            // Icon resource 1, embedded by build.rs from assets/icon.ico.
            hIcon: load_icon(hinst.into(), GetSystemMetrics(SM_CXICON)),
            hIconSm: load_icon(hinst.into(), GetSystemMetrics(SM_CXSMICON)),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        // 1180x760 logical pixels, centred on the primary work area.
        let scale = GetDpiForSystem() as f32 / 96.0;
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut work as *mut _ as *mut _), Default::default());
        let w = ((1180.0 * scale) as i32).min(work.right - work.left);
        let h = ((760.0 * scale) as i32).min(work.bottom - work.top);
        let x = work.left + (work.right - work.left - w) / 2;
        let y = work.top + (work.bottom - work.top - h) / 2;

        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS,
            w!("wallpaperd"),
            WS_OVERLAPPEDWINDOW,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .map_err(|e| e.to_string())?;
        MAIN.store(hwnd.0 as isize, Ordering::Relaxed);
        Ok(hwnd)
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_SIZE => {
            with_webview(|v| {
                let _ = v.set_bounds(client_bounds(hwnd));
            });
            LRESULT(0)
        }
        WM_SETFOCUS => {
            with_webview(|v| {
                let _ = v.focus();
            });
            LRESULT(0)
        }
        WM_APP_EVAL => {
            let scripts = std::mem::take(&mut *SCRIPTS.lock().unwrap());
            with_webview(|v| {
                for js in &scripts {
                    let _ = v.evaluate_script(js);
                }
            });
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(lp.0 as *mut MINMAXINFO);
            let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
            info.ptMinTrackSize.x = (860.0 * scale) as i32;
            info.ptMinTrackSize.y = (560.0 * scale) as i32;
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            // Windows light/dark switch: keep the title bar in step (the page follows on its own).
            set_dark_titlebar(hwnd, effective_dark());
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_APP_THEME => {
            set_dark_titlebar(hwnd, effective_dark());
            // Repaint the caption now rather than on the next activation.
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn load_icon(hinst: windows::Win32::Foundation::HINSTANCE, size: i32) -> HICON {
    unsafe {
        LoadImageW(Some(hinst), PCWSTR(1 as _), IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .unwrap_or_default()
    }
}

fn with_webview(f: impl FnOnce(&wry::WebView)) {
    WEBVIEW.with(|w| {
        if let Ok(b) = w.try_borrow() {
            if let Some(v) = b.as_ref() {
                f(v);
            }
        }
    });
}

fn client_bounds(hwnd: HWND) -> Rect {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    Rect {
        position: PhysicalPosition::new(0, 0).into(),
        size: PhysicalSize::new((r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32).into(),
    }
}

// ---- Windows look ----------------------------------------------------------------------

fn reg_dword(key: PCWSTR, value: PCWSTR) -> Option<u32> {
    let mut data = 0u32;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, value, RRF_RT_REG_DWORD, None, Some(&mut data as *mut u32 as *mut _), Some(&mut size))
    };
    r.is_ok().then_some(data)
}

fn system_dark_mode() -> bool {
    reg_dword(w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("AppsUseLightTheme")) == Some(0)
}

/// The Windows accent colour as `#rrggbb`, if set.
fn accent_color() -> Option<String> {
    // Stored as 0xAABBGGRR.
    let v = reg_dword(w!(r"Software\Microsoft\Windows\DWM"), w!("AccentColor"))?;
    Some(format!("#{:02x}{:02x}{:02x}", v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff))
}

fn set_dark_titlebar(hwnd: HWND, dark: bool) {
    let v = BOOL(dark as i32);
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &v as *const _ as *const _, 4);
    }
}

/// Mica backdrop (Windows 11 22H2+). Returns false where it isn't available.
fn enable_mica(hwnd: HWND) -> bool {
    let kind: DWM_SYSTEMBACKDROP_TYPE = DWMSBT_MAINWINDOW;
    unsafe {
        let ok = DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &kind as *const _ as *const _, 4).is_ok();
        if ok {
            let m = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &m);
        }
        ok
    }
}
