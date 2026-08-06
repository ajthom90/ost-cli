# ost-cli Design

**Date:** 2026-08-06  
**Status:** Approved for implementation planning  
**Repo:** https://github.com/ajthom90/ost-cli  
**License:** MIT  

## Summary

`ost-cli` is a Go command-line client that runs download, upload, and latency tests against a self-hosted [OpenSpeedTest](https://openspeedtest.com/) server. It produces human-readable output similar to classic `speedtest-cli` / Ookla CLI, plus optional JSON. It supports HTTP and HTTPS, with explicit handling and warnings for untrusted TLS certificates.

## Goals

- Single binary named `ost-cli` with a required `--server` URL.
- Protocol-compatible with stock OpenSpeedTest servers (static files + Docker image).
- Multi-stream throughput testing (default 6 connections, matching OpenSpeedTest’s XHR default).
- HTTP and HTTPS; verify TLS by default; interactive prompt on cert failure; `-k` / `-y` for non-interactive.
- Human output + `--json`.
- Cross-compile and release binaries for Windows/macOS/Linux × amd64/arm64.
- Public GitHub repository under MIT.

## Non-goals (v1)

- Default public OpenSpeedTest.com server (server URL always required).
- Config files / saved server list.
- CSV or other machine formats beyond JSON.
- ISP detection, packet loss, or shareable result URLs (speedtest.net-specific).
- homebrew-core submission.
- Homebrew formula in the initial code drop (see [Distribution](#distribution--homebrew)).

## Approach

**Go + stdlib HTTP**, multi-stream client mirroring OpenSpeedTest’s browser behavior (parallel GET `/downloading`, parallel POST `/upload`, multi-sample ping). Prefer few dependencies; `CGO_ENABLED=0` for portable binaries.

## CLI surface

```text
ost-cli --server <url> [flags]
```

| Flag | Short | Description |
|------|-------|-------------|
| `--server` | `-s` | **Required.** Base URL (e.g. `http://192.168.1.5:3000`, `https://speed.example.com:3001`) |
| `--json` | | JSON result on stdout; diagnostics/progress on stderr |
| `--insecure` | `-k` | Skip TLS verification; always print warning |
| `--yes` | `-y` | Non-interactive accept of cert failures after warning |
| `--connections` | `-c` | Parallel streams (default **6**, range 1–32) |
| `--duration` | `-d` | Approximate seconds per download/upload phase (default **15**) |
| `--no-upload` / `--no-download` | | Skip a phase |
| `--version` | `-V` | Print version |
| `--help` | `-h` | Help |

Server URL: scheme `http` or `https` only; host; optional port and path prefix. Trailing slashes stripped; endpoints appended relative to base.

### Human output (default)

Style similar to speedtest-cli / Ookla CLI, without ISP or result URL:

```text
OpenSpeedTest CLI by ost-cli
Server: https://speed.example.com:3001
     Latency:     2.41 ms   (0.18 ms jitter)

  Download:   942.35 Mbps (data used: 1.68 GB)
    Upload:   881.12 Mbps (data used: 1.57 GB)
```

Progress on TTY stderr during phases (e.g. “Testing download speed…”).

Speeds in **Mbps** (decimal: bytes × 8 / seconds / 1_000_000).

### JSON (`--json`)

Single result object on stdout after completion, including:

- `timestamp`, `server` (url, scheme)
- `ping` (latency_ms, jitter_ms, samples)
- `download` / `upload` (bandwidth_bps, bytes, elapsed_ms) when run
- `client` (version, os, arch)
- optional `interface` (internal IP / name when available)

### Exit codes

| Code | Meaning |
|------|---------|
| 0 | Success |
| 1 | Usage / invalid flags |
| 2 | Network / server unreachable |
| 3 | TLS rejected (user declined, or non-interactive without `-y`/`-k`) |
| 4 | Partial failure (e.g. one phase failed) |

## Test engine

### Endpoints (relative to base URL)

| Phase | Method | Path | Notes |
|-------|--------|------|--------|
| Ping | GET or HEAD | `/` or `/downloading` + cache-bust query | RTT samples |
| Download | GET | `/downloading?r=<random>` | Concurrent streams; discard body |
| Upload | POST | `/upload?r=<random>` | `Content-Type: application/octet-stream`; reusable buffer |

Compatible with OpenSpeedTest static hosting and official Docker (`HTTP :3000`, `HTTPS :3001`).

### Sequence

1. Normalize and validate base URL.
2. HTTPS: TLS handshake / probe; apply TLS policy on failure.
3. Connectivity check; fail fast with clear error.
4. Ping/jitter: default **10** samples; latency = mean of successful samples; jitter = mean absolute successive difference.
5. Download: `c` workers for ~`duration` seconds; sum bytes.
6. Upload: same with POST chunks (~1–4 MiB buffers).
7. Format result (human or JSON).

### Throughput

\[
\mathrm{Mbps} = \frac{\mathrm{bytes} \times 8}{\mathrm{elapsed\_seconds} \times 1\,000\,000}
\]

Wall-clock from phase start to phase end. **No overhead compensation in v1** (raw measured). Optional compensation can be added later.

### Runtime behavior

- Default 6 connections; discard download data; reuse upload buffers.
- Prefer not advertising compression that would distort measurement.
- Context cancellation on Ctrl+C.
- Dial timeout ~10s; phase duration + grace for overall phase timeout.
- HTTP/1.1 preferred when possible; HTTP/2 allowed if negotiated.

## TLS policy

- **Default:** system root verification (Go default).
- **HTTP:** no TLS path.
- **Valid HTTPS:** proceed without prompts.
- **Verification failure** (self-signed, hostname mismatch, unknown CA, expired, etc.):
  1. Warn on stderr (reason, host, subject/issuer/expiry when available).
  2. **TTY and neither `-k` nor `-y`:** prompt `Accept this certificate and continue? [y/N]`.
  3. **`-y`:** auto-accept after warning; skip verify for this process only.
  4. **`-k`:** skip verify from the start; always print a short warning.
  5. **Non-TTY without `-y`/`-k`:** refuse; exit 3 with hint to use `-k` or `-y`.
- No persistent trust store in v1.
- Warnings on stderr so `--json` stdout stays clean.

### Manual verification servers

| URL | Role |
|-----|------|
| `https://speedtest.int.aafoods.com` | Trusted HTTPS |
| `https://192.168.0.103:3001` | Self-signed / untrusted HTTPS |
| `http://192.168.0.103:3000` | Plain HTTP |

## Package layout

```text
cmd/ost-cli/          # main, flags, version ldflags
internal/ost/         # ping, download, upload, result types
internal/tlsutil/     # cert error handling, insecure transport
internal/output/      # human + JSON formatters
docs/superpowers/     # design + plans
.github/workflows/    # ci.yml, release.yml
LICENSE               # MIT
README.md
Makefile              # build, test, cross-compile helpers
.go module files
```

## Build & release

- Module: `github.com/ajthom90/ost-cli`
- Version via `-ldflags "-X main.version=…"`
- `CGO_ENABLED=0`
- Artifacts:

| GOOS | GOARCH | Example name |
|------|--------|--------------|
| windows | amd64 | `ost-cli_windows_amd64.exe` |
| windows | arm64 | `ost-cli_windows_arm64.exe` |
| darwin | amd64 | `ost-cli_darwin_amd64` |
| darwin | arm64 | `ost-cli_darwin_arm64` |
| linux | amd64 | `ost-cli_linux_amd64` |
| linux | arm64 | `ost-cli_linux_arm64` |

- **CI:** `go test`, `go vet`, build on PR/push.
- **Release:** tag `v*` → GitHub Release with all six binaries + `SHA256SUMS` (GoReleaser preferred).

### Install (v1)

```bash
go install github.com/ajthom90/ost-cli/cmd/ost-cli@latest
# or download the matching asset from GitHub Releases
```

## Distribution & Homebrew

**v1 deliverable:** GitHub Releases + `go install` only.

**Immediately after first tagged release (same project plan, not blocking CLI completeness):**

1. Create public tap repo `ajthom90/homebrew-tap` (or equivalent).
2. Wire GoReleaser `brews` to publish/update the formula on each `v*` tag.
3. Document: `brew install ajthom90/tap/ost-cli`.

**Out of scope:** submitting to homebrew-core until the project has stable releases and meaningful usage.

## Testing strategy

- Unit tests: URL normalization, Mbps math, jitter, JSON shape, flag validation.
- TLS policy tests with `net/http/httptest` and custom certificates where practical.
- Integration (manual / optional CI if network allows): three servers above — trusted HTTPS, self-signed (`-k`/`-y`/refuse), HTTP.
- Cross-compile smoke: all six `GOOS`/`GOARCH` produce binaries.

## Open decisions resolved

| Topic | Decision |
|-------|----------|
| Language | Go |
| License | MIT |
| Server default | None; `--server` required |
| Output formats | Human + JSON |
| TLS on failure | Interactive prompt; `-k` / `-y` for automation |
| Throughput model | Multi-stream, OpenSpeedTest-compatible |
| Homebrew | After first tag via personal tap; not homebrew-core |

## Success criteria

1. `ost-cli -s http://192.168.0.103:3000` completes ping/download/upload and prints speedtest-like output.
2. Trusted HTTPS works without prompts.
3. Self-signed HTTPS prompts (or `-k`/`-y`) with clear warnings; non-interactive refuse without flags.
4. `--json` emits a parseable result object.
5. GitHub public repo MIT-licensed; CI green; tagged release builds six platform binaries.
6. Documented path to Homebrew tap after first release.
