# ost-cli Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a Go CLI binary `ost-cli` that runs multi-stream OpenSpeedTest-compatible speed tests (ping, download, upload) with speedtest-cli-like human output, JSON mode, HTTP/HTTPS, interactive TLS warnings, and multi-arch GitHub releases.

**Architecture:** Thin CLI in `cmd/ost-cli` wires flags to `internal/ost` (HTTP client: normalize URL, ping/jitter, concurrent download/upload) and `internal/tlsutil` (cert-failure prompt / `-k` / `-y`). `internal/output` formats human and JSON results. Stdlib `net/http` only for networking; `CGO_ENABLED=0` cross-compile for six targets.

**Tech Stack:** Go 1.22+, stdlib (`flag`, `net/http`, `crypto/tls`, `encoding/json`), Makefile, GitHub Actions, GoReleaser, MIT license.

## Global Constraints

- Module path: `github.com/ajthom90/ost-cli`
- Binary name: `ost-cli`
- License: MIT
- `--server` / `-s` required (no default public server)
- Output: human default + `--json` only
- TLS: verify by default; interactive prompt on failure; `-k` skip-verify; `-y` auto-accept; non-TTY without `-k`/`-y` exits 3
- Exit codes: 0 success, 1 usage, 2 network, 3 TLS refused, 4 partial failure
- Default connections: 6 (range 1–32); default duration: 15s; default ping samples: 10
- Endpoints: GET `/downloading`, POST `/upload` relative to base URL
- Throughput: raw Mbps = bytes×8 / seconds / 1e6 (no overhead compensation)
- Release targets: windows/darwin/linux × amd64/arm64
- Homebrew tap: after first tag only (document; do not block v1)

**Manual test servers:**

- `https://speedtest.int.aafoods.com` (trusted HTTPS)
- `https://192.168.0.103:3001` (self-signed HTTPS)
- `http://192.168.0.103:3000` (HTTP)

---

## File structure

| Path | Responsibility |
|------|----------------|
| `cmd/ost-cli/main.go` | Flags, TLS decision wiring, run phases, exit codes |
| `internal/ost/url.go` | Parse/normalize base server URL |
| `internal/ost/client.go` | HTTP client factory, connectivity, Run orchestration |
| `internal/ost/ping.go` | Latency samples + jitter |
| `internal/ost/download.go` | Multi-stream download |
| `internal/ost/upload.go` | Multi-stream upload |
| `internal/ost/types.go` | Result structs shared with output |
| `internal/ost/*_test.go` | Unit tests |
| `internal/tlsutil/tlsutil.go` | Insecure transport, cert info extract, prompt |
| `internal/tlsutil/tlsutil_test.go` | Prompt/non-interactive tests |
| `internal/output/human.go` | Human formatter |
| `internal/output/json.go` | JSON formatter |
| `internal/output/*_test.go` | Formatter tests |
| `LICENSE` | MIT |
| `README.md` | Install, usage, examples |
| `Makefile` | build, test, cross |
| `.gitignore` | binaries, dist |
| `.github/workflows/ci.yml` | test + build |
| `.goreleaser.yaml` | multi-arch release |
| `.github/workflows/release.yml` | tag release |

---

### Task 1: Scaffold module, license, ignore, Makefile

**Files:**
- Create: `go.mod`, `LICENSE`, `.gitignore`, `Makefile`, `cmd/ost-cli/main.go` (stub)

**Interfaces:**
- Produces: module `github.com/ajthom90/ost-cli`; stub `main` printing version

- [ ] **Step 1: Initialize module and stub**

```bash
cd /Users/ajthom90/projects/ost-cli
go mod init github.com/ajthom90/ost-cli
mkdir -p cmd/ost-cli
```

`cmd/ost-cli/main.go`:

```go
package main

import (
	"fmt"
	"os"
)

var version = "dev"

func main() {
	if len(os.Args) > 1 && (os.Args[1] == "-V" || os.Args[1] == "--version") {
		fmt.Printf("ost-cli %s\n", version)
		return
	}
	fmt.Fprintln(os.Stderr, "ost-cli: not implemented")
	os.Exit(1)
}
```

- [ ] **Step 2: LICENSE (MIT), .gitignore, Makefile**

MIT copyright: `Copyright (c) 2026 Andrew J. Thom`

`.gitignore`:

```
/ost-cli
/ost-cli.exe
/dist/
*.test
coverage.out
```

`Makefile`:

```makefile
VERSION ?= dev
LDFLAGS := -s -w -X main.version=$(VERSION)

.PHONY: build test vet cross clean
build:
	CGO_ENABLED=0 go build -ldflags "$(LDFLAGS)" -o ost-cli ./cmd/ost-cli

test:
	go test ./...

vet:
	go vet ./...

cross:
	@mkdir -p dist
	@for pair in windows/amd64 windows/arm64 darwin/amd64 darwin/arm64 linux/amd64 linux/arm64; do \
		os=$${pair%/*}; arch=$${pair#*/}; \
		ext=""; [ "$$os" = "windows" ] && ext=".exe"; \
		out="dist/ost-cli_$${os}_$${arch}$${ext}"; \
		echo "building $$out"; \
		CGO_ENABLED=0 GOOS=$$os GOARCH=$$arch go build -ldflags "$(LDFLAGS)" -o "$$out" ./cmd/ost-cli; \
	done

clean:
	rm -rf ost-cli dist
```

- [ ] **Step 3: Verify build**

```bash
make build && ./ost-cli --version
```

Expected: `ost-cli dev`

- [ ] **Step 4: Commit**

```bash
git add go.mod LICENSE .gitignore Makefile cmd/ost-cli/main.go
git commit -m "chore: scaffold Go module, MIT license, and Makefile"
```

---

### Task 2: URL normalization (`internal/ost`)

**Files:**
- Create: `internal/ost/url.go`, `internal/ost/url_test.go`

**Interfaces:**
- Produces:
  - `type BaseURL struct { Scheme, Host, PathPrefix string; Raw string }`
  - `func ParseServerURL(raw string) (*BaseURL, error)` — requires http/https, non-empty host; strips trailing `/`; PathPrefix has no trailing slash (may be empty or like `/speed`)
  - `func (b *BaseURL) Endpoint(path string) string` — joins Raw base + path (path starts with `/downloading` or `/upload`)

- [ ] **Step 1: Write failing tests**

```go
package ost

import "testing"

func TestParseServerURL_HTTP(t *testing.T) {
	b, err := ParseServerURL("http://192.168.0.103:3000/")
	if err != nil {
		t.Fatal(err)
	}
	if b.Scheme != "http" || b.Host != "192.168.0.103:3000" {
		t.Fatalf("got %+v", b)
	}
	if got := b.Endpoint("/downloading"); got != "http://192.168.0.103:3000/downloading" {
		t.Fatalf("endpoint %q", got)
	}
}

func TestParseServerURL_RejectFTP(t *testing.T) {
	if _, err := ParseServerURL("ftp://x"); err == nil {
		t.Fatal("expected error")
	}
}

func TestParseServerURL_PathPrefix(t *testing.T) {
	b, err := ParseServerURL("https://example.com/speed/")
	if err != nil {
		t.Fatal(err)
	}
	if got := b.Endpoint("/upload"); got != "https://example.com/speed/upload" {
		t.Fatalf("got %q", got)
	}
}
```

- [ ] **Step 2: Run tests — expect FAIL**

```bash
go test ./internal/ost/ -run TestParseServerURL -v
```

- [ ] **Step 3: Implement `url.go`**

Use `net/url.Parse`. Reject empty, missing host, schemes other than http/https. Store cleaned string for Endpoint.

- [ ] **Step 4: Tests pass; commit**

```bash
go test ./internal/ost/ -count=1
git add internal/ost/
git commit -m "feat: parse and normalize OpenSpeedTest server URLs"
```

---

### Task 3: Result types and Mbps math

**Files:**
- Create: `internal/ost/types.go`, `internal/ost/math.go`, `internal/ost/math_test.go`

**Interfaces:**
- Produces:
  - `type PhaseResult struct { Bytes int64; Elapsed time.Duration; BandwidthBps float64 }`
  - `type PingResult struct { LatencyMs, JitterMs float64; Samples int }`
  - `type Result struct { Server string; Scheme string; Ping PingResult; Download, Upload *PhaseResult; StartedAt time.Time }`
  - `func BandwidthBps(bytes int64, elapsed time.Duration) float64`
  - `func Mbps(bps float64) float64` — bps/1e6
  - `func FormatDataUsed(bytes int64) string` — human MB/GB
  - `func MeanLatencyMs(samples []time.Duration) float64`
  - `func JitterMs(samples []time.Duration) float64` — mean absolute successive difference in ms

- [ ] **Step 1: Tests for Mbps and jitter**

```go
func TestBandwidthBps(t *testing.T) {
	// 125000000 bytes in 1s => 1e9 bps => 1000 Mbps
	bps := BandwidthBps(125_000_000, time.Second)
	if Mbps(bps) < 999.9 || Mbps(bps) > 1000.1 {
		t.Fatalf("Mbps=%v", Mbps(bps))
	}
}

func TestJitterMs(t *testing.T) {
	// 10ms, 20ms, 10ms -> successive diffs 10, 10 -> mean 10
	s := []time.Duration{10 * time.Millisecond, 20 * time.Millisecond, 10 * time.Millisecond}
	if j := JitterMs(s); j < 9.9 || j > 10.1 {
		t.Fatalf("jitter=%v", j)
	}
}
```

- [ ] **Step 2: Implement types + math; tests pass; commit**

```bash
git commit -m "feat: result types and throughput/jitter helpers"
```

---

### Task 4: Ping implementation

**Files:**
- Create: `internal/ost/ping.go`, `internal/ost/ping_test.go`
- Modify: `internal/ost/client.go` (introduce Client)

**Interfaces:**
- Produces:
  - `type Client struct { HTTP *http.Client; Base *BaseURL; UserAgent string }`
  - `func (c *Client) Ping(ctx context.Context, samples int) (PingResult, error)` — GET `Endpoint("/downloading")` with cache-bust query `r=<n>`; measure full RTT; discard body with `io.Copy(io.Discard, ...)`; on first sample failure return error; partial samples OK if ≥1 success

- [ ] **Step 1: httptest-based test**

Serve 200 OK on `/downloading`; client with short timeout; assert Samples > 0 and LatencyMs ≥ 0.

- [ ] **Step 2: Implement Ping; pass; commit**

```bash
git commit -m "feat: multi-sample ping and jitter measurement"
```

---

### Task 5: Download multi-stream

**Files:**
- Create: `internal/ost/download.go`, `internal/ost/download_test.go`

**Interfaces:**
- Produces:
  - `func (c *Client) Download(ctx context.Context, connections int, duration time.Duration) (PhaseResult, error)`
  - Spawns `connections` goroutines; each loops GET download URL until `duration` elapses or ctx done; sum atomic byte counter; Elapsed = wall clock; BandwidthBps from totals
  - Cancel in-flight requests when duration ends

- [ ] **Step 1: Test with httptest streaming large body (e.g. infinite or multi-MB zeros)**

Assert Bytes > 0 and BandwidthBps > 0 for duration ~200ms, connections=2.

- [ ] **Step 2: Implement; pass; commit**

```bash
git commit -m "feat: multi-stream download speed test"
```

---

### Task 6: Upload multi-stream

**Files:**
- Create: `internal/ost/upload.go`, `internal/ost/upload_test.go`

**Interfaces:**
- Produces:
  - `func (c *Client) Upload(ctx context.Context, connections int, duration time.Duration) (PhaseResult, error)`
  - POST `Content-Type: application/octet-stream` with ~1 MiB zero buffer (reuse); loop until duration; count only fully written request bodies / successful 2xx
  - Server may be static file accepting POST (OpenSpeedTest pattern)

- [ ] **Step 1: httptest reads and discards POST body; assert bytes transferred**

- [ ] **Step 2: Implement; pass; commit**

```bash
git commit -m "feat: multi-stream upload speed test"
```

---

### Task 7: Client Run orchestration + connectivity

**Files:**
- Modify: `internal/ost/client.go`, add `client_test.go`

**Interfaces:**
- Produces:
  - `type Options struct { Connections int; Duration time.Duration; PingSamples int; SkipDownload, SkipUpload bool }`
  - `func NewClient(base *BaseURL, httpClient *http.Client) *Client`
  - `func (c *Client) Check(ctx context.Context) error` — GET download path once
  - `func (c *Client) Run(ctx context.Context, opt Options) (*Result, error)` — Check, Ping, Download, Upload per flags; populate Result; if a phase fails after others succeeded, still return Result + error wrapping partial failure (CLI maps to exit 4)

Default Options: Connections=6, Duration=15s, PingSamples=10.

- [ ] **Step 1: Integration-style unit test with httptest handling /downloading GET and /upload POST**

- [ ] **Step 2: Implement Run; commit**

```bash
git commit -m "feat: orchestrate connectivity, ping, download, and upload"
```

---

### Task 8: TLS utilities

**Files:**
- Create: `internal/tlsutil/tlsutil.go`, `internal/tlsutil/tlsutil_test.go`

**Interfaces:**
- Produces:
  - `func InsecureHTTPClient(timeout time.Duration) *http.Client` — TLS InsecureSkipVerify true
  - `func DefaultHTTPClient(timeout time.Duration) *http.Client`
  - `type CertFailure struct { URL string; Err error; PeerCerts []*x509.Certificate }`
  - `func ProbeTLS(ctx context.Context, rawURL string) error` — dial with verify; on x509 error return wrapped CertFailure if possible
  - `func FormatCertWarning(cf CertFailure) string` — multi-line stderr text
  - `func ConfirmAccept(r io.Reader, w io.Writer) (bool, error)` — print prompt; read line; y/yes case-insensitive
  - `func ShouldPrompt(stdinIsTTY bool, insecure, yes bool) (action string)` values: `"proceed"`, `"prompt"`, `"insecure"`, `"refuse"`  
    Logic: if insecure → insecure; if no TLS issue N/A at this layer; if yes → proceed after warn; if !tty → refuse; else prompt

Probe flow is used by main: try default client Check; if TLS error, apply policy, maybe rebuild client with InsecureHTTPClient.

- [ ] **Step 1: Unit tests for ConfirmAccept and ShouldPrompt (table-driven)**

- [ ] **Step 2: Implement; commit**

```bash
git commit -m "feat: TLS probe, insecure client, and cert acceptance prompt"
```

---

### Task 9: Output formatters

**Files:**
- Create: `internal/output/human.go`, `internal/output/json.go`, `*_test.go`

**Interfaces:**
- Consumes: `ost.Result`
- Produces:
  - `func Human(w io.Writer, res *ost.Result, version string)`
  - `func JSON(w io.Writer, res *ost.Result, version string) error`
  - JSON fields per design: type, timestamp, server, ping, download, upload, client

Human template:

```text
OpenSpeedTest CLI by ost-cli
Server: <url>
     Latency:   xx.xx ms   (x.xx ms jitter)

  Download:   xxx.xx Mbps (data used: x.xx GB)
    Upload:   xxx.xx Mbps (data used: x.xx GB)
```

Skip download/upload lines if nil.

- [ ] **Step 1: Golden-ish tests with fixed Result**

- [ ] **Step 2: Implement; commit**

```bash
git commit -m "feat: human and JSON result formatters"
```

---

### Task 10: CLI main wiring

**Files:**
- Modify: `cmd/ost-cli/main.go` (full implementation)
- Create: `cmd/ost-cli/main_test.go` if useful for flag parsing (optional extract `run(args []string) int`)

**Interfaces:**
- Flags: `-s/--server`, `--json`, `-k/--insecure`, `-y/--yes`, `-c/--connections`, `-d/--duration`, `--no-upload`, `--no-download`, `-V/--version`, `-h/--help`
- Progress lines to stderr when !json && isatty
- Exit codes per design
- Duration flag in seconds (float or int; use float64 seconds)
- Detect TTY: `golang.org/x/term` `term.IsTerminal(int(os.Stdin.Fd()))` — add module dependency if needed, or syscall-free heuristic: only prompt if stdin is terminal via `golang.org/x/term`

- [ ] **Step 1: Implement full main**

Flow:

1. Parse flags; if no server → usage exit 1
2. ParseServerURL
3. Build default HTTP client (timeout 0 or high for long tests; use Transport Dial timeout 10s)
4. If https and !insecure: ProbeTLS or Check; on cert error → warning; policy → exit 3 or switch to insecure client
5. If insecure from start: warn once
6. NewClient.Run with Options
7. Print Human or JSON
8. Map errors to exit codes

- [ ] **Step 2: `make build && ./ost-cli -h`**

- [ ] **Step 3: Commit**

```bash
git commit -m "feat: wire ost-cli flags, TLS policy, and test runner"
```

---

### Task 11: Live manual verification

**Files:** none (manual)

- [ ] **Step 1: HTTP**

```bash
./ost-cli -s http://192.168.0.103:3000 -d 5 -c 4
```

Expected: latency + download + upload Mbps > 0

- [ ] **Step 2: Trusted HTTPS**

```bash
./ost-cli -s https://speedtest.int.aafoods.com -d 5
```

Expected: no cert prompt; results

- [ ] **Step 3: Self-signed**

```bash
./ost-cli -s https://192.168.0.103:3001 -d 5 -k
./ost-cli -s https://192.168.0.103:3001 -d 5 -y
# without flags in non-interactive: expect exit 3
./ost-cli -s https://192.168.0.103:3001 -d 5 </dev/null; echo $?
```

- [ ] **Step 4: JSON**

```bash
./ost-cli -s http://192.168.0.103:3000 -d 3 --json | jq .
```

- [ ] **Step 5: Commit any fixes**

---

### Task 12: README, CI, GoReleaser, GitHub repo

**Files:**
- Create: `README.md`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `.goreleaser.yaml`

**README sections:** What it is, Install (`go install`, Releases, future brew), Usage, Flags, TLS notes, Examples with three servers, License MIT, Homebrew note (post first tag).

**ci.yml:** on push/PR — setup-go, `go test ./...`, `go vet`, `make build`

**goreleaser:** builds for 6 targets, archives, checksums, changelog

**release.yml:** on tags `v*` run goreleaser

- [ ] **Step 1: Write files**

- [ ] **Step 2: `make test && make cross`** — six binaries in dist/

- [ ] **Step 3: Create GitHub repo and push**

```bash
gh repo create ajthom90/ost-cli --public --source=. --remote=origin --description "CLI speed test client for OpenSpeedTest servers" --push
```

If repo exists, set remote and push.

- [ ] **Step 4: Final commit if needed**

```bash
git add README.md .github .goreleaser.yaml
git commit -m "docs: README, CI, and GoReleaser multi-arch releases"
git push -u origin main
```

---

## Spec coverage checklist

| Spec item | Task |
|-----------|------|
| Required --server | 10 |
| Human + JSON | 9, 10 |
| Multi-stream download/upload | 5, 6 |
| Ping/jitter | 4 |
| HTTP + HTTPS | 7, 8, 10 |
| Interactive TLS / -k / -y | 8, 10 |
| Exit codes | 10 |
| Six arch binaries | 1, 12 |
| MIT + GitHub | 1, 12 |
| No overhead compensation | 3 |
| Homebrew after first tag | 12 README only |

## Execution notes

- Prefer implementing in this order; keep packages compiling after each task.
- Live servers are LAN/internal — skip Task 11 steps that are unreachable and note in PR/commit message.
- Do not create homebrew-tap in v1 implementation.
