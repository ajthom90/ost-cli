//! Human and JSON result formatters.

use std::io::{self, Write};
use std::time::SystemTime;

use serde::Serialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::ost::{PhaseResult, TestResult, format_data_used, mbps};

/// Writes a speedtest-cli-like report.
pub fn human(w: &mut impl Write, res: &TestResult) -> io::Result<()> {
    writeln!(w, "OpenSpeedTest CLI by ost-cli")?;
    writeln!(w, "Server: {}", res.server)?;
    writeln!(
        w,
        "     Latency:  {:7.2} ms   ({:.2} ms jitter)",
        res.ping.latency_ms, res.ping.jitter_ms
    )?;
    writeln!(w)?;
    if let Some(d) = &res.download {
        writeln!(
            w,
            "  Download:  {:8.2} Mbps (data used: {})",
            mbps(d.bandwidth_bps),
            format_data_used(d.bytes)
        )?;
    }
    if let Some(u) = &res.upload {
        writeln!(
            w,
            "    Upload:  {:8.2} Mbps (data used: {})",
            mbps(u.bandwidth_bps),
            format_data_used(u.bytes)
        )?;
    }
    Ok(())
}

#[derive(Serialize)]
struct JsonResult<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    timestamp: String,
    server: JsonServer<'a>,
    ping: JsonPing,
    #[serde(skip_serializing_if = "Option::is_none")]
    download: Option<JsonPhase>,
    #[serde(skip_serializing_if = "Option::is_none")]
    upload: Option<JsonPhase>,
    client: JsonClient<'a>,
}

#[derive(Serialize)]
struct JsonServer<'a> {
    url: &'a str,
    scheme: &'a str,
}

#[derive(Serialize)]
struct JsonPing {
    latency_ms: f64,
    jitter_ms: f64,
    samples: usize,
}

#[derive(Serialize)]
struct JsonPhase {
    bandwidth_bps: f64,
    bytes: u64,
    elapsed_ms: u64,
}

#[derive(Serialize)]
struct JsonClient<'a> {
    version: &'a str,
    os: &'static str,
    arch: &'static str,
}

impl From<&PhaseResult> for JsonPhase {
    fn from(p: &PhaseResult) -> Self {
        JsonPhase {
            bandwidth_bps: p.bandwidth_bps,
            bytes: p.bytes,
            elapsed_ms: p.elapsed.as_millis() as u64,
        }
    }
}

/// RFC 3339 UTC timestamp with whole seconds, e.g. `2026-08-06T12:00:00Z`.
pub fn rfc3339(t: SystemTime) -> String {
    let dt = OffsetDateTime::from(t);
    dt.replace_nanosecond(0)
        .unwrap_or(dt)
        .format(&Rfc3339)
        .unwrap_or_default()
}

/// OS name in the Go `GOOS` vocabulary, kept for JSON compatibility.
pub fn client_os() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    }
}

/// CPU architecture in the Go `GOARCH` vocabulary, kept for JSON compatibility.
pub fn client_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "386",
        other => other,
    }
}

/// Writes a machine-readable result object (pretty-printed, trailing newline).
pub fn json(w: &mut impl Write, res: &TestResult, version: &str) -> io::Result<()> {
    let out = JsonResult {
        kind: "result",
        timestamp: rfc3339(res.started_at),
        server: JsonServer {
            url: &res.server,
            scheme: &res.scheme,
        },
        ping: JsonPing {
            latency_ms: res.ping.latency_ms,
            jitter_ms: res.ping.jitter_ms,
            samples: res.ping.samples,
        },
        download: res.download.as_ref().map(Into::into),
        upload: res.upload.as_ref().map(Into::into),
        client: JsonClient {
            version,
            os: client_os(),
            arch: client_arch(),
        },
    };
    serde_json::to_writer_pretty(&mut *w, &out)?;
    writeln!(w)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ost::{PingResult, bandwidth_bps};
    use std::time::{Duration, UNIX_EPOCH};

    fn sample() -> TestResult {
        let sec = Duration::from_secs(1);
        TestResult {
            server: "http://192.168.0.103:3000".into(),
            scheme: "http".into(),
            // 2026-08-06T12:00:00Z
            started_at: UNIX_EPOCH + Duration::from_secs(1_786_017_600),
            ping: PingResult {
                latency_ms: 2.41,
                jitter_ms: 0.18,
                samples: 10,
            },
            download: Some(PhaseResult {
                bytes: 100_000_000,
                elapsed: sec,
                bandwidth_bps: bandwidth_bps(100_000_000, sec),
            }),
            upload: Some(PhaseResult {
                bytes: 50_000_000,
                elapsed: sec,
                bandwidth_bps: bandwidth_bps(50_000_000, sec),
            }),
        }
    }

    #[test]
    fn human_report() {
        let mut buf = Vec::new();
        human(&mut buf, &sample()).unwrap();
        let s = String::from_utf8(buf).unwrap();
        assert_eq!(
            s,
            "OpenSpeedTest CLI by ost-cli\n\
             Server: http://192.168.0.103:3000\n     \
             Latency:     2.41 ms   (0.18 ms jitter)\n\
             \n  \
             Download:    800.00 Mbps (data used: 100.00 MB)\n    \
             Upload:    400.00 Mbps (data used: 50.00 MB)\n"
        );
    }

    #[test]
    fn human_omits_skipped_phases() {
        let mut r = sample();
        r.download = None;
        r.upload = None;
        let mut buf = Vec::new();
        human(&mut buf, &r).unwrap();
        let s = String::from_utf8(buf).unwrap();
        assert!(!s.contains("Download") && !s.contains("Upload"));
    }

    #[test]
    fn json_shape() {
        let mut buf = Vec::new();
        json(&mut buf, &sample(), "0.1.0").unwrap();
        assert!(buf.ends_with(b"}\n"));
        let v: serde_json::Value = serde_json::from_slice(&buf).unwrap();
        assert_eq!(v["type"], "result");
        assert_eq!(v["timestamp"], "2026-08-06T12:00:00Z");
        assert_eq!(v["server"]["url"], "http://192.168.0.103:3000");
        assert_eq!(v["ping"]["samples"], 10);
        assert_eq!(v["download"]["bytes"], 100_000_000);
        assert_eq!(v["download"]["elapsed_ms"], 1000);
        assert_eq!(v["upload"]["bandwidth_bps"], 400_000_000.0);
        assert_eq!(v["client"]["version"], "0.1.0");
        assert!(["darwin", "linux", "windows"].contains(&v["client"]["os"].as_str().unwrap()));
    }

    #[test]
    fn json_omits_skipped_phases() {
        let mut r = sample();
        r.upload = None;
        let mut buf = Vec::new();
        json(&mut buf, &r, "dev").unwrap();
        let v: serde_json::Value = serde_json::from_slice(&buf).unwrap();
        assert!(v.get("upload").is_none());
        assert!(v.get("download").is_some());
    }
}
