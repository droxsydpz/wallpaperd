//! Client side of the control pipe (used by `wallpaperctl` and the GUI).

use crate::{Request, Response, PIPE_NAME};
use std::io::{self, BufRead, BufReader, Write};
use std::time::Duration;

const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_PIPE_BUSY: i32 = 231;

/// Send one request and wait for the reply.
pub fn request(req: &Request) -> io::Result<Response> {
    let mut pipe = open_pipe()?;
    let mut line = serde_json::to_string(req)?;
    line.push('\n');
    pipe.write_all(line.as_bytes())?;
    pipe.flush()?;
    let mut reader = BufReader::new(pipe);
    let mut reply = String::new();
    reader.read_line(&mut reply)?;
    serde_json::from_str(&reply).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Is the daemon running and answering?
pub fn is_running() -> bool {
    request(&Request::Status).is_ok()
}

fn open_pipe() -> io::Result<std::fs::File> {
    // The daemon serves one client at a time; if it's busy, wait briefly.
    for _ in 0..40 {
        match std::fs::OpenOptions::new().read(true).write(true).open(PIPE_NAME) {
            Ok(f) => return Ok(f),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(e) if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND) => {
                return Err(io::Error::new(io::ErrorKind::NotFound, "wallpaperd is not running"))
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::TimedOut, "wallpaperd is busy"))
}
