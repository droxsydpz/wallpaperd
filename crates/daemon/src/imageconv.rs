//! Pictures Windows can't decode on this PC are converted to PNG once, with the mpv that
//! ships in the video plugin, and the PNG is shown instead.
//!
//! Which formats Windows can read depends on the codecs installed: HEIC usually needs
//! extra extensions, AVIF depends on the Windows version, and some TIFF variants aren't
//! supported at all. mpv reads all of them, so every format wallpaperd lists works.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A path Windows can show as wallpaper: the picture itself, or a converted copy.
pub fn displayable(path: &str) -> Result<String, String> {
    if windows_can_decode(path) {
        return Ok(path.to_string());
    }
    let out = cache_path(path)?;
    if out.is_file() && windows_can_decode(&out.display().to_string()) {
        return Ok(out.display().to_string());
    }
    convert(path, &out)?;
    crate::log!("converted {path} to PNG, because Windows can't decode it on this PC");
    Ok(out.display().to_string())
}

/// Actually decode one pixel, not just open the file: with some codecs (HEIC without
/// the HEVC extension, for one) opening works and decoding fails.
fn windows_can_decode(path: &str) -> bool {
    unsafe {
        let Ok(factory) = CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
        else {
            return false;
        };
        let Ok(decoder) =
            factory.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
        else {
            return false;
        };
        let Ok(frame) = decoder.GetFrame(0) else { return false };
        let Ok(bgra) = factory.CreateFormatConverter() else { return false };
        if bgra
            .Initialize(&frame, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)
            .is_err()
        {
            return false;
        }
        let mut px = [0u8; 4];
        let one = WICRect { X: 0, Y: 0, Width: 1, Height: 1 };
        bgra.CopyPixels(&one, 4, &mut px).is_ok()
    }
}

/// `%LOCALAPPDATA%\wallpaperd\converted\<hash>.png`, keyed by path, size and date, so an
/// edited picture is converted again.
fn cache_path(path: &str) -> Result<PathBuf, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?;
    let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs());
    let mut h: u64 = 0xcbf2_9ce4_8422_2325; // FNV-1a
    for b in path.to_lowercase().bytes().chain(meta.len().to_le_bytes()).chain(modified.unwrap_or(0).to_le_bytes()) {
        h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA isn't set")?;
    let dir = PathBuf::from(local).join("wallpaperd").join("converted");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join(format!("{h:016x}.png")))
}

fn convert(path: &str, out: &Path) -> Result<(), String> {
    let mpv = find_mpv().ok_or("Windows can't decode this picture, and mpv (needed to convert it) wasn't found")?;
    let tmp = out.with_extension("tmp.png");
    let _ = std::fs::remove_file(&tmp);
    let mut child = std::process::Command::new(&mpv)
        .arg(path)
        .arg(format!("--o={}", tmp.display()))
        .args(["--of=image2", "--ovc=png", "--frames=1", "--no-audio", "--no-config", "--really-quiet"])
        // Started without a console, mpv otherwise sits idle after writing the file.
        .args(["--idle=no", "--keep-open=no"])
        .stdin(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("couldn't start mpv to convert the picture: {e}"))?;
    // Runs on the daemon's main thread, so keep this well under the 15 s a control
    // request waits for an answer. A picture converts in well under a second.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&tmp);
                return Err("converting the picture took too long".into());
            }
        }
    }
    if !tmp.is_file() || !windows_can_decode(&tmp.display().to_string()) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("{path} couldn't be converted; the file may be damaged"));
    }
    std::fs::rename(&tmp, out).map_err(|e| e.to_string())
}

/// The mpv shipped with the video plugin, or one installed elsewhere.
fn find_mpv() -> Option<PathBuf> {
    let mut cands = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
        cands.push(dir.join("plugins").join("video").join("mpv").join("mpv.exe"));
        cands.push(dir.join("plugins").join("video").join("mpv.exe"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        cands.extend(std::env::split_paths(&path).map(|d| d.join("mpv.exe")));
    }
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        cands.push(PathBuf::from(pf).join("MPV Player").join("mpv.exe"));
    }
    cands.into_iter().find(|p| p.is_file())
}
