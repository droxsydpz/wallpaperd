//! Thumbnails from the Windows shell (the same ones Explorer shows, so videos work
//! wherever a codec is installed), encoded as small JPEGs on a few worker threads.

use crate::protocol::{jpeg, status};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;
use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STREAM_SEEK_CUR,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_THUMBNAILONLY};
use wry::http::StatusCode;
use wry::RequestAsyncResponder;

const WORKERS: usize = 3;
const CACHE_MAX: usize = 400;

struct Job {
    path: String,
    size: u32,
    responder: RequestAsyncResponder,
}

type Cache = Mutex<HashMap<(String, u32), (Option<SystemTime>, Arc<Vec<u8>>)>>;

static QUEUE: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();
static CACHE: OnceLock<Cache> = OnceLock::new();

pub fn queue(path: String, size: u32, responder: RequestAsyncResponder) {
    let tx = QUEUE.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..WORKERS {
            let rx = rx.clone();
            std::thread::spawn(move || worker(rx));
        }
        Mutex::new(tx)
    });
    let _ = tx.lock().unwrap().send(Job { path, size, responder });
}

fn worker(rx: Arc<Mutex<Receiver<Job>>>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    loop {
        let job = match rx.lock().unwrap().recv() {
            Ok(j) => j,
            Err(_) => return,
        };
        match thumbnail(&job.path, job.size) {
            Some(bytes) => job.responder.respond(jpeg(bytes.as_ref().clone())),
            None => job.responder.respond(status(StatusCode::NOT_FOUND)),
        }
    }
}

fn thumbnail(path: &str, size: u32) -> Option<Arc<Vec<u8>>> {
    let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let cache = CACHE.get_or_init(Default::default);
    let key = (path.to_string(), size);
    if let Some((t, bytes)) = cache.lock().unwrap().get(&key) {
        if *t == mtime {
            return Some(bytes.clone());
        }
    }
    let bytes = Arc::new(unsafe { make(path, size) }.ok()?);
    let mut c = cache.lock().unwrap();
    if c.len() >= CACHE_MAX {
        c.clear();
    }
    c.insert(key, (mtime, bytes.clone()));
    Some(bytes)
}

unsafe fn make(path: &str, size: u32) -> windows::core::Result<Vec<u8>> {
    let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
    // THUMBNAILONLY: fail instead of returning a file-type icon; the page draws its own placeholder.
    let bmp = item.GetImage(SIZE { cx: size as i32, cy: size as i32 }, SIIGBF_BIGGERSIZEOK | SIIGBF_THUMBNAILONLY)?;
    let out = encode_jpeg(bmp);
    let _ = DeleteObject(bmp.into());
    out
}

unsafe fn encode_jpeg(bmp: windows::Win32::Graphics::Gdi::HBITMAP) -> windows::core::Result<Vec<u8>> {
    let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let source = factory.CreateBitmapFromHBITMAP(bmp, Default::default(), WICBitmapIgnoreAlpha)?;
    let converter = factory.CreateFormatConverter()?;
    converter.Initialize(&source, &GUID_WICPixelFormat24bppBGR, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
    let (mut w, mut h) = (0u32, 0u32);
    converter.GetSize(&mut w, &mut h)?;

    let stream = CreateStreamOnHGlobal(Default::default(), true)?;
    let encoder = factory.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
    encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
    let mut frame = None;
    let mut props = None;
    encoder.CreateNewFrame(&mut frame, &mut props)?;
    let frame = frame.ok_or_else(windows::core::Error::empty)?;
    frame.Initialize(props.as_ref())?;
    frame.SetSize(w, h)?;
    let mut fmt = GUID_WICPixelFormat24bppBGR;
    frame.SetPixelFormat(&mut fmt)?;
    frame.WriteSource(&converter.cast::<IWICBitmapSource>()?, std::ptr::null())?;
    frame.Commit()?;
    encoder.Commit()?;

    // The HGLOBAL can be bigger than what was written; the stream position is the length.
    let mut end = 0u64;
    stream.Seek(0, STREAM_SEEK_CUR, Some(&mut end))?;
    let hg = GetHGlobalFromStream(&stream)?;
    let len = (end as usize).min(GlobalSize(hg));
    let p = GlobalLock(hg) as *const u8;
    if p.is_null() {
        return Err(windows::core::Error::from_win32());
    }
    let bytes = std::slice::from_raw_parts(p, len).to_vec();
    let _ = GlobalUnlock(hg);
    Ok(bytes)
}
