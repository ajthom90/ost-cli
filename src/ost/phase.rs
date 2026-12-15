//! Shared machinery for the multi-stream download and upload phases.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::client::{Cancel, join_workers};
use super::error::Error;
use super::math::bandwidth_bps;
use super::types::PhaseResult;

/// Grace period after the phase deadline before in-flight requests time out.
pub(crate) const PHASE_GRACE: Duration = Duration::from_secs(5);

/// State shared by the workers of one phase.
pub(crate) struct Phase {
    cancel: Cancel,
    /// Workers stop starting or reading at this point.
    pub deadline: Instant,
    /// In-flight requests are bounded by this point.
    pub hard_deadline: Instant,
    total: AtomicU64,
    first_err: Mutex<Option<Error>>,
}

impl Phase {
    /// True once the phase is over (deadline reached or run cancelled).
    pub fn stop(&self) -> bool {
        self.cancel.is_cancelled() || Instant::now() >= self.deadline
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    pub fn add(&self, bytes: u64) {
        self.total.fetch_add(bytes, Ordering::Relaxed);
    }

    /// Keeps the first error any worker hit.
    pub fn record(&self, e: Error) {
        self.first_err.lock().unwrap().get_or_insert(e);
    }
}

/// Runs `worker(phase, index)` on `connections` threads for about `duration`.
///
/// Workers are plain threads, not scoped ones, so a worker stuck in a blocking
/// call on a stalled server can be abandoned when the run is cancelled.
pub(crate) fn run_phase(
    cancel: &Cancel,
    connections: usize,
    duration: Duration,
    zero_bytes_msg: &'static str,
    worker: impl Fn(&Phase, usize) + Send + Sync + 'static,
) -> Result<PhaseResult, Error> {
    let start = Instant::now();
    let phase = Arc::new(Phase {
        cancel: cancel.clone(),
        deadline: start + duration,
        hard_deadline: start + duration + PHASE_GRACE,
        total: AtomicU64::new(0),
        first_err: Mutex::new(None),
    });
    let worker = Arc::new(worker);
    let handles = (0..connections.max(1))
        .map(|i| {
            let (phase, worker) = (phase.clone(), worker.clone());
            std::thread::spawn(move || worker(&phase, i))
        })
        .collect();
    join_workers(handles, cancel);

    let elapsed = start.elapsed();
    let bytes = phase.total.load(Ordering::Relaxed);
    if bytes == 0 {
        let err = phase.first_err.lock().unwrap().take();
        return Err(err.unwrap_or_else(|| {
            if cancel.is_cancelled() {
                Error::Cancelled
            } else {
                Error::msg(zero_bytes_msg)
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
