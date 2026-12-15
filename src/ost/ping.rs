use std::time::{Duration, Instant};

use super::client::{Cancel, Client, drain, interruptible, status_text};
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
            let (client, url, stop) = (
                self.clone(),
                self.url("/downloading", i as u64),
                cancel.clone(),
            );
            // Timed on the helper thread so the hand-off is not measured.
            let sample = interruptible(cancel, move || -> Result<_, Error> {
                let start = Instant::now();
                let mut resp = client.get_probe(&url)?;
                let elapsed = start.elapsed();
                // Drain so the connection is reused for the next sample.
                drain(resp.body_mut(), || stop.is_cancelled())?;
                Ok((elapsed, resp.status()))
            });
            match sample {
                Err(e) => {
                    // Cancelled while waiting.
                    last_err = Some(e);
                    break;
                }
                Ok(Err(e)) => last_err = Some(e),
                Ok(Ok((_, status))) if !status.is_success() => {
                    last_err = Some(Error::msg(format!(
                        "unexpected status {}",
                        status_text(status)
                    )));
                }
                Ok(Ok((elapsed, _))) => durations.push(elapsed),
            }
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
