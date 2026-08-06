package ost

import (
	"bytes"
	"context"
	"fmt"
	"io"
	"net/http"
	"sync"
	"time"
)

const uploadChunkSize = 1 << 20 // 1 MiB

// Upload runs a multi-stream upload test for approximately duration.
func (c *Client) Upload(ctx context.Context, connections int, duration time.Duration) (PhaseResult, error) {
	if connections < 1 {
		connections = 1
	}
	phaseCtx, cancel := context.WithTimeout(ctx, duration+5*time.Second)
	defer cancel()

	deadline := time.Now().Add(duration)
	chunk := make([]byte, uploadChunkSize)
	var total atomicCounter
	var wg sync.WaitGroup
	errCh := make(chan error, connections)

	start := time.Now()
	for i := 0; i < connections; i++ {
		wg.Add(1)
		go func(worker int) {
			defer wg.Done()
			for {
				if time.Now().After(deadline) {
					return
				}
				if phaseCtx.Err() != nil {
					return
				}
				u := cacheBust(c.Base.Endpoint("/upload"), time.Now().UnixNano()+int64(worker))
				body := bytes.NewReader(chunk)
				req, err := c.newRequest(phaseCtx, http.MethodPost, u, body)
				if err != nil {
					select {
					case errCh <- err:
					default:
					}
					return
				}
				req.Header.Set("Content-Type", "application/octet-stream")
				req.ContentLength = int64(len(chunk))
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
				_, _ = io.Copy(io.Discard, resp.Body)
				resp.Body.Close()
				if resp.StatusCode < 200 || resp.StatusCode >= 300 {
					select {
					case errCh <- fmt.Errorf("upload status %s", resp.Status):
					default:
					}
					return
				}
				total.Add(int64(len(chunk)))
			}
		}(i)
	}
	wg.Wait()
	elapsed := time.Since(start)
	bytesTransferred := total.Load()

	select {
	case err := <-errCh:
		if bytesTransferred == 0 {
			return PhaseResult{}, err
		}
	default:
	}

	if bytesTransferred == 0 {
		return PhaseResult{}, fmt.Errorf("upload transferred 0 bytes")
	}

	return PhaseResult{
		Bytes:        bytesTransferred,
		Elapsed:      elapsed,
		BandwidthBps: BandwidthBps(bytesTransferred, elapsed),
	}, nil
}
