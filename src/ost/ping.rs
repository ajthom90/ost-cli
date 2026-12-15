use std::time::{Duration, Instant};

use super::client::{Cancel, Client, drain, status_text};
use super::error::Error;
use super::math::{jitter_ms, mean_latency_ms};
use super::types::PingResult;

impl Client {
    /// Measures request round-trip time (time to response headers) over `samples` GETs.
    pub fn ping(&self, cancel: &Cancel, samples: usize) -> Result<PingResult, Error> {
        let samples = samples.max(1);
        let mut durations: Vec<Duration> = Vec::with_capacity(samples);
        let mut last_err: Option<Error> = None;

        for i in 0..samples {
            if cancel.is_cancelled() {
                last_err = Some(Error::Cancelled);
                break;
            }
            let url = self.url("/downloading", i as u64);
            let start = Instant::now();
            let mut resp = match self.get_probe(&url) {
                Ok(r) => r,
                Err(e) => {
                    last_err = Some(e.into());
                    continue;
                }
            };
            let elapsed = start.elapsed();
            let status = resp.status();
            // Drain so the connection is reused for the next sample.
            if let Err(e) = drain(resp.body_mut(), || cancel.is_cancelled()) {
                last_err = Some(e.into());
                continue;
            }
            if !status.is_success() {
                last_err = Some(Error::msg(format!(
                    "unexpected status {}",
                    status_text(status)
                )));
                continue;
            }
            durations.push(elapsed);
        }

        if durations.is_empty() {
            return Err(last_err.unwrap_or_else(|| Error::msg("no successful ping samples")));
        }
        Ok(PingResult {
            latency_ms: mean_latency_ms(&durations),
            jitter_ms: jitter_ms(&durations),
            samples: durations.len(),
        })
    }
}
