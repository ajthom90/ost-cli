use std::time::{Duration, SystemTime};

/// Throughput for a download or upload phase.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhaseResult {
    pub bytes: u64,
    pub elapsed: Duration,
    pub bandwidth_bps: f64,
}

/// Latency statistics.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PingResult {
    pub latency_ms: f64,
    pub jitter_ms: f64,
    pub samples: usize,
}

/// A full speed test outcome. Phases that were skipped or failed are `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct TestResult {
    pub server: String,
    pub scheme: String,
    pub ping: PingResult,
    pub download: Option<PhaseResult>,
    pub upload: Option<PhaseResult>,
    pub started_at: SystemTime,
}
