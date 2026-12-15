use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ureq::tls::{RootCerts, TlsConfig};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

use super::error::Error;
use super::types::TestResult;
use super::url::BaseUrl;

/// User-Agent used when none is configured.
pub const DEFAULT_USER_AGENT: &str = "ost-cli/dev";

/// A shared cancellation flag (set by the Ctrl-C / SIGTERM handler).
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Progress callback for [`Options::on_progress`].
pub type ProgressFn = Box<dyn Fn(&str)>;

/// Options for a full [`Client::run`].
pub struct Options {
    pub connections: usize,
    pub duration: Duration,
    pub ping_samples: usize,
    pub skip_download: bool,
    pub skip_upload: bool,
    /// Called with phase status messages.
    pub on_progress: Option<ProgressFn>,
}

impl Default for Options {
    /// Recommended OpenSpeedTest-like settings.
    fn default() -> Self {
        Options {
            connections: 6,
            duration: Duration::from_secs(15),
            ping_samples: 10,
            skip_download: false,
            skip_upload: false,
            on_progress: None,
        }
    }
}

/// HTTP client settings.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub user_agent: String,
    /// Skip TLS certificate verification (`-k` or an accepted warning).
    pub insecure: bool,
}

impl Default for ClientConfig {
    fn default() -> Self {
        ClientConfig {
            user_agent: DEFAULT_USER_AGENT.to_string(),
            insecure: false,
        }
    }
}

/// Talks to an OpenSpeedTest server. Cheap to clone (the connection pool is shared).
#[derive(Clone)]
pub struct Client {
    pub(crate) agent: ureq::Agent,
    pub(crate) base: BaseUrl,
}

/// Size of the scratch buffer used to drain response bodies.
const READ_BUF: usize = 64 * 1024;

/// Upper bound for one connectivity-check or ping request.
pub(crate) const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a phase waits for its workers to notice cancellation before
/// abandoning any that are stuck in a blocking network call.
pub(crate) const CANCEL_GRACE: Duration = Duration::from_millis(250);

/// How often waiting code re-checks the cancellation flag.
const POLL: Duration = Duration::from_millis(10);

impl Client {
    pub fn new(base: BaseUrl, cfg: &ClientConfig) -> Self {
        let tls = TlsConfig::builder()
            .root_certs(RootCerts::PlatformVerifier)
            .disable_verification(cfg.insecure)
            .unversioned_rustls_crypto_provider(crate::tlsutil::crypto_provider())
            .build();
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .user_agent(cfg.user_agent.as_str())
            .timeout_connect(Some(Duration::from_secs(10)))
            .max_idle_connections(64)
            .max_idle_connections_per_host(32)
            .tls_config(tls)
            .build();
        let agent = ureq::Agent::with_parts(
            config,
            DefaultConnector::default(),
            CachingResolver::default(),
        );
        Client { agent, base }
    }

    /// URL for `path` with a cache-busting query parameter.
    pub(crate) fn url(&self, path: &str, salt: u64) -> String {
        cache_bust(&self.base.endpoint(path), nanos_now().wrapping_add(salt))
    }

    /// GET for the connectivity check and ping samples: asks for only the
    /// first byte of the payload (`Range: bytes=0-0`).
    ///
    /// OpenSpeedTest's `/downloading` is a ~30 MB file; fetching it whole for
    /// the check plus every ping sample moved ~350 MB before the download
    /// phase began. Ping timing is time-to-headers, so it is unaffected.
    /// Servers that ignore `Range` answer 200 with the full body, which still
    /// works (only slower).
    pub(crate) fn get_probe(
        &self,
        url: &str,
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        self.agent
            .get(url)
            .header("Cache-Control", "no-cache")
            .header("Pragma", "no-cache")
            .header("Range", "bytes=0-0")
            .config()
            .timeout_global(Some(PROBE_TIMEOUT))
            .build()
            .call()
    }

    /// GET with no-cache headers; `timeout` bounds the whole call if set.
    pub(crate) fn get(
        &self,
        url: &str,
        timeout: Option<Duration>,
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        self.agent
            .get(url)
            .header("Cache-Control", "no-cache")
            .header("Pragma", "no-cache")
            .config()
            .timeout_global(timeout)
            .build()
            .call()
    }

    /// Verifies the server answers a GET on the download path.
    pub fn check(&self, cancel: &Cancel) -> Result<(), Error> {
        let wrap = |e: Error| e.context("connectivity check failed");
        if cancel.is_cancelled() {
            return Err(wrap(Error::Cancelled));
        }
        let (client, url, stop) = (self.clone(), self.url("/downloading", 0), cancel.clone());
        let status = interruptible(cancel, move || -> Result<_, Error> {
            let mut resp = client.get_probe(&url)?;
            drain(resp.body_mut(), || stop.is_cancelled())?;
            Ok(resp.status())
        })
        .and_then(|r| r)
        .map_err(wrap)?;
        if !status.is_success() {
            return Err(Error::msg(format!(
                "connectivity check: unexpected status {}",
                status_text(status)
            )));
        }
        Ok(())
    }

    /// Runs the connectivity check, ping, and any enabled download/upload phases.
    ///
    /// Always returns the result gathered so far; the error, if any, describes
    /// what failed. A failing phase does not stop later phases.
    pub fn run(&self, cancel: &Cancel, opt: &Options) -> (TestResult, Option<Error>) {
        let connections = opt.connections.clamp(1, 32);
        let duration = if opt.duration.is_zero() {
            Duration::from_secs(15)
        } else {
            opt.duration
        };
        let ping_samples = if opt.ping_samples == 0 {
            10
        } else {
            opt.ping_samples
        };
        let progress = |msg: &str| {
            if let Some(f) = &opt.on_progress {
                f(msg)
            }
        };

        let mut res = TestResult {
            server: self.base.raw.clone(),
            scheme: self.base.scheme.clone(),
            ping: Default::default(),
            download: None,
            upload: None,
            started_at: SystemTime::now(),
        };

        progress("Retrieving server info...");
        if let Err(e) = self.check(cancel) {
            return (res, Some(e));
        }

        progress("Testing latency...");
        match self.ping(cancel, ping_samples) {
            Ok(p) => res.ping = p,
            Err(e) => return (res, Some(e.context("ping"))),
        }

        let mut errs = Vec::new();
        if !opt.skip_download {
            progress("Testing download speed...");
            match self.download(cancel, connections, duration) {
                Ok(d) => res.download = Some(d),
                Err(e) => errs.push(e.context("download")),
            }
        }
        if !opt.skip_upload {
            progress("Testing upload speed...");
            match self.upload(cancel, connections, duration) {
                Ok(u) => res.upload = Some(u),
                Err(e) => errs.push(e.context("upload")),
            }
        }

        // An interrupted run is not a clean success, even if every phase that
        // ran produced a (truncated) result.
        if cancel.is_cancelled() && errs.is_empty() {
            errs.push(Error::Cancelled);
        }

        let err = match errs.len() {
            0 => None,
            1 => errs.pop(),
            _ => Some(Error::Multi(errs)),
        };
        (res, err)
    }
}

/// Runs `f` on a helper thread and waits for it, giving up when `cancel` is set.
///
/// ureq's blocking calls cannot be interrupted, so a request to a stalled
/// server would otherwise ignore Ctrl-C until its timeout. On cancel the helper
/// thread is abandoned (it ends with its timeout or with the process).
pub(crate) fn interruptible<T: Send + 'static>(
    cancel: &Cancel,
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Error> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    loop {
        match rx.recv_timeout(POLL) {
            Ok(v) => return Ok(v),
            Err(RecvTimeoutError::Timeout) if cancel.is_cancelled() => {
                return Err(Error::Cancelled);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return Err(Error::msg("worker thread panicked"));
            }
        }
    }
}

/// Waits for phase workers to finish. After cancellation, waits at most
/// [`CANCEL_GRACE`] and then abandons workers stuck in a blocking call.
pub(crate) fn join_workers(handles: Vec<std::thread::JoinHandle<()>>, cancel: &Cancel) {
    let mut cancelled_at: Option<Instant> = None;
    while !handles.iter().all(|h| h.is_finished()) {
        if cancel.is_cancelled() {
            let t = *cancelled_at.get_or_insert_with(Instant::now);
            if t.elapsed() >= CANCEL_GRACE {
                return;
            }
        }
        std::thread::sleep(POLL);
    }
    for h in handles {
        let _ = h.join();
    }
}

/// Resolves each host once per client.
///
/// ureq resolves the host name before every request, even when it then reuses a
/// pooled connection. That added ~0.5-1 ms of DNS time to every ping sample
/// (Go's transport reuses idle connections without resolving).
#[derive(Debug, Default)]
struct CachingResolver {
    inner: DefaultResolver,
    cache: Mutex<HashMap<String, ResolvedSocketAddrs>>,
}

impl Resolver for CachingResolver {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let key = format!(
            "{}://{}",
            uri.scheme_str().unwrap_or(""),
            uri.authority().map_or("", |a| a.as_str())
        );
        if let Some(addrs) = self.cache.lock().unwrap().get(&key) {
            return Ok(addrs.clone());
        }
        let resolved = self.inner.resolve(uri, config, timeout)?;
        // Put the address family that actually connects first, so a host with
        // a dead IPv6 route does not stall every new connection.
        let ordered = super::dial::order_addrs(&resolved);
        let mut addrs = resolved.clone();
        for (slot, a) in addrs.iter_mut().zip(ordered) {
            *slot = a;
        }
        self.cache.lock().unwrap().insert(key, addrs.clone());
        Ok(addrs)
    }
}

/// Reads and discards `body` until EOF or until `stop()` returns true.
/// Returns the number of bytes read.
pub(crate) fn drain(body: &mut ureq::Body, stop: impl Fn() -> bool) -> std::io::Result<u64> {
    let mut reader = body.as_reader();
    let mut buf = vec![0u8; READ_BUF];
    let mut total = 0u64;
    loop {
        if stop() {
            return Ok(total);
        }
        match reader.read(&mut buf) {
            Ok(0) => return Ok(total),
            Ok(n) => total += n as u64,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => {
                return Err(PartialRead {
                    bytes: total,
                    err: e,
                }
                .into());
            }
        }
    }
}

/// An I/O error that occurred after some bytes were already read.
#[derive(Debug)]
pub(crate) struct PartialRead {
    pub bytes: u64,
    pub err: std::io::Error,
}

impl std::fmt::Display for PartialRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.err)
    }
}

impl std::error::Error for PartialRead {}

impl From<PartialRead> for std::io::Error {
    fn from(p: PartialRead) -> Self {
        std::io::Error::new(p.err.kind(), p)
    }
}

/// Bytes read before the error, if `e` came from [`drain`].
pub(crate) fn partial_bytes(e: &std::io::Error) -> u64 {
    e.get_ref()
        .and_then(|i| i.downcast_ref::<PartialRead>())
        .map_or(0, |p| p.bytes)
}

/// `"404 Not Found"`, like Go's `resp.Status`.
pub(crate) fn status_text(s: ureq::http::StatusCode) -> String {
    match s.canonical_reason() {
        Some(r) => format!("{} {}", s.as_u16(), r),
        None => s.as_u16().to_string(),
    }
}

pub(crate) fn cache_bust(url: &str, n: u64) -> String {
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}r={n}")
}

fn nanos_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
}

/// Time left until `t`, or zero.
pub(crate) fn until(t: Instant) -> Duration {
    t.saturating_duration_since(Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ost::parse_server_url;
    use crate::ost::testserver::TestServer;

    fn client(srv: &TestServer) -> Client {
        Client::new(
            parse_server_url(&srv.url()).unwrap(),
            &ClientConfig::default(),
        )
    }

    #[test]
    fn cache_bust_separator() {
        assert_eq!(cache_bust("http://h/a", 7), "http://h/a?r=7");
        assert_eq!(cache_bust("http://h/a?x=1", 7), "http://h/a?x=1&r=7");
    }

    #[test]
    fn ping_download_upload() {
        let srv = TestServer::start();
        let c = client(&srv);
        let cancel = Cancel::new();

        c.check(&cancel).unwrap();

        let ping = c.ping(&cancel, 3).unwrap();
        assert_eq!(ping.samples, 3);

        let dl = c.download(&cancel, 2, Duration::from_millis(200)).unwrap();
        assert!(dl.bytes > 0 && dl.bandwidth_bps > 0.0, "{dl:?}");

        let ul = c.upload(&cancel, 2, Duration::from_millis(200)).unwrap();
        assert!(ul.bytes > 0 && ul.bandwidth_bps > 0.0, "{ul:?}");
        assert_eq!(ul.bytes % (1 << 20), 0);
    }

    #[test]
    fn run_all_phases() {
        let srv = TestServer::start();
        let c = client(&srv);
        let opt = Options {
            connections: 2,
            duration: Duration::from_millis(150),
            ping_samples: 2,
            ..Default::default()
        };
        let (res, err) = c.run(&Cancel::new(), &opt);
        assert!(err.is_none(), "{err:?}");
        assert!(res.download.is_some() && res.upload.is_some(), "{res:?}");
        assert_eq!(res.ping.samples, 2);
    }

    #[test]
    fn run_skips_phases() {
        let srv = TestServer::start();
        let c = client(&srv);
        let opt = Options {
            ping_samples: 1,
            skip_download: true,
            skip_upload: true,
            ..Default::default()
        };
        let (res, err) = c.run(&Cancel::new(), &opt);
        assert!(err.is_none());
        assert!(res.download.is_none() && res.upload.is_none());
    }

    #[test]
    fn check_and_ping_fetch_one_byte() {
        let srv = TestServer::start();
        let c = client(&srv);
        let cancel = Cancel::new();
        c.check(&cancel).unwrap();
        assert_eq!(c.ping(&cancel, 10).unwrap().samples, 10);
        assert_eq!(srv.payload_bytes_served(), 11);
    }

    #[test]
    fn ping_works_when_server_ignores_range() {
        let srv = TestServer::start_ignoring_range();
        let c = client(&srv);
        let cancel = Cancel::new();
        c.check(&cancel).unwrap();
        assert_eq!(c.ping(&cancel, 3).unwrap().samples, 3);
        assert_eq!(srv.payload_bytes_served(), 4 * 64 * 1024);
    }

    #[test]
    fn download_fetches_full_payload() {
        let srv = TestServer::start();
        let dl = client(&srv)
            .download(&Cancel::new(), 1, Duration::from_millis(100))
            .unwrap();
        assert!(dl.bytes >= 64 * 1024, "{dl:?}");
    }

    fn cancel_after(cancel: &Cancel, ms: u64) {
        let c = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(ms));
            c.cancel();
        });
    }

    #[test]
    fn cancel_unblocks_check_on_stalled_server() {
        let srv = crate::ost::testserver::StallServer::start();
        let c = Client::new(
            parse_server_url(&srv.url()).unwrap(),
            &ClientConfig::default(),
        );
        let cancel = Cancel::new();
        cancel_after(&cancel, 100);
        let t = Instant::now();
        let (_, err) = c.run(&cancel, &Options::default());
        assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
        assert_eq!(
            err.unwrap().to_string(),
            "connectivity check failed: interrupted"
        );
    }

    #[test]
    fn cancel_unblocks_download_on_stalled_server() {
        let srv = crate::ost::testserver::StallServer::start();
        let c = Client::new(
            parse_server_url(&srv.url()).unwrap(),
            &ClientConfig::default(),
        );
        let cancel = Cancel::new();
        cancel_after(&cancel, 100);
        let t = Instant::now();
        let err = c.download(&cancel, 3, Duration::from_secs(30)).unwrap_err();
        assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
        assert!(matches!(err, Error::Cancelled), "{err:?}");
    }

    #[test]
    fn probe_times_out_on_stalled_server() {
        let srv = crate::ost::testserver::StallServer::start();
        let c = Client::new(
            parse_server_url(&srv.url()).unwrap(),
            &ClientConfig::default(),
        );
        let t = Instant::now();
        let err = c.check(&Cancel::new()).unwrap_err();
        let took = t.elapsed();
        assert!(
            took >= PROBE_TIMEOUT && took < PROBE_TIMEOUT + Duration::from_secs(2),
            "{took:?}"
        );
        assert!(
            err.to_string().starts_with("connectivity check failed: "),
            "{err}"
        );
    }

    #[test]
    fn interrupted_run_is_an_error_even_with_results() {
        let srv = TestServer::start();
        let opt = Options {
            connections: 2,
            duration: Duration::from_secs(30),
            ping_samples: 1,
            skip_upload: true,
            ..Default::default()
        };
        let cancel = Cancel::new();
        cancel_after(&cancel, 300);
        let (res, err) = client(&srv).run(&cancel, &opt);
        assert!(res.download.is_some(), "{res:?}");
        assert!(matches!(err, Some(Error::Cancelled)), "{err:?}");
    }

    #[test]
    fn check_bad_status() {
        let srv = TestServer::start_with_status(404);
        let err = client(&srv).check(&Cancel::new()).unwrap_err();
        assert_eq!(
            err.to_string(),
            "connectivity check: unexpected status 404 Not Found"
        );
    }

    #[test]
    fn upload_bad_status_is_error() {
        let srv = TestServer::start_with_upload_status(500);
        let c = client(&srv);
        let err = c
            .upload(&Cancel::new(), 1, Duration::from_millis(100))
            .unwrap_err();
        assert_eq!(err.to_string(), "upload status 500 Internal Server Error");
    }

    #[test]
    fn partial_failure_keeps_download() {
        let srv = TestServer::start_with_upload_status(500);
        let opt = Options {
            connections: 1,
            duration: Duration::from_millis(100),
            ping_samples: 1,
            ..Default::default()
        };
        let (res, err) = client(&srv).run(&Cancel::new(), &opt);
        assert!(res.download.is_some());
        assert!(res.upload.is_none());
        assert_eq!(
            err.unwrap().to_string(),
            "upload: upload status 500 Internal Server Error"
        );
    }

    #[test]
    fn connection_refused() {
        // Bind then drop to get a port nothing listens on.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let c = Client::new(
            parse_server_url(&format!("http://127.0.0.1:{port}")).unwrap(),
            &ClientConfig::default(),
        );
        let (res, err) = c.run(&Cancel::new(), &Options::default());
        let err = err.unwrap();
        assert!(
            err.to_string().starts_with("connectivity check failed: "),
            "{err}"
        );
        assert!(!err.is_cert_error());
        assert_eq!(res.ping.samples, 0);
    }

    #[test]
    fn cancelled_before_start() {
        let srv = TestServer::start();
        let cancel = Cancel::new();
        cancel.cancel();
        let (_, err) = client(&srv).run(&cancel, &Options::default());
        assert_eq!(
            err.unwrap().to_string(),
            "connectivity check failed: interrupted"
        );
    }

    #[test]
    fn cancel_mid_download_reports_partial_result() {
        let srv = TestServer::start();
        let c = client(&srv);
        let cancel = Cancel::new();
        let started = Instant::now();
        let dl = std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(150));
                cancel.cancel();
            });
            c.download(&cancel, 2, Duration::from_secs(30))
        })
        .unwrap();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(dl.bytes > 0);
    }

    #[test]
    fn https_self_signed_verified_fails_with_cert_error() {
        let srv = crate::ost::testserver::TlsTestServer::start();
        let c = Client::new(
            parse_server_url(&srv.url()).unwrap(),
            &ClientConfig::default(),
        );
        let err = c.check(&Cancel::new()).unwrap_err();
        assert!(err.is_cert_error(), "{err} / {err:?}");
    }

    #[test]
    fn https_self_signed_insecure_runs() {
        let srv = crate::ost::testserver::TlsTestServer::start();
        let cfg = ClientConfig {
            insecure: true,
            ..Default::default()
        };
        let c = Client::new(parse_server_url(&srv.url()).unwrap(), &cfg);
        let opt = Options {
            connections: 2,
            duration: Duration::from_millis(150),
            ping_samples: 2,
            ..Default::default()
        };
        let (res, err) = c.run(&Cancel::new(), &opt);
        assert!(err.is_none(), "{err:?}");
        assert!(res.download.is_some() && res.upload.is_some());
        assert_eq!(res.scheme, "https");
    }
}
