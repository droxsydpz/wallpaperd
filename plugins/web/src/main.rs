//! Web wallpaper plugin: a WebView2 instance (through wry) inside the host window.
//!
//! The desktop-icons window sits above the wallpaper and swallows mouse input, so for
//! interactive wallpapers we listen to raw mouse input (delivered even in the
//! background) and, when the cursor is over the bare desktop, re-post it to
//! Chromium's render widget.

#![windows_subsystem = "windows"]

use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle};
use std::num::NonZeroIsize;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use wp_protocol::plugin::{emit, spawn_command_reader, HostCommand, PluginArgs, PluginEvent};
use wry::dpi::{PhysicalPosition, PhysicalSize};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2_19, ICoreWebView2_3, ICoreWebView2_8, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
};
use webview2_com::TrySuspendCompletedHandler;
use windows::core::Interface;
use wry::{Rect, WebViewBuilder, WebViewExtWindows};

const MK_LBUTTON: usize = 0x1;
const MK_RBUTTON: usize = 0x2;
const WM_HOST_CMD: u32 = WM_APP + 1;
const CMD_PAUSE: usize = 1;
const CMD_RESUME: usize = 2;
const CMD_RESIZE: usize = 3;
const CMD_QUIT: usize = 4;

static HOST: AtomicIsize = AtomicIsize::new(0);
static RENDER: AtomicIsize = AtomicIsize::new(0);
static PAUSED: AtomicBool = AtomicBool::new(false);

struct Parent(isize);

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let h = Win32WindowHandle::new(NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?);
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(h)) })
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        emit(&PluginEvent::Error { message: e });
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args = PluginArgs::from_env()?;
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Keep WebView2's profile out of the plugin folder, which may be read-only.
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let dir = Path::new(&local).join("wallpaperd").join("webview2");
        std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", dir);
    }
    // Every web wallpaper shares one WebView2 browser (same profile folder), which only
    // works if they all start it with the same arguments. So nothing per-wallpaper goes
    // here: muting is done per page through the WebView2 API below.
    let mut flags = String::from(BROWSER_ARGS);
    if let Ok(extra) = std::env::var("WALLPAPERD_WEBVIEW2_ARGS") {
        flags.push(' ');
        flags.push_str(&extra);
    }
    std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", flags);
    let fps: u32 = args.option("fps").and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_FPS);
    let mut init = String::from(INIT_SCRIPT);
    if fps > 0 {
        init.push_str(&FPS_CAP_SCRIPT.replace("__FPS__", &fps.to_string()));
    }

    let url = to_url(&args.source)?;
    let host = HWND(args.hwnd as *mut _);
    HOST.store(args.hwnd, Ordering::Relaxed);

    let webview = WebViewBuilder::new()
        .with_url(&url)
        .with_bounds(client_bounds(host))
        .with_background_color((0, 0, 0, 255))
        .with_devtools(false)
        .with_focused(false)
        .with_initialization_script(&init)
        .build_as_child(&Parent(args.hwnd))
        .map_err(|e| format!(r"WebView2 couldn't start ({e}). Web wallpapers need the Microsoft WebView2 runtime: open the settings app, or run dependencies\install-dependencies.cmd"))?;

    let wv2 = unsafe { webview.controller().CoreWebView2() }.ok();
    if let Some(core) = &wv2 {
        if let Ok(c8) = core.cast::<ICoreWebView2_8>() {
            let _ = unsafe { c8.SetIsMuted(args.flag("mute", false)) };
        }
    }

    if args.flag("interactive", true) {
        register_raw_mouse()?;
    }
    emit(&PluginEvent::Ready);

    let tid = unsafe { GetCurrentThreadId() };
    spawn_command_reader(move |cmd| {
        let code = match cmd {
            HostCommand::Pause => CMD_PAUSE,
            HostCommand::Resume => CMD_RESUME,
            HostCommand::Resize { .. } => CMD_RESIZE,
            HostCommand::Shutdown => CMD_QUIT,
        };
        unsafe {
            let _ = PostThreadMessageW(tid, WM_HOST_CMD, WPARAM(code), LPARAM(0));
        }
    });

    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.hwnd.is_invalid() && msg.message == WM_HOST_CMD {
                match msg.wParam.0 {
                    CMD_PAUSE => {
                        PAUSED.store(true, Ordering::Relaxed);
                        let _ = webview.evaluate_script("document.dispatchEvent(new Event('wallpaperd:pause'))");
                        // Hidden WebView2 stops rendering; suspending it also freezes timers and
                        // scripts and lets the browser trim the page's memory.
                        let _ = webview.set_visible(false);
                        if let Some(core) = &wv2 {
                            suspend(core);
                        }
                    }
                    CMD_RESUME => {
                        PAUSED.store(false, Ordering::Relaxed);
                        if let Some(core) = &wv2 {
                            resume(core);
                        }
                        let _ = webview.set_visible(true);
                        let _ = webview.evaluate_script("document.dispatchEvent(new Event('wallpaperd:resume'))");
                    }
                    CMD_RESIZE => {
                        let _ = webview.set_bounds(client_bounds(host));
                    }
                    _ => break,
                }
                continue;
            }
            if !IsWindow(Some(host)).as_bool() {
                break; // the daemon's host window is gone
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    drop(webview);
    Ok(())
}

const INIT_SCRIPT: &str = "window.wallpaperd = { version: 1 };";

/// Shared by every web wallpaper (see above). Turns off Edge services a wallpaper has no
/// use for; none of them affect what pages can do.
const BROWSER_ARGS: &str = concat!(
    "--autoplay-policy=no-user-gesture-required",
    " --disable-background-networking --disable-component-update --disable-domain-reliability",
    " --disable-sync --no-pings --no-first-run --disable-default-apps",
    " --disable-features=msSmartScreenProtection,msEdgeTranslate,Translate,AutofillServerCommunication,",
    "OptimizationHints,MediaRouter,msShoppingTrigger,msEdgeShoppingUI,SpareRendererForSitePerProcess",
);

/// Frame-rate cap. Monitors can refresh at 144-240 Hz, and an animated page redraws on
/// every refresh; a wallpaper gains nothing visible past ~60 fps. `-o fps=0` turns it off.
const DEFAULT_FPS: u32 = 60;

/// Paces requestAnimationFrame to __FPS__ frames per second. Between frames the page is
/// left completely idle (a timer, not a busy rAF loop).
const FPS_CAP_SCRIPT: &str = r#"
(() => {
  const interval = 1000 / __FPS__;
  const raf = window.requestAnimationFrame.bind(window);
  const queue = new Map();
  let nextId = 0, scheduled = false, last = 0;
  function run(t) {
    if (t - last < interval - 2) {
      setTimeout(() => raf(run), interval - (t - last) - 2);
      return;
    }
    last = t - last > interval * 2 ? t : last + interval;
    scheduled = false;
    const cbs = [...queue.values()];
    queue.clear();
    for (const cb of cbs) {
      try { cb(t); } catch (e) { setTimeout(() => { throw e; }); }
    }
  }
  window.requestAnimationFrame = (cb) => {
    queue.set(++nextId, cb);
    if (!scheduled) { scheduled = true; raf(run); }
    return nextId;
  };
  window.cancelAnimationFrame = (id) => { queue.delete(id); };
})();
"#;

fn suspend(core: &ICoreWebView2) {
    unsafe {
        if let Ok(c19) = core.cast::<ICoreWebView2_19>() {
            let _ = c19.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
        }
        if let Ok(c3) = core.cast::<ICoreWebView2_3>() {
            let handler = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
            let _ = c3.TrySuspend(&handler);
        }
    }
}

fn resume(core: &ICoreWebView2) {
    unsafe {
        if let Ok(c3) = core.cast::<ICoreWebView2_3>() {
            let _ = c3.Resume();
        }
        if let Ok(c19) = core.cast::<ICoreWebView2_19>() {
            let _ = c19.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL);
        }
    }
}

fn to_url(source: &str) -> Result<String, String> {
    if source.contains("://") {
        return Ok(source.to_string());
    }
    let mut p = Path::new(source).to_path_buf();
    if p.is_dir() {
        p = p.join("index.html");
    }
    if !p.is_file() {
        return Err(format!("{} not found", p.display()));
    }
    let s = p.display().to_string().replace('\\', "/");
    let encoded: String = s
        .chars()
        .map(|c| match c {
            ' ' => "%20".to_string(),
            '#' => "%23".to_string(),
            '%' => "%25".to_string(),
            '?' => "%3F".to_string(),
            c => c.to_string(),
        })
        .collect();
    Ok(format!("file:///{encoded}"))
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

// ---- interactive input ---------------------------------------------------------------

fn register_raw_mouse() -> Result<(), String> {
    unsafe {
        let hinst = GetModuleHandleW(PCWSTR::null()).map_err(|e| e.to_string())?;
        let class = w!("wp_web_input");
        let wc = WNDCLASSW { lpfnWndProc: Some(input_proc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let sink = CreateWindowExW(
            Default::default(),
            class,
            PCWSTR::null(),
            Default::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(hinst.into()),
            None,
        )
        .map_err(|e| e.to_string())?;
        let dev = RAWINPUTDEVICE {
            usUsagePage: 0x01, // generic desktop
            usUsage: 0x02,     // mouse
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: sink,
        };
        RegisterRawInputDevices(&[dev], std::mem::size_of::<RAWINPUTDEVICE>() as u32).map_err(|e| e.to_string())
    }
}

unsafe extern "system" fn input_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_INPUT && !PAUSED.load(Ordering::Relaxed) {
        let mut raw = RAWINPUT::default();
        let mut size = std::mem::size_of::<RAWINPUT>() as u32;
        let n = GetRawInputData(
            HRAWINPUT(lp.0 as *mut _),
            RID_INPUT,
            Some(&mut raw as *mut _ as *mut _),
            &mut size,
            std::mem::size_of::<RAWINPUTHEADER>() as u32,
        );
        if n != u32::MAX && raw.header.dwType == RIM_TYPEMOUSE.0 {
            forward_mouse(raw.data.mouse.Anonymous.Anonymous.usButtonFlags, raw.data.mouse.Anonymous.Anonymous.usButtonData);
        }
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

unsafe fn forward_mouse(buttons: u16, data: u16) {
    let mut pt = POINT::default();
    if GetCursorPos(&mut pt).is_err() || !cursor_on_desktop(pt) {
        return;
    }
    let host = HWND(HOST.load(Ordering::Relaxed) as *mut _);
    let mut hr = RECT::default();
    if GetWindowRect(host, &mut hr).is_err() || pt.x < hr.left || pt.x >= hr.right || pt.y < hr.top || pt.y >= hr.bottom {
        return;
    }
    let Some(target) = render_widget(host) else { return };
    let mut cp = pt;
    let _ = ScreenToClient(target, &mut cp);
    let pos = LPARAM(((cp.y as u16 as isize) << 16) | cp.x as u16 as isize);
    let mut mk = 0usize;
    if GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 {
        mk |= MK_LBUTTON;
    }
    if GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0 {
        mk |= MK_RBUTTON;
    }
    let post = |m: u32, w: usize, l: LPARAM| {
        let _ = PostMessageW(Some(target), m, WPARAM(w), l);
    };
    post(WM_MOUSEMOVE, mk, pos);
    let b = buttons as u32;
    if b & RI_MOUSE_LEFT_BUTTON_DOWN != 0 {
        post(WM_LBUTTONDOWN, mk | MK_LBUTTON, pos);
    }
    if b & RI_MOUSE_LEFT_BUTTON_UP != 0 {
        post(WM_LBUTTONUP, mk, pos);
    }
    if b & RI_MOUSE_RIGHT_BUTTON_DOWN != 0 {
        post(WM_RBUTTONDOWN, mk | MK_RBUTTON, pos);
    }
    if b & RI_MOUSE_RIGHT_BUTTON_UP != 0 {
        post(WM_RBUTTONUP, mk, pos);
    }
    if b & RI_MOUSE_WHEEL != 0 {
        let screen = LPARAM(((pt.y as u16 as isize) << 16) | pt.x as u16 as isize);
        post(WM_MOUSEWHEEL, ((data as usize) << 16) | mk, screen);
    }
}

/// Only forward input when the cursor is over the bare desktop, not over an app.
unsafe fn cursor_on_desktop(pt: POINT) -> bool {
    let h = WindowFromPoint(pt);
    if h.is_invalid() {
        return false;
    }
    let mut buf = [0u16; 32];
    let n = GetClassNameW(h, &mut buf) as usize;
    matches!(
        String::from_utf16_lossy(&buf[..n]).as_str(),
        "SysListView32" | "SHELLDLL_DefView" | "WorkerW" | "Progman"
    )
}

unsafe fn render_widget(host: HWND) -> Option<HWND> {
    let cached = HWND(RENDER.load(Ordering::Relaxed) as *mut _);
    if !cached.is_invalid() && IsWindow(Some(cached)).as_bool() {
        return Some(cached);
    }
    let mut found = HWND::default();
    let _ = EnumChildWindows(Some(host), Some(find_render), LPARAM(&mut found as *mut HWND as isize));
    if found.is_invalid() {
        return None;
    }
    RENDER.store(found.0 as isize, Ordering::Relaxed);
    Some(found)
}

unsafe extern "system" fn find_render(hwnd: HWND, lp: LPARAM) -> BOOL {
    let mut buf = [0u16; 64];
    let n = GetClassNameW(hwnd, &mut buf) as usize;
    if String::from_utf16_lossy(&buf[..n]) == "Chrome_RenderWidgetHostHWND" {
        *(lp.0 as *mut HWND) = hwnd;
        return BOOL(0);
    }
    BOOL(1)
}
