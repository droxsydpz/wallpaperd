//! `http://wp.localhost/`: the embedded UI and shell thumbnails.

use crate::thumbs;
use std::borrow::Cow;
use wry::http::{header, Request, Response, StatusCode};
use wry::{RequestAsyncResponder, WebViewId};

const INDEX: &str = include_str!("../ui/index.html");
const CSS: &str = include_str!("../ui/app.css");
const JS: &str = include_str!("../ui/app.js");

pub fn handle(_id: WebViewId, req: Request<Vec<u8>>, responder: RequestAsyncResponder) {
    let path = req.uri().path();
    match path {
        "/" | "/index.html" => responder.respond(text(INDEX, "text/html; charset=utf-8")),
        "/app.css" => responder.respond(text(CSS, "text/css; charset=utf-8")),
        "/app.js" => responder.respond(text(JS, "text/javascript; charset=utf-8")),
        "/thumb" => {
            let q = req.uri().query().unwrap_or("");
            let (mut file, mut size) = (None, 480u32);
            for pair in q.split('&') {
                match pair.split_once('=') {
                    Some(("p", v)) => file = Some(percent_decode(v)),
                    Some(("s", v)) => size = v.parse().unwrap_or(480).clamp(32, 1600),
                    _ => {}
                }
            }
            match file {
                Some(f) => thumbs::queue(f, size, responder),
                None => responder.respond(status(StatusCode::BAD_REQUEST)),
            }
        }
        _ => responder.respond(status(StatusCode::NOT_FOUND)),
    }
}

fn text(body: &'static str, mime: &str) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, "no-cache")
        .body(Cow::Borrowed(body.as_bytes()))
        .unwrap()
}

pub fn status(code: StatusCode) -> Response<Cow<'static, [u8]>> {
    Response::builder().status(code).body(Cow::Borrowed(&[][..])).unwrap()
}

pub fn jpeg(bytes: Vec<u8>) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .header(header::CONTENT_TYPE, "image/jpeg")
        .header(header::CACHE_CONTROL, "max-age=600")
        .body(Cow::Owned(bytes))
        .unwrap()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
