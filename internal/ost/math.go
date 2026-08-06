package ost

import (
	"fmt"
	"time"
)

// BandwidthBps returns bits per second for the transferred bytes over elapsed.
func BandwidthBps(bytes int64, elapsed time.Duration) float64 {
	if elapsed <= 0 || bytes <= 0 {
		return 0
	}
	return float64(bytes) * 8 / elapsed.Seconds()
}

// Mbps converts bits-per-second to megabits-per-second (decimal).
func Mbps(bps float64) float64 {
	return bps / 1_000_000
}

// FormatDataUsed formats a byte count for human output.
func FormatDataUsed(bytes int64) string {
	const (
		kb = 1000
		mb = 1000 * kb
		gb = 1000 * mb
	)
	switch {
	case bytes >= gb:
		return fmt.Sprintf("%.2f GB", float64(bytes)/float64(gb))
	case bytes >= mb:
		return fmt.Sprintf("%.2f MB", float64(bytes)/float64(mb))
	case bytes >= kb:
		return fmt.Sprintf("%.2f KB", float64(bytes)/float64(kb))
	default:
		return fmt.Sprintf("%d B", bytes)
	}
}

// MeanLatencyMs returns the mean of samples in milliseconds.
func MeanLatencyMs(samples []time.Duration) float64 {
	if len(samples) == 0 {
		return 0
	}
	var sum time.Duration
	for _, s := range samples {
		sum += s
	}
	return float64(sum) / float64(len(samples)) / float64(time.Millisecond)
}

// JitterMs is the mean absolute successive difference of samples in ms.
func JitterMs(samples []time.Duration) float64 {
	if len(samples) < 2 {
		return 0
	}
	var sum float64
	for i := 1; i < len(samples); i++ {
		d := samples[i] - samples[i-1]
		if d < 0 {
			d = -d
		}
		sum += float64(d) / float64(time.Millisecond)
	}
	return sum / float64(len(samples)-1)
}
