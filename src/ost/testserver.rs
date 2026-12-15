//! Minimal HTTP/1.1 keep-alive server for tests (stands in for OpenSpeedTest).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

pub(crate) struct TestServer {
    port: u16,
    served: Arc<AtomicU64>,
}

#[derive(Clone, Copy)]
struct Behavior {
    download_status: u16,
    upload_status: u16,
    /// Answer `Range: bytes=0-0` with 206 and one byte, like OpenSpeedTest's nginx.
    honor_range: bool,
}

const OK: Behavior = Behavior {
    download_status: 200,
    upload_status: 200,
    honor_range: true,
};

const PAYLOAD: usize = 64 * 1024;

impl TestServer {
    pub fn start() -> Self {
        Self::spawn(OK)
    }

    pub fn start_ignoring_range() -> Self {
        Self::spawn(Behavior {
            honor_range: false,
            ..OK
        })
    }

    pub fn start_with_status(status: u16) -> Self {
        Self::spawn(Behavior {
            download_status: status,
            upload_status: status,
            ..OK
        })
    }

    pub fn start_with_upload_status(status: u16) -> Self {
        Self::spawn(Behavior {
            upload_status: status,
            ..OK
        })
    }

    fn spawn(b: Behavior) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let served = Arc::new(AtomicU64::new(0));
        let counter = served.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let counter = counter.clone();
                thread::spawn(move || {
                    let _ = handle(stream, b, &counter);
                });
            }
        });
        TestServer { port, served }
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Total `/downloading` body bytes sent so far.
    pub fn payload_bytes_served(&self) -> u64 {
        self.served.load(Ordering::SeqCst)
    }
}

/// Serves requests on one connection until the client closes it.
fn handle<S: Read + Write>(stream: S, b: Behavior, served: &AtomicU64) -> std::io::Result<()> {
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
        let mut first_byte_only = false;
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
                } else if k.eq_ignore_ascii_case("range") {
                    first_byte_only = v.trim() == "bytes=0-0";
                }
            }
        }
        std::io::copy(
            &mut (&mut r).take(content_length as u64),
            &mut std::io::sink(),
        )?;

        let (status, body): (u16, Vec<u8>) = if path.starts_with("/downloading") && method == "GET"
        {
            let ok = b.download_status == 200;
            let body = if ok && b.honor_range && first_byte_only {
                vec![b'x'; 1]
            } else {
                vec![b'x'; PAYLOAD]
            };
            served.fetch_add(body.len() as u64, Ordering::SeqCst);
            let status = if ok && b.honor_range && first_byte_only {
                206
            } else {
                b.download_status
            };
            (status, body)
        } else if path.starts_with("/upload") && method == "POST" {
            (b.upload_status, Vec::new())
        } else {
            (404, b"not found".to_vec())
        };
        let reason = match status {
            200 => "OK",
            206 => "Partial Content",
            404 => "Not Found",
            500 => "Internal Server Error",
            _ => "Status",
        };
        let w = r.get_mut();
        write!(
            w,
            "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )?;
        w.write_all(&body)?;
        w.flush()?;
    }
}

/// HTTPS variant of [`TestServer`] with a fresh self-signed certificate for
/// `localhost` / `127.0.0.1`.
pub(crate) struct TlsTestServer {
    port: u16,
}

impl TlsTestServer {
    pub fn start() -> Self {
        let ck = rcgen::generate_simple_self_signed(vec![
            "localhost".to_string(),
            "127.0.0.1".to_string(),
        ])
        .unwrap();
        let key = rustls::pki_types::PrivateKeyDer::Pkcs8(ck.signing_key.serialize_der().into());
        let config = Arc::new(
            rustls::ServerConfig::builder_with_provider(crate::tlsutil::crypto_provider())
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(vec![ck.cert.der().clone()], key)
                .unwrap(),
        );
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for tcp in listener.incoming().flatten() {
                let config = config.clone();
                thread::spawn(move || {
                    let conn = rustls::ServerConnection::new(config).unwrap();
                    let stream = rustls::StreamOwned::new(conn, tcp);
                    let _ = handle(stream, OK, &AtomicU64::new(0));
                });
            }
        });
        TlsTestServer { port }
    }

    pub fn url(&self) -> String {
        format!("https://127.0.0.1:{}", self.port)
    }
}

/// Accepts connections and never answers (a stalled server).
pub(crate) struct StallServer {
    port: u16,
}

impl StallServer {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            let mut held = Vec::new();
            for stream in listener.incoming().flatten() {
                held.push(stream);
            }
        });
        StallServer { port }
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}
