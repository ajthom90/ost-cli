package ost

import (
	"context"
	"fmt"
	"io"
	"net/http"
	"time"
)

// Ping measures RTT to the server with multiple samples.
func (c *Client) Ping(ctx context.Context, samples int) (PingResult, error) {
	if samples < 1 {
		samples = 1
	}
	var durations []time.Duration
	var lastErr error

	for i := 0; i < samples; i++ {
		if err := ctx.Err(); err != nil {
			lastErr = err
			break
		}
		u := cacheBust(c.Base.Endpoint("/downloading"), time.Now().UnixNano()+int64(i))
		req, err := c.newRequest(ctx, http.MethodGet, u, nil)
		if err != nil {
			lastErr = err
			continue
		}
		start := time.Now()
		resp, err := c.HTTP.Do(req)
		elapsed := time.Since(start)
		if err != nil {
			lastErr = err
			continue
		}
		_, _ = io.Copy(io.Discard, resp.Body)
		resp.Body.Close()
		if resp.StatusCode < 200 || resp.StatusCode >= 300 {
			lastErr = fmt.Errorf("unexpected status %s", resp.Status)
			continue
		}
		durations = append(durations, elapsed)
	}

	if len(durations) == 0 {
		if lastErr != nil {
			return PingResult{}, lastErr
		}
		return PingResult{}, fmt.Errorf("no successful ping samples")
	}

	return PingResult{
		LatencyMs: MeanLatencyMs(durations),
		JitterMs:  JitterMs(durations),
		Samples:   len(durations),
	}, nil
}
