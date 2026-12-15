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
        Self::spawn(Behavior {
            download_status: 200,
            upload_status: 200,
        })
    }

    pub fn start_with_status(status: u16) -> Self {
        Self::spawn(Behavior {
            download_status: status,
            upload_status: status,
        })
    }

    pub fn start_with_upload_status(status: u16) -> Self {
        Self::spawn(Behavior {
            download_status: 200,
            upload_status: status,
        })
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
fn handle<S: Read + Write>(stream: S, b: Behavior) -> std::io::Result<()> {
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
        std::io::copy(
            &mut (&mut r).take(content_length as u64),
            &mut std::io::sink(),
        )?;

        let (status, body): (u16, Vec<u8>) = if path.starts_with("/downloading") && method == "GET"
        {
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
        use std::sync::Arc;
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
                    let _ = handle(
                        stream,
                        Behavior {
                            download_status: 200,
                            upload_status: 200,
                        },
                    );
                });
            }
        });
        TlsTestServer { port }
    }

    pub fn url(&self) -> String {
        format!("https://127.0.0.1:{}", self.port)
    }
}
