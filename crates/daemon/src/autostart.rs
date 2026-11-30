//! Run-at-login via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//!
//! A Windows *service* can't be used: services run in session 0 and can't reach the
//! user's desktop. A per-user Run entry starts us in the user's session at login.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::*;

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("wallpaperd");

pub fn set(enabled: bool) -> Result<(), String> {
    unsafe {
        if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let val = format!("\"{}\"", exe.display());
            let wide: Vec<u16> = val.encode_utf16().chain(std::iter::once(0)).collect();
            let r = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ.0,
                Some(wide.as_ptr() as *const _),
                (wide.len() * 2) as u32,
            );
            if r != ERROR_SUCCESS {
                return Err(format!("registry write failed: {}", r.0));
            }
        } else {
            let r = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
            if r != ERROR_SUCCESS && r != ERROR_FILE_NOT_FOUND {
                return Err(format!("registry delete failed: {}", r.0));
            }
        }
    }
    Ok(())
}

pub fn is_enabled() -> bool {
    let mut size = 0u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, None, None, Some(&mut size)) == ERROR_SUCCESS
    }
}
