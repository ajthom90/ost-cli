package ost

import (
	"context"
	"fmt"
	"io"
	"net/http"
	"sync"
	"time"
)

// Download runs a multi-stream download test for approximately duration.
func (c *Client) Download(ctx context.Context, connections int, duration time.Duration) (PhaseResult, error) {
	if connections < 1 {
		connections = 1
	}
	phaseCtx, cancel := context.WithTimeout(ctx, duration+5*time.Second)
	defer cancel()

	deadline := time.Now().Add(duration)
	var total atomicCounter
	var wg sync.WaitGroup
	errCh := make(chan error, connections)

	start := time.Now()
	for i := 0; i < connections; i++ {
		wg.Add(1)
		go func(worker int) {
			defer wg.Done()
			var n int64
			for {
				if time.Now().After(deadline) {
					return
				}
				if phaseCtx.Err() != nil {
					return
				}
				u := cacheBust(c.Base.Endpoint("/downloading"), time.Now().UnixNano()+int64(worker))
				req, err := c.newRequest(phaseCtx, http.MethodGet, u, nil)
				if err != nil {
					select {
					case errCh <- err:
					default:
					}
					return
				}
				resp, err := c.HTTP.Do(req)
				if err != nil {
					if phaseCtx.Err() != nil || time.Now().After(deadline) {
						return
					}
					select {
					case errCh <- err:
					default:
					}
					return
				}
				written, copyErr := io.Copy(io.Discard, resp.Body)
				resp.Body.Close()
				if copyErr != nil && phaseCtx.Err() == nil && !time.Now().After(deadline) {
					select {
					case errCh <- copyErr:
					default:
					}
					return
				}
				if resp.StatusCode < 200 || resp.StatusCode >= 300 {
					select {
					case errCh <- fmt.Errorf("download status %s", resp.Status):
					default:
					}
					return
				}
				n += written
				total.Add(written)
				_ = n
			}
		}(i)
	}
	wg.Wait()
	elapsed := time.Since(start)
	bytes := total.Load()

	select {
	case err := <-errCh:
		if bytes == 0 {
			return PhaseResult{}, err
		}
		// partial success: still report measured throughput
	default:
	}

	if bytes == 0 {
		return PhaseResult{}, fmt.Errorf("download transferred 0 bytes")
	}

	return PhaseResult{
		Bytes:        bytes,
		Elapsed:      elapsed,
		BandwidthBps: BandwidthBps(bytes, elapsed),
	}, nil
}
