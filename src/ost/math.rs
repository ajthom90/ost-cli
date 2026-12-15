use std::time::Duration;

/// Bits per second for `bytes` transferred over `elapsed`.
pub fn bandwidth_bps(bytes: u64, elapsed: Duration) -> f64 {
    if bytes == 0 || elapsed.is_zero() {
        return 0.0;
    }
    bytes as f64 * 8.0 / elapsed.as_secs_f64()
}

/// Converts bits per second to (decimal) megabits per second.
pub fn mbps(bps: f64) -> f64 {
    bps / 1_000_000.0
}

/// Formats a byte count for human output (decimal units).
pub fn format_data_used(bytes: u64) -> String {
    const KB: u64 = 1000;
    const MB: u64 = 1000 * KB;
    const GB: u64 = 1000 * MB;
    match bytes {
        b if b >= GB => format!("{:.2} GB", b as f64 / GB as f64),
        b if b >= MB => format!("{:.2} MB", b as f64 / MB as f64),
        b if b >= KB => format!("{:.2} KB", b as f64 / KB as f64),
        b => format!("{b} B"),
    }
}

/// Mean of `samples` in milliseconds.
pub fn mean_latency_ms(samples: &[Duration]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: Duration = samples.iter().sum();
    sum.as_secs_f64() * 1000.0 / samples.len() as f64
}

/// Mean absolute successive difference of `samples`, in milliseconds.
pub fn jitter_ms(samples: &[Duration]) -> f64 {
    if samples.len() < 2 {
        return 0.0;
    }
    let sum: f64 = samples
        .windows(2)
        .map(|w| w[1].abs_diff(w[0]).as_secs_f64() * 1000.0)
        .sum();
    sum / (samples.len() - 1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn bandwidth() {
        // 125_000_000 bytes in 1s => 1e9 bps => 1000 Mbps
        let m = mbps(bandwidth_bps(125_000_000, Duration::from_secs(1)));
        assert!((999.9..=1000.1).contains(&m), "Mbps={m}");
    }

    #[test]
    fn bandwidth_zero() {
        assert_eq!(bandwidth_bps(0, Duration::from_secs(1)), 0.0);
        assert_eq!(bandwidth_bps(100, Duration::ZERO), 0.0);
    }

    #[test]
    fn jitter() {
        // 10ms, 20ms, 10ms -> diffs 10, 10 -> mean 10
        let j = jitter_ms(&[MS * 10, MS * 20, MS * 10]);
        assert!((9.9..=10.1).contains(&j), "jitter={j}");
        assert_eq!(jitter_ms(&[MS]), 0.0);
    }

    #[test]
    fn mean_latency() {
        let m = mean_latency_ms(&[MS * 10, MS * 20]);
        assert!((14.9..=15.1).contains(&m), "mean={m}");
        assert_eq!(mean_latency_ms(&[]), 0.0);
    }

    #[test]
    fn data_used() {
        assert_eq!(format_data_used(999), "999 B");
        assert_eq!(format_data_used(1500), "1.50 KB");
        assert_eq!(format_data_used(2_500_000), "2.50 MB");
        assert_eq!(format_data_used(3_000_000_000), "3.00 GB");
    }
}
