//! Calls from the page: `window.ipc.postMessage({id, op, args})`.
//!
//! Each call runs on its own thread (pipe I/O and dialogs block) and answers with
//! `wp._reply(id, ok, value)` on the UI thread.

use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_Pictures, FOLDERID_Videos, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
use wp_protocol::{client, Request};

const DETACHED_PROCESS: u32 = 0x8;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
const MAX_ENTRIES: usize = 3000;

#[derive(Deserialize)]
struct Call {
    id: u64,
    op: String,
    #[serde(default)]
    args: Value,
}

pub fn handle(body: String) {
    let Ok(call) = serde_json::from_str::<Call>(&body) else { return };
    std::thread::spawn(move || {
        let (ok, value) = match run(&call.op, call.args) {
            Ok(v) => (true, v),
            Err(e) => (false, Value::String(e)),
        };
        crate::eval_later(format!("wp._reply({}, {ok}, {value})", call.id));
    });
}

fn run(op: &str, a: Value) -> Result<Value, String> {
    let s = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    match op {
        "request" => daemon(a),
        "start_daemon" => start_daemon(),
        "pick_file" => pick_file(&a),
        "pick_folder" => Ok(rfd::FileDialog::new()
            .set_parent(&crate::Parent(crate::main_hwnd().0 as isize))
            .set_title(if s("title").is_empty() { "Choose a folder".into() } else { s("title") })
            .pick_folder()
            .map(|p| json!(p.display().to_string()))
            .unwrap_or(Value::Null)),
        "list_dir" => list_dir(Path::new(&s("path"))),
        "folders" => Ok(folders()),
        "open" => open(&s("path"), a.get("edit").and_then(Value::as_bool).unwrap_or(false)),
        "set_theme" => {
            crate::set_theme(a.get("dark").and_then(Value::as_bool));
            Ok(Value::Null)
        }
        "read_log" => read_log(a.get("bytes").and_then(Value::as_u64).unwrap_or(48 * 1024)),
        _ => Err(format!("unknown op {op}")),
    }
}

fn daemon(req: Value) -> Result<Value, String> {
    let req: Request = serde_json::from_value(req).map_err(|e| format!("bad request: {e}"))?;
    match client::request(&req) {
        Ok(r) if r.ok => Ok(r.data),
        Ok(r) => Err(r.error.unwrap_or_else(|| "request failed".into())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err("not_running".into()),
        Err(e) => Err(e.to_string()),
    }
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

fn start_daemon() -> Result<Value, String> {
    if client::is_running() {
        return Ok(Value::Null);
    }
    let exe = exe_dir().map(|d| d.join("wallpaperd.exe")).filter(|p| p.is_file()).ok_or("wallpaperd.exe isn't next to the GUI")?;
    std::process::Command::new(exe)
        .creation_flags(DETACHED_PROCESS)
        .spawn()
        .map_err(|e| format!("couldn't start wallpaperd: {e}"))?;
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        if client::is_running() {
            return Ok(Value::Null);
        }
    }
    Err("wallpaperd started but isn't answering; check the log".into())
}

fn pick_file(a: &Value) -> Result<Value, String> {
    let exts: Vec<String> = a
        .get("exts")
        .and_then(Value::as_array)
        .map(|v| v.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    let mut d = rfd::FileDialog::new().set_parent(&crate::Parent(crate::main_hwnd().0 as isize)).set_title("Choose a wallpaper");
    if !exts.is_empty() {
        d = d.add_filter("Wallpapers", &exts);
    }
    d = d.add_filter("All files", &["*"]);
    Ok(d.pick_file().map(|p| json!(p.display().to_string())).unwrap_or(Value::Null))
}

fn list_dir(dir: &Path) -> Result<Value, String> {
    let rd = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for entry in rd.flatten().take(MAX_ENTRIES) {
        let Ok(meta) = entry.metadata() else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || meta.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0 {
            continue;
        }
        let path = entry.path().display().to_string();
        if meta.is_dir() {
            let web = entry.path().join("index.html").is_file();
            dirs.push(json!({ "name": name, "path": path, "web": web }));
        } else {
            let ext = Path::new(&name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
            files.push(json!({ "name": name, "path": path, "ext": ext, "size": meta.len(), "mtime": mtime }));
        }
    }
    let key = |v: &Value| v["name"].as_str().unwrap_or("").to_lowercase();
    dirs.sort_by_key(key);
    files.sort_by_key(key);
    let parent = dir.parent().map(|p| p.display().to_string());
    Ok(json!({ "path": dir.display().to_string(), "parent": parent, "dirs": dirs, "files": files }))
}

fn known_folder(id: &windows::core::GUID) -> Option<String> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

fn folders() -> Value {
    let mut out = Vec::new();
    let mut add = |name: &str, icon: &str, path: Option<String>| {
        if let Some(p) = path.filter(|p| Path::new(p).is_dir()) {
            out.push(json!({ "name": name, "icon": icon, "path": p }));
        }
    };
    add("Pictures", "image", known_folder(&FOLDERID_Pictures));
    add("Videos", "video", known_folder(&FOLDERID_Videos));
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    add("Windows", "windows", Some(format!(r"{windir}\Web\Wallpaper")));
    add("Examples", "sparkle", exe_dir().map(|d| d.join("examples").display().to_string()));
    Value::Array(out)
}

fn open(path: &str, edit: bool) -> Result<Value, String> {
    let p = Path::new(path);
    let mut cmd = if edit {
        let mut c = std::process::Command::new("notepad.exe");
        c.arg(p);
        c
    } else if p.is_file() {
        let mut c = std::process::Command::new("explorer.exe");
        c.raw_arg(format!("/select,\"{}\"", p.display()));
        c
    } else {
        let mut c = std::process::Command::new("explorer.exe");
        c.arg(p);
        c
    };
    cmd.creation_flags(CREATE_NO_WINDOW).spawn().map_err(|e| e.to_string())?;
    Ok(Value::Null)
}

fn read_log(bytes: u64) -> Result<Value, String> {
    let path = std::env::var_os("LOCALAPPDATA")
        .map(|d| Path::new(&d).join("wallpaperd").join("wallpaperd.log"))
        .ok_or("LOCALAPPDATA isn't set")?;
    let mut f = match std::fs::File::open(&path) {
        Ok(f) => f,
        Err(_) => return Ok(json!({ "path": path.display().to_string(), "text": "" })),
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(bytes);
    f.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    let mut text = String::from_utf8_lossy(&buf).into_owned();
    if start > 0 {
        // Drop the partial first line.
        if let Some(i) = text.find('\n') {
            text.drain(..=i);
        }
    }
    Ok(json!({ "path": path.display().to_string(), "text": text }))
}
