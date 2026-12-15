//! OpenSpeedTest protocol: URL handling, ping, download, upload, and Run orchestration.

mod client;
mod dial;
mod download;
mod error;
mod math;
mod phase;
mod ping;
mod types;
mod upload;
mod url;

#[cfg(test)]
pub(crate) mod testserver;

pub use client::{Cancel, Client, ClientConfig, Options, ProgressFn};
pub(crate) use dial::order_addrs;
pub use error::Error;
pub(crate) use error::is_rustls_cert_error;
pub use math::{bandwidth_bps, format_data_used, jitter_ms, mbps, mean_latency_ms};
pub use types::{PhaseResult, PingResult, TestResult};
pub use url::{BaseUrl, parse_server_url};
