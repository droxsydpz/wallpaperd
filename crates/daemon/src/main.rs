//! wallpaperd: a lightweight wallpaper daemon for Windows.
//!
//! ```text
//! wallpaperd                 run (normally started at login)
//! wallpaperd --install       start at login
//! wallpaperd --uninstall     don't start at login
//! wallpaperd --config PATH   use another config file
//! ```
//!
//! Control it with `wallpaperctl` or `wallpaperd-gui`.

#![windows_subsystem = "windows"]

mod autostart;
mod config;
mod daemon;
mod desktop;
mod events;
mod imageconv;
mod ipc;
mod log;
mod pause;
mod plugins;
mod shellwp;
mod tray;

use events::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::HWINEVENTHOOK;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;

static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

const WTS_SESSION_LOCK: usize = 0x7;
const WTS_SESSION_UNLOCK: usize = 0x8;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut config = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--install" => std::process::exit(autostart::set(true).is_err() as i32),
            "--uninstall" => std::process::exit(autostart::set(false).is_err() as i32),
            "--config" => config = it.next().map(PathBuf::from),
            _ => {}
        }
    }
    run(config.unwrap_or_else(config::Config::default_path));
}

fn run(cfg_path: PathBuf) {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // One daemon per user session.
        let _mutex = CreateMutexW(None, true, w!("Local\\wallpaperd-instance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| ".".into());
    log::init(&local.join("wallpaperd").join("wallpaperd.log"));
    log!("wallpaperd {} starting, config {}", env!("CARGO_PKG_VERSION"), cfg_path.display());

    let hinst: HINSTANCE = unsafe { GetModuleHandleW(PCWSTR::null()).map(Into::into).unwrap_or_default() };
    let hwnd = match create_main_window(hinst) {
        Ok(h) => h,
        Err(e) => {
            log!("cannot create window: {e}");
            return;
        }
    };
    desktop::register_host_class(hinst);

    let (tx, rx) = std::sync::mpsc::channel();
    let waker = Waker::new(tx, hwnd);
    ipc::spawn(waker.clone());

    let spawner = plugins::Spawner { job: plugins::Job::new(), waker, next_gen: 0 };
    let mut d = daemon::Daemon::new(cfg_path, plugin_dirs(), spawner, hwnd, hinst);
    d.apply_all(true);
    d.update_tray(false);
    daemon::trim_memory();

    unsafe {
        let mut msg = MSG::default();
        while !d.quit && GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.hwnd == hwnd {
                match msg.message {
                    WM_APP_WAKE => {
                        d.drain(&rx);
                        continue;
                    }
                    WM_APP_EVENT => {
                        d.on_event(msg.wParam.0, msg.lParam.0);
                        continue;
                    }
                    WM_TIMER => {
                        d.on_timer(msg.wParam.0);
                        continue;
                    }
                    _ => {}
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    log!("shutting down");
    d.shutdown();
}

/// `<exe dir>\plugins` (shipped with the daemon), then `%APPDATA%\wallpaperd\plugins`
/// (user-installed), then `WALLPAPERD_PLUGIN_PATH` (`;`-separated, for development).
/// Later directories override earlier ones by plugin name.
fn plugin_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("plugins"))) {
        dirs.push(dir);
    }
    if let Some(extra) = std::env::var_os("WALLPAPERD_PLUGIN_PATH") {
        let extra: Vec<PathBuf> = std::env::split_paths(&extra).collect();
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("wallpaperd").join("plugins"));
        }
        dirs.extend(extra);
        return dirs;
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let d = PathBuf::from(appdata).join("wallpaperd").join("plugins");
        let _ = std::fs::create_dir_all(&d);
        dirs.push(d);
    }
    dirs
}

fn create_main_window(hinst: HINSTANCE) -> windows::core::Result<HWND> {
    unsafe {
        let class = w!("wallpaperd_main");
        let wc = WNDCLASSW { lpfnWndProc: Some(main_proc), hInstance: hinst, lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Relaxed);
        // A hidden top-level window (not message-only) so we receive broadcasts:
        // WM_DISPLAYCHANGE, TaskbarCreated, power and session changes.
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            w!("wallpaperd"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst),
            None,
        )?;
        MAIN_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        Ok(hwnd)
    }
}

/// Stateless: everything is re-posted to the message loop, where the daemon handles it.
unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let tb = TASKBAR_CREATED.load(Ordering::Relaxed);
    match msg {
        WM_DISPLAYCHANGE => post_event(hwnd, EV_DISPLAY),
        WM_POWERBROADCAST => {
            if wp.0 == PBT_APMPOWERSTATUSCHANGE as usize {
                post_event(hwnd, EV_POWER);
            }
            return LRESULT(1);
        }
        WM_WTSSESSION_CHANGE => match wp.0 {
            WTS_SESSION_LOCK => post_event(hwnd, EV_LOCK),
            WTS_SESSION_UNLOCK => post_event(hwnd, EV_UNLOCK),
            _ => {}
        },
        WM_CLOSE | WM_ENDSESSION => post_event(hwnd, EV_QUIT),
        tray::WM_APP_TRAY => match tray::classify(lp) {
            tray::Click::Open => post_event(hwnd, EV_TRAY_OPEN),
            tray::Click::Menu => post_event(hwnd, EV_TRAY_MENU),
            tray::Click::Other => {}
        },
        m if tb != 0 && m == tb => post_event(hwnd, EV_EXPLORER),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

/// WinEvent hook callback (foreground changes, minimise/restore). Windows calls it on
/// our thread; all it does is nudge the message loop.
///
/// # Safety
/// Only meant to be registered with `SetWinEventHook`.
pub unsafe extern "system" fn win_event(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    let h = MAIN_HWND.load(Ordering::Relaxed);
    if h != 0 {
        post_event(HWND(h as *mut _), EV_FOREGROUND);
    }
}
