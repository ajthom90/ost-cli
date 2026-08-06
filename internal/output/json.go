package output

import (
	"encoding/json"
	"io"
	"runtime"
	"time"

	"github.com/ajthom90/ost-cli/internal/ost"
)

type jsonResult struct {
	Type      string       `json:"type"`
	Timestamp string       `json:"timestamp"`
	Server    jsonServer   `json:"server"`
	Ping      jsonPing     `json:"ping"`
	Download  *jsonPhase   `json:"download,omitempty"`
	Upload    *jsonPhase   `json:"upload,omitempty"`
	Client    jsonClient   `json:"client"`
}

type jsonServer struct {
	URL    string `json:"url"`
	Scheme string `json:"scheme"`
}

type jsonPing struct {
	LatencyMs float64 `json:"latency_ms"`
	JitterMs  float64 `json:"jitter_ms"`
	Samples   int     `json:"samples"`
}

type jsonPhase struct {
	BandwidthBps float64 `json:"bandwidth_bps"`
	Bytes        int64   `json:"bytes"`
	ElapsedMs    int64   `json:"elapsed_ms"`
}

type jsonClient struct {
	Version string `json:"version"`
	OS      string `json:"os"`
	Arch    string `json:"arch"`
}

// JSON writes a machine-readable result object.
func JSON(w io.Writer, res *ost.Result, version string) error {
	out := jsonResult{
		Type:      "result",
		Timestamp: res.StartedAt.UTC().Format(time.RFC3339),
		Server: jsonServer{
			URL:    res.Server,
			Scheme: res.Scheme,
		},
		Ping: jsonPing{
			LatencyMs: res.Ping.LatencyMs,
			JitterMs:  res.Ping.JitterMs,
			Samples:   res.Ping.Samples,
		},
		Client: jsonClient{
			Version: version,
			OS:      runtime.GOOS,
			Arch:    runtime.GOARCH,
		},
	}
	if out.Timestamp == "" || res.StartedAt.IsZero() {
		out.Timestamp = time.Now().UTC().Format(time.RFC3339)
	}
	if res.Download != nil {
		out.Download = phaseJSON(res.Download)
	}
	if res.Upload != nil {
		out.Upload = phaseJSON(res.Upload)
	}
	enc := json.NewEncoder(w)
	enc.SetIndent("", "  ")
	return enc.Encode(out)
}

func phaseJSON(p *ost.PhaseResult) *jsonPhase {
	return &jsonPhase{
		BandwidthBps: p.BandwidthBps,
		Bytes:        p.Bytes,
		ElapsedMs:    p.Elapsed.Milliseconds(),
	}
}
