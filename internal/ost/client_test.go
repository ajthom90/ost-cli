package ost

import (
	"context"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

func testServer() *httptest.Server {
	payload := strings.Repeat("x", 64*1024)
	return httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch {
		case strings.HasPrefix(r.URL.Path, "/downloading"):
			w.WriteHeader(http.StatusOK)
			_, _ = io.WriteString(w, payload)
		case strings.HasPrefix(r.URL.Path, "/upload"):
			_, _ = io.Copy(io.Discard, r.Body)
			w.WriteHeader(http.StatusOK)
		default:
			http.NotFound(w, r)
		}
	}))
}

func TestPingDownloadUpload(t *testing.T) {
	srv := testServer()
	defer srv.Close()

	base, err := ParseServerURL(srv.URL)
	if err != nil {
		t.Fatal(err)
	}
	c := NewClient(base, srv.Client())

	ctx := context.Background()
	if err := c.Check(ctx); err != nil {
		t.Fatal(err)
	}

	ping, err := c.Ping(ctx, 3)
	if err != nil {
		t.Fatal(err)
	}
	if ping.Samples == 0 {
		t.Fatal("no ping samples")
	}

	dl, err := c.Download(ctx, 2, 200*time.Millisecond)
	if err != nil {
		t.Fatal(err)
	}
	if dl.Bytes == 0 || dl.BandwidthBps <= 0 {
		t.Fatalf("download result: %+v", dl)
	}

	ul, err := c.Upload(ctx, 2, 200*time.Millisecond)
	if err != nil {
		t.Fatal(err)
	}
	if ul.Bytes == 0 || ul.BandwidthBps <= 0 {
		t.Fatalf("upload result: %+v", ul)
	}
}

func TestRun(t *testing.T) {
	srv := testServer()
	defer srv.Close()

	base, err := ParseServerURL(srv.URL)
	if err != nil {
		t.Fatal(err)
	}
	c := NewClient(base, srv.Client())
	res, err := c.Run(context.Background(), Options{
		Connections: 2,
		Duration:    150 * time.Millisecond,
		PingSamples: 2,
	})
	if err != nil {
		t.Fatal(err)
	}
	if res.Download == nil || res.Upload == nil {
		t.Fatalf("missing phases: %+v", res)
	}
}
