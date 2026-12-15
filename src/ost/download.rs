use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::client::{Cancel, Client, drain, partial_bytes, status_text, until};
use super::error::Error;
use super::math::bandwidth_bps;
use super::types::PhaseResult;

/// Grace period after the phase deadline before in-flight requests are abandoned.
pub(crate) const PHASE_GRACE: Duration = Duration::from_secs(5);

impl Client {
    /// Multi-stream download test lasting about `duration`.
    ///
    /// Bytes are counted as they arrive and reading stops at the deadline, so a
    /// large payload in flight does not stretch the phase.
    pub fn download(
        &self,
        cancel: &Cancel,
        connections: usize,
        duration: Duration,
    ) -> Result<PhaseResult, Error> {
        let connections = connections.max(1);
        let start = Instant::now();
        let deadline = start + duration;
        let hard_deadline = deadline + PHASE_GRACE;
        let total = AtomicU64::new(0);
        let first_err: Mutex<Option<Error>> = Mutex::new(None);
        let stop = || cancel.is_cancelled() || Instant::now() >= deadline;
        let record = |e: Error| {
            first_err.lock().unwrap().get_or_insert(e);
        };

        std::thread::scope(|s| {
            for worker in 0..connections {
                let (total, stop, record) = (&total, &stop, &record);
                s.spawn(move || {
                    while !stop() {
                        let url = self.url("/downloading", worker as u64);
                        let mut resp = match self.get(&url, Some(until(hard_deadline))) {
                            Ok(r) => r,
                            Err(e) => {
                                if !stop() {
                                    record(e.into());
                                }
                                return;
                            }
                        };
                        let status = resp.status();
                        if !status.is_success() {
                            record(Error::msg(format!(
                                "download status {}",
                                status_text(status)
                            )));
                            return;
                        }
                        match drain(resp.body_mut(), stop) {
                            Ok(n) => {
                                total.fetch_add(n, Ordering::Relaxed);
                            }
                            Err(e) => {
                                total.fetch_add(partial_bytes(&e), Ordering::Relaxed);
                                if !stop() {
                                    record(e.into());
                                }
                                return;
                            }
                        }
                    }
                });
            }
        });

        let elapsed = start.elapsed();
        let bytes = total.load(Ordering::Relaxed);
        if bytes == 0 {
            let err = first_err.into_inner().unwrap();
            return Err(err.unwrap_or_else(|| {
                if cancel.is_cancelled() {
                    Error::Cancelled
                } else {
                    Error::msg("download transferred 0 bytes")
                }
            }));
        }
        // Partial success: a worker may have failed, but report measured throughput.
        Ok(PhaseResult {
            bytes,
            elapsed,
            bandwidth_bps: bandwidth_bps(bytes, elapsed),
        })
    }
}
