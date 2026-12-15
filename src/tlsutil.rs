//! TLS policy: certificate probing, warning text, and the accept prompt.

use std::fmt;
use std::io::{BufRead, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme};
use rustls_platform_verifier::BuilderVerifierExt;

use crate::ost::BaseUrl;

const DIAL_TIMEOUT: Duration = Duration::from_secs(10);

/// The rustls crypto provider used for every connection: ring.
///
/// rustls deprecates ring's provider because it lacks post-quantum key exchange.
/// That is irrelevant for a LAN speed test, and ring cross-compiles to every
/// release target without cmake (unlike aws-lc-rs).
pub fn crypto_provider() -> Arc<CryptoProvider> {
    static PROVIDER: OnceLock<Arc<CryptoProvider>> = OnceLock::new();
    PROVIDER
        .get_or_init(|| {
            #[allow(deprecated)]
            let p = rustls::crypto::ring::default_provider();
            Arc::new(p)
        })
        .clone()
}

/// Summary of the server's leaf certificate, for the warning text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerCert {
    pub subject: String,
    pub issuer: String,
    /// RFC 3339, UTC.
    pub not_after: String,
}

/// A TLS certificate verification failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertFailure {
    pub url: String,
    pub reason: String,
    pub peer: Option<PeerCert>,
}

impl fmt::Display for CertFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.reason.is_empty() {
            f.write_str("tls certificate verification failed")
        } else {
            f.write_str(&self.reason)
        }
    }
}

/// Outcome of a failed [`probe_tls`].
#[derive(Debug)]
pub enum ProbeError {
    /// The certificate did not verify.
    Cert(CertFailure),
    /// Network or handshake failure unrelated to the certificate.
    Other(String),
}

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProbeError::Cert(c) => write!(f, "{c}"),
            ProbeError::Other(m) => f.write_str(m),
        }
    }
}

/// Performs a verified TLS handshake with `base` (no-op for http).
///
/// On a certificate failure, re-connects without verification to read the
/// server's certificate for the warning.
pub fn probe_tls(base: &BaseUrl, timeout: Duration) -> Result<(), ProbeError> {
    if base.scheme != "https" {
        return Ok(());
    }
    let deadline = Instant::now() + timeout;
    let config = ClientConfig::builder_with_provider(crypto_provider())
        .with_safe_default_protocol_versions()
        .and_then(|b| b.with_platform_verifier())
        .map_err(|e| ProbeError::Other(format!("tls setup: {e}")))?
        .with_no_client_auth();

    match handshake(base, Arc::new(config), deadline) {
        Ok(()) => Ok(()),
        Err(HandshakeError::Cert(e)) => {
            let peer = capture_peer_cert(base, deadline);
            Err(ProbeError::Cert(CertFailure {
                url: base.raw.clone(),
                reason: describe_rustls_error(&e),
                peer,
            }))
        }
        Err(HandshakeError::Other(m)) => Err(ProbeError::Other(m)),
    }
}

enum HandshakeError {
    Cert(rustls::Error),
    Other(String),
}

fn handshake(
    base: &BaseUrl,
    config: Arc<ClientConfig>,
    deadline: Instant,
) -> Result<(), HandshakeError> {
    let other = |m: String| HandshakeError::Other(m);
    let addr = format!("{}:{}", base.hostname(), base.port());
    let host_port = (base.hostname(), base.port());
    let resolved: Vec<_> = host_port
        .to_socket_addrs()
        .map_err(|e| other(format!("dial tcp {addr}: {e}")))?
        .collect();
    let addrs = crate::ost::order_addrs(&resolved);
    let mut last = None;
    let mut tcp = None;
    for a in addrs {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match TcpStream::connect_timeout(&a, remaining.min(DIAL_TIMEOUT)) {
            Ok(s) => {
                tcp = Some(s);
                break;
            }
            Err(e) => last = Some(e),
        }
    }
    let mut tcp = tcp.ok_or_else(|| {
        other(format!(
            "dial tcp {addr}: {}",
            last.map_or_else(|| "i/o timeout".to_string(), |e| e.to_string())
        ))
    })?;
    let name = ServerName::try_from(base.hostname().to_string())
        .map_err(|e| other(format!("invalid server name {:?}: {e}", base.hostname())))?;
    let mut conn = ClientConnection::new(config, name).map_err(|e| other(format!("tls: {e}")))?;
    while conn.is_handshaking() {
        // Re-arm the socket timeouts each round so a server trickling bytes
        // cannot stretch the probe past its overall deadline.
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(other(format!("tls handshake with {addr}: i/o timeout")));
        }
        let _ = tcp.set_read_timeout(Some(remaining.min(DIAL_TIMEOUT)));
        let _ = tcp.set_write_timeout(Some(remaining.min(DIAL_TIMEOUT)));
        if let Err(e) = conn.complete_io(&mut tcp) {
            let tls_err = e
                .get_ref()
                .and_then(|i| i.downcast_ref::<rustls::Error>())
                .cloned();
            return Err(match tls_err {
                Some(t) if crate::ost::is_rustls_cert_error(&t) => HandshakeError::Cert(t),
                Some(t) => other(format!("tls: {t}")),
                None => other(format!("tls handshake with {addr}: {e}")),
            });
        }
    }
    conn.send_close_notify();
    let _ = conn.complete_io(&mut tcp);
    Ok(())
}

fn describe_rustls_error(e: &rustls::Error) -> String {
    match e {
        rustls::Error::InvalidCertificate(c) => format!("invalid peer certificate: {c:?}"),
        other => other.to_string(),
    }
}

/// Accepts any certificate and remembers the leaf.
#[derive(Debug)]
struct CapturingVerifier {
    provider: Arc<CryptoProvider>,
    leaf: Mutex<Option<Vec<u8>>>,
}

impl ServerCertVerifier for CapturingVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        *self.leaf.lock().unwrap() = Some(end_entity.to_vec());
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn capture_peer_cert(base: &BaseUrl, deadline: Instant) -> Option<PeerCert> {
    let provider = crypto_provider();
    let verifier = Arc::new(CapturingVerifier {
        provider: provider.clone(),
        leaf: Mutex::new(None),
    });
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .ok()?
        .dangerous()
        .with_custom_certificate_verifier(verifier.clone())
        .with_no_client_auth();
    let _ = handshake(base, Arc::new(config), deadline);
    let der = verifier.leaf.lock().unwrap().take()?;
    parse_peer_cert(&der)
}

/// Extracts subject, issuer and expiry from a DER certificate.
pub fn parse_peer_cert(der: &[u8]) -> Option<PeerCert> {
    let (_, cert) = x509_parser::parse_x509_certificate(der).ok()?;
    let not_after = cert
        .validity()
        .not_after
        .to_datetime()
        .replace_nanosecond(0)
        .ok()?
        .format(&time::format_description::well_known::Rfc3339)
        .ok()?;
    Some(PeerCert {
        subject: cert.subject().to_string(),
        issuer: cert.issuer().to_string(),
        not_after,
    })
}

/// Multi-line warning for stderr.
pub fn format_cert_warning(cf: &CertFailure) -> String {
    let mut s = format!(
        "WARNING: TLS certificate verification failed for {}\n",
        cf.url
    );
    if !cf.reason.is_empty() {
        s += &format!("  reason: {}\n", cf.reason);
    }
    if let Some(p) = &cf.peer {
        s += &format!("  subject: {}\n", p.subject);
        s += &format!("  issuer:  {}\n", p.issuer);
        s += &format!("  notAfter: {}\n", p.not_after);
    }
    s
}

/// Asks the user whether to accept an untrusted certificate. EOF means no.
pub fn confirm_accept(r: &mut impl BufRead, w: &mut impl Write) -> std::io::Result<bool> {
    write!(w, "\nAccept this certificate and continue? [y/N]: ")?;
    w.flush()?;
    let mut line = String::new();
    r.read_line(&mut line)?;
    let line = line.trim().to_ascii_lowercase();
    Ok(line == "y" || line == "yes")
}

/// How to handle a certificate failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Ask the user.
    Prompt,
    /// `-k`: verification already disabled.
    Insecure,
    /// Non-interactive without `-y`.
    Refuse,
    /// `-y`: accept after the warning.
    Yes,
}

/// Chooses how to handle a certificate failure.
pub fn decide_action(stdin_is_tty: bool, insecure: bool, yes: bool) -> Action {
    if insecure {
        Action::Insecure
    } else if yes {
        Action::Yes
    } else if !stdin_is_tty {
        Action::Refuse
    } else {
        Action::Prompt
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ost::parse_server_url;

    #[test]
    fn decide() {
        let cases = [
            ("insecure wins", true, true, false, Action::Insecure),
            ("insecure wins over yes", true, true, true, Action::Insecure),
            ("yes", true, false, true, Action::Yes),
            ("yes non-tty", false, false, true, Action::Yes),
            ("prompt", true, false, false, Action::Prompt),
            ("refuse non-tty", false, false, false, Action::Refuse),
        ];
        for (name, tty, insecure, yes, want) in cases {
            assert_eq!(decide_action(tty, insecure, yes), want, "{name}");
        }
    }

    #[test]
    fn confirm() {
        let mut out = Vec::new();
        assert!(confirm_accept(&mut "yes\n".as_bytes(), &mut out).unwrap());
        assert!(confirm_accept(&mut " Y \n".as_bytes(), &mut out).unwrap());
        assert!(!confirm_accept(&mut "n\n".as_bytes(), &mut out).unwrap());
        assert!(!confirm_accept(&mut "".as_bytes(), &mut out).unwrap());
        assert!(String::from_utf8(out).unwrap().contains("[y/N]"));
    }

    #[test]
    fn warning_text() {
        let s = format_cert_warning(&CertFailure {
            url: "https://192.168.0.103:3001".into(),
            reason: "invalid peer certificate: UnknownIssuer".into(),
            peer: Some(PeerCert {
                subject: "CN=test".into(),
                issuer: "CN=test".into(),
                not_after: "2030-01-01T00:00:00Z".into(),
            }),
        });
        assert!(s.starts_with("WARNING"));
        assert!(s.contains("192.168.0.103"));
        assert!(s.contains("  subject: CN=test\n"));
        assert!(s.contains("  notAfter: 2030-01-01T00:00:00Z\n"));
    }

    #[test]
    fn probe_http_is_noop() {
        let b = parse_server_url("http://127.0.0.1:1").unwrap();
        assert!(probe_tls(&b, Duration::from_secs(1)).is_ok());
    }

    #[test]
    fn probe_connection_refused_is_not_cert_error() {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let b = parse_server_url(&format!("https://127.0.0.1:{port}")).unwrap();
        match probe_tls(&b, Duration::from_secs(5)) {
            Err(ProbeError::Other(m)) => assert!(m.starts_with("dial tcp"), "{m}"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn probe_self_signed_reports_cert_failure() {
        let srv = crate::ost::testserver::TlsTestServer::start();
        let b = parse_server_url(&srv.url()).unwrap();
        match probe_tls(&b, Duration::from_secs(10)) {
            Err(ProbeError::Cert(cf)) => {
                assert_eq!(cf.url, srv.url());
                assert!(cf.reason.contains("certificate"), "{}", cf.reason);
                let peer = cf.peer.clone().expect("peer certificate captured");
                assert!(!peer.subject.is_empty());
                assert!(peer.not_after.ends_with('Z'), "{}", peer.not_after);
                assert!(format_cert_warning(&cf).contains("  subject: "));
            }
            other => panic!("expected cert failure, got {other:?}"),
        }
    }
}
