//! Minimal HTTP/1.1 keep-alive server for tests (stands in for OpenSpeedTest).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread;

pub(crate) struct TestServer {
    port: u16,
}

#[derive(Clone, Copy)]
struct Behavior {
    download_status: u16,
    upload_status: u16,
}

const PAYLOAD: usize = 64 * 1024;

impl TestServer {
    pub fn start() -> Self {
        Self::spawn(Behavior { download_status: 200, upload_status: 200 })
    }

    pub fn start_with_status(status: u16) -> Self {
        Self::spawn(Behavior { download_status: status, upload_status: status })
    }

    pub fn start_with_upload_status(status: u16) -> Self {
        Self::spawn(Behavior { download_status: 200, upload_status: status })
    }

    fn spawn(b: Behavior) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                thread::spawn(move || {
                    let _ = handle(stream, b);
                });
            }
        });
        TestServer { port }
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

/// Serves requests on one connection until the client closes it.
pub(crate) fn handle<S: Read + Write>(stream: S, b: Behavior) -> std::io::Result<()> {
    let mut r = BufReader::new(stream);
    loop {
        let mut line = String::new();
        if r.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let mut parts = line.split_whitespace();
        let method = parts.next().unwrap_or("").to_string();
        let path = parts.next().unwrap_or("").to_string();
        let mut content_length = 0usize;
        loop {
            let mut h = String::new();
            r.read_line(&mut h)?;
            let h = h.trim_end();
            if h.is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                if k.eq_ignore_ascii_case("content-length") {
                    content_length = v.trim().parse().unwrap_or(0);
                }
            }
        }
        std::io::copy(&mut (&mut r).take(content_length as u64), &mut std::io::sink())?;

        let (status, body): (u16, Vec<u8>) = if path.starts_with("/downloading") && method == "GET" {
            (b.download_status, vec![b'x'; PAYLOAD])
        } else if path.starts_with("/upload") && method == "POST" {
            (b.upload_status, Vec::new())
        } else {
            (404, b"not found".to_vec())
        };
        let reason = match status {
            200 => "OK",
            404 => "Not Found",
            500 => "Internal Server Error",
            _ => "Status",
        };
        let w = r.get_mut();
        write!(w, "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\n\r\n", body.len())?;
        w.write_all(&body)?;
        w.flush()?;
    }
}

#[allow(dead_code)]
pub(crate) fn handle_ok<S: Read + Write>(stream: S) -> std::io::Result<()> {
    handle(stream, Behavior { download_status: 200, upload_status: 200 })
}
