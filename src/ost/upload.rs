use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::client::{Cancel, Client, drain, status_text, until};
use super::download::PHASE_GRACE;
use super::error::Error;
use super::math::bandwidth_bps;
use super::types::PhaseResult;

/// Size of each POST body.
pub(crate) const UPLOAD_CHUNK: usize = 1 << 20; // 1 MiB

impl Client {
    /// Multi-stream upload test lasting about `duration`.
    pub fn upload(
        &self,
        cancel: &Cancel,
        connections: usize,
        duration: Duration,
    ) -> Result<PhaseResult, Error> {
        let connections = connections.max(1);
        let chunk = vec![0u8; UPLOAD_CHUNK];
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
                let (total, stop, record, chunk) = (&total, &stop, &record, &chunk);
                s.spawn(move || {
                    while !stop() {
                        let url = self.url("/upload", worker as u64);
                        let sent = self
                            .agent
                            .post(&url)
                            .header("Cache-Control", "no-cache")
                            .header("Pragma", "no-cache")
                            .header("Content-Type", "application/octet-stream")
                            .config()
                            .timeout_global(Some(until(hard_deadline)))
                            .build()
                            .send(&chunk[..]);
                        let mut resp = match sent {
                            Ok(r) => r,
                            Err(e) => {
                                if !stop() {
                                    record(e.into());
                                }
                                return;
                            }
                        };
                        let status = resp.status();
                        let _ = drain(resp.body_mut(), || cancel.is_cancelled());
                        if !status.is_success() {
                            record(Error::msg(format!("upload status {}", status_text(status))));
                            return;
                        }
                        total.fetch_add(chunk.len() as u64, Ordering::Relaxed);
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
                    Error::msg("upload transferred 0 bytes")
                }
            }));
        }
        Ok(PhaseResult {
            bytes,
            elapsed,
            bandwidth_bps: bandwidth_bps(bytes, elapsed),
        })
    }
}
