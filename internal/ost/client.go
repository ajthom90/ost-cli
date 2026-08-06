package ost

import (
	"context"
	"fmt"
	"io"
	"net/http"
	"strconv"
	"sync/atomic"
	"time"
)

const defaultUserAgent = "ost-cli/" + "dev"

// Options controls a full Run.
type Options struct {
	Connections  int
	Duration     time.Duration
	PingSamples  int
	SkipDownload bool
	SkipUpload   bool
	// OnProgress is called with phase status messages (optional).
	OnProgress func(msg string)
}

// DefaultOptions returns recommended OpenSpeedTest-like settings.
func DefaultOptions() Options {
	return Options{
		Connections: 6,
		Duration:    15 * time.Second,
		PingSamples: 10,
	}
}

// Client talks to an OpenSpeedTest server.
type Client struct {
	HTTP      *http.Client
	Base      *BaseURL
	UserAgent string
}

// NewClient constructs a Client. httpClient must be non-nil.
func NewClient(base *BaseURL, httpClient *http.Client) *Client {
	return &Client{
		HTTP:      httpClient,
		Base:      base,
		UserAgent: defaultUserAgent,
	}
}

func (c *Client) progress(opt Options, msg string) {
	if opt.OnProgress != nil {
		opt.OnProgress(msg)
	}
}

func (c *Client) newRequest(ctx context.Context, method, rawURL string, body io.Reader) (*http.Request, error) {
	req, err := http.NewRequestWithContext(ctx, method, rawURL, body)
	if err != nil {
		return nil, err
	}
	ua := c.UserAgent
	if ua == "" {
		ua = defaultUserAgent
	}
	req.Header.Set("User-Agent", ua)
	req.Header.Set("Cache-Control", "no-cache")
	req.Header.Set("Pragma", "no-cache")
	return req, nil
}

func cacheBust(url string, n int64) string {
	sep := "?"
	// crude but fine for our paths
	for i := 0; i < len(url); i++ {
		if url[i] == '?' {
			sep = "&"
			break
		}
	}
	return url + sep + "r=" + strconv.FormatInt(n, 10)
}

// Check verifies the server responds to a download path GET.
func (c *Client) Check(ctx context.Context) error {
	u := cacheBust(c.Base.Endpoint("/downloading"), time.Now().UnixNano())
	req, err := c.newRequest(ctx, http.MethodGet, u, nil)
	if err != nil {
		return err
	}
	resp, err := c.HTTP.Do(req)
	if err != nil {
		return fmt.Errorf("connectivity check failed: %w", err)
	}
	defer resp.Body.Close()
	_, _ = io.Copy(io.Discard, resp.Body)
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return fmt.Errorf("connectivity check: unexpected status %s", resp.Status)
	}
	return nil
}

// Run executes ping and optional download/upload phases.
func (c *Client) Run(ctx context.Context, opt Options) (*Result, error) {
	if opt.Connections < 1 {
		opt.Connections = 1
	}
	if opt.Connections > 32 {
		opt.Connections = 32
	}
	if opt.Duration <= 0 {
		opt.Duration = 15 * time.Second
	}
	if opt.PingSamples < 1 {
		opt.PingSamples = 10
	}

	res := &Result{
		Server:    c.Base.Raw,
		Scheme:    c.Base.Scheme,
		StartedAt: time.Now().UTC(),
	}

	c.progress(opt, "Retrieving server info...")
	if err := c.Check(ctx); err != nil {
		return res, err
	}

	c.progress(opt, "Testing latency...")
	ping, err := c.Ping(ctx, opt.PingSamples)
	if err != nil {
		return res, fmt.Errorf("ping: %w", err)
	}
	res.Ping = ping

	var phaseErr error

	if !opt.SkipDownload {
		c.progress(opt, "Testing download speed...")
		dl, err := c.Download(ctx, opt.Connections, opt.Duration)
		if err != nil {
			phaseErr = fmt.Errorf("download: %w", err)
		} else {
			res.Download = &dl
		}
	}

	if !opt.SkipUpload {
		c.progress(opt, "Testing upload speed...")
		ul, err := c.Upload(ctx, opt.Connections, opt.Duration)
		if err != nil {
			if phaseErr != nil {
				phaseErr = fmt.Errorf("%v; upload: %w", phaseErr, err)
			} else {
				phaseErr = fmt.Errorf("upload: %w", err)
			}
		} else {
			res.Upload = &ul
		}
	}

	if phaseErr != nil {
		return res, phaseErr
	}
	return res, nil
}

// atomicCounter is a small helper for concurrent byte totals.
type atomicCounter struct {
	n atomic.Int64
}

func (a *atomicCounter) Add(v int64) { a.n.Add(v) }
func (a *atomicCounter) Load() int64 { return a.n.Load() }
