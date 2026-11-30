//! Control pipe server: one JSON request line in, one JSON response line out.

use crate::events::{MainMsg, Waker};
use crate::log;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::mem::ManuallyDrop;
use std::os::windows::io::FromRawHandle;
use std::sync::mpsc;
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_PIPE_CONNECTED};
use windows::Win32::Storage::FileSystem::{
    FlushFileBuffers, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::*;
use wp_protocol::{Request, Response, PIPE_NAME};

const MAX_REQUEST: u64 = 1 << 20;

pub fn spawn(waker: Waker) {
    let _ = std::thread::Builder::new()
        .name("ipc".into())
        .stack_size(256 * 1024)
        .spawn(move || serve(waker));
}

fn serve(waker: Waker) {
    let name = HSTRING::from(PIPE_NAME);
    loop {
        let pipe = unsafe {
            CreateNamedPipeW(
                &name,
                FILE_FLAGS_AND_ATTRIBUTES(PIPE_ACCESS_DUPLEX.0 | FILE_FLAG_FIRST_PIPE_INSTANCE.0),
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                64 * 1024,
                64 * 1024,
                0,
                None,
            )
        };
        if pipe.is_invalid() {
            log!("CreateNamedPipe failed: {:?}", unsafe { GetLastError() });
            std::thread::sleep(Duration::from_secs(2));
            continue;
        }
        let connected = unsafe { ConnectNamedPipe(pipe, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED };
        if connected {
            // Borrow the handle as a File without taking ownership.
            let file = ManuallyDrop::new(unsafe { File::from_raw_handle(pipe.0) });
            handle_client(&file, &waker);
            unsafe {
                let _ = FlushFileBuffers(pipe);
                let _ = DisconnectNamedPipe(pipe);
            }
        }
        unsafe {
            let _ = CloseHandle(pipe);
        }
    }
}

fn handle_client(file: &File, waker: &Waker) {
    let mut line = String::new();
    if BufReader::new(file.take(MAX_REQUEST)).read_line(&mut line).is_err() {
        return;
    }
    let resp = match serde_json::from_str::<Request>(&line) {
        Ok(req) => {
            let (tx, rx) = mpsc::channel();
            waker.send(MainMsg::Ipc(req, tx));
            rx.recv_timeout(Duration::from_secs(15))
                .unwrap_or_else(|_| Response::err("daemon did not answer in time"))
        }
        Err(e) => Response::err(format!("bad request: {e}")),
    };
    let mut out = serde_json::to_string(&resp).unwrap_or_default();
    out.push('\n');
    let mut w: &File = file;
    let _ = w.write_all(out.as_bytes());
}
