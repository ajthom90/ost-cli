use std::time::Duration;

use super::client::{Cancel, Client, drain, partial_bytes, status_text, until};
use super::error::Error;
use super::phase::run_phase;
use super::types::PhaseResult;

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
        let client = self.clone();
        run_phase(
            cancel,
            connections,
            duration,
            "download transferred 0 bytes",
            move |phase, worker| {
                while !phase.stop() {
                    let url = client.url("/downloading", worker as u64);
                    let mut resp = match client.get(&url, Some(until(phase.hard_deadline))) {
                        Ok(r) => r,
                        Err(e) => {
                            if !phase.stop() {
                                phase.record(e.into());
                            }
                            return;
                        }
                    };
                    let status = resp.status();
                    if !status.is_success() {
                        phase.record(Error::msg(format!(
                            "download status {}",
                            status_text(status)
                        )));
                        return;
                    }
                    match drain(resp.body_mut(), || phase.stop()) {
                        Ok(n) => phase.add(n),
                        Err(e) => {
                            phase.add(partial_bytes(&e));
                            if !phase.stop() {
                                phase.record(e.into());
                            }
                            return;
                        }
                    }
                }
            },
        )
    }
}
