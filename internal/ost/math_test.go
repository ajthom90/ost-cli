package ost

import (
	"testing"
	"time"
)

func TestBandwidthBps(t *testing.T) {
	// 125000000 bytes in 1s => 1e9 bps => 1000 Mbps
	bps := BandwidthBps(125_000_000, time.Second)
	if Mbps(bps) < 999.9 || Mbps(bps) > 1000.1 {
		t.Fatalf("Mbps=%v", Mbps(bps))
	}
}

func TestBandwidthBps_Zero(t *testing.T) {
	if BandwidthBps(0, time.Second) != 0 {
		t.Fatal("expected 0")
	}
	if BandwidthBps(100, 0) != 0 {
		t.Fatal("expected 0")
	}
}

func TestJitterMs(t *testing.T) {
	// 10ms, 20ms, 10ms -> successive diffs 10, 10 -> mean 10
	s := []time.Duration{10 * time.Millisecond, 20 * time.Millisecond, 10 * time.Millisecond}
	if j := JitterMs(s); j < 9.9 || j > 10.1 {
		t.Fatalf("jitter=%v", j)
	}
}

func TestMeanLatencyMs(t *testing.T) {
	s := []time.Duration{10 * time.Millisecond, 20 * time.Millisecond}
	if m := MeanLatencyMs(s); m < 14.9 || m > 15.1 {
		t.Fatalf("mean=%v", m)
	}
}

func TestFormatDataUsed(t *testing.T) {
	if got := FormatDataUsed(1500); got != "1.50 KB" {
		t.Fatalf("got %q", got)
	}
	if got := FormatDataUsed(2_500_000); got != "2.50 MB" {
		t.Fatalf("got %q", got)
	}
}
