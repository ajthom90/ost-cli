use std::sync::Arc;
use std::time::Duration;

use super::client::{Cancel, Client, drain, status_text, until};
use super::error::Error;
use super::phase::run_phase;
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
        let client = self.clone();
        let chunk: Arc<[u8]> = vec![0u8; UPLOAD_CHUNK].into();
        run_phase(
            cancel,
            connections,
            duration,
            "upload transferred 0 bytes",
            move |phase, worker| {
                while !phase.stop() {
                    let url = client.url("/upload", worker as u64);
                    let sent = client
                        .agent
                        .post(&url)
                        .header("Cache-Control", "no-cache")
                        .header("Pragma", "no-cache")
                        .header("Content-Type", "application/octet-stream")
                        .config()
                        .timeout_global(Some(until(phase.hard_deadline)))
                        .build()
                        .send(&chunk[..]);
                    let mut resp = match sent {
                        Ok(r) => r,
                        Err(e) => {
                            if !phase.stop() {
                                phase.record(e.into());
                            }
                            return;
                        }
                    };
                    let status = resp.status();
                    let _ = drain(resp.body_mut(), || phase.cancelled());
                    if !status.is_success() {
                        phase.record(Error::msg(format!("upload status {}", status_text(status))));
                        return;
                    }
                    phase.add(chunk.len() as u64);
                }
            },
        )
    }
}
