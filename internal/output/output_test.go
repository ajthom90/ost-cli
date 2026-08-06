package output

import (
	"bytes"
	"encoding/json"
	"strings"
	"testing"
	"time"

	"github.com/ajthom90/ost-cli/internal/ost"
)

func sampleResult() *ost.Result {
	return &ost.Result{
		Server:    "http://192.168.0.103:3000",
		Scheme:    "http",
		StartedAt: time.Date(2026, 8, 6, 12, 0, 0, 0, time.UTC),
		Ping: ost.PingResult{
			LatencyMs: 2.41,
			JitterMs:  0.18,
			Samples:   10,
		},
		Download: &ost.PhaseResult{
			Bytes:        100_000_000,
			Elapsed:      time.Second,
			BandwidthBps: ost.BandwidthBps(100_000_000, time.Second),
		},
		Upload: &ost.PhaseResult{
			Bytes:        50_000_000,
			Elapsed:      time.Second,
			BandwidthBps: ost.BandwidthBps(50_000_000, time.Second),
		},
	}
}

func TestHuman(t *testing.T) {
	var buf bytes.Buffer
	Human(&buf, sampleResult(), "dev")
	s := buf.String()
	if !strings.Contains(s, "OpenSpeedTest CLI") {
		t.Fatal(s)
	}
	if !strings.Contains(s, "Download:") || !strings.Contains(s, "Upload:") {
		t.Fatal(s)
	}
	if !strings.Contains(s, "Mbps") {
		t.Fatal(s)
	}
}

func TestJSON(t *testing.T) {
	var buf bytes.Buffer
	if err := JSON(&buf, sampleResult(), "0.1.0"); err != nil {
		t.Fatal(err)
	}
	var m map[string]any
	if err := json.Unmarshal(buf.Bytes(), &m); err != nil {
		t.Fatal(err)
	}
	if m["type"] != "result" {
		t.Fatalf("%v", m)
	}
}
