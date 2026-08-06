package ost

import "time"

// PhaseResult holds throughput for download or upload.
type PhaseResult struct {
	Bytes        int64
	Elapsed      time.Duration
	BandwidthBps float64
}

// PingResult holds latency statistics.
type PingResult struct {
	LatencyMs float64
	JitterMs  float64
	Samples   int
}

// Result is a full speed test outcome.
type Result struct {
	Server    string
	Scheme    string
	Ping      PingResult
	Download  *PhaseResult
	Upload    *PhaseResult
	StartedAt time.Time
}
