# ost-cli Design

**Date:** 2026-08-06  
**Status:** Implemented (Go, 2026-08); rewritten in Rust 2026-12 with the same CLI, output and exit codes  
**Repo:** https://github.com/ajthom90/ost-cli  
**License:** MIT  

## Summary

`ost-cli` is a Rust command-line client that runs download, upload, and latency tests against a self-hosted [OpenSpeedTest](https://openspeedtest.com/) server. It produces human-readable output similar to classic `speedtest-cli` / Ookla CLI, plus optional JSON. It supports HTTP and HTTPS, with explicit handling and warnings for untrusted TLS certificates.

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

**Rust + blocking HTTP (`ureq`)**, multi-stream client mirroring OpenSpeedTest’s browser behavior (parallel GET `/downloading`, parallel POST `/upload`, multi-sample ping), one OS thread per stream. TLS via `rustls` (ring) with the OS certificate verifier. Prefer few dependencies; Linux binaries are static (musl).

The project was first written in Go (stdlib `net/http`) and ported to Rust in 2026-12; behavior is intentionally the same except where noted under [Runtime behavior](#runtime-behavior).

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
| Ping | GET | `/downloading` + cache-bust query, `Range: bytes=0-0` | RTT samples (time to response headers) |
| Download | GET | `/downloading?r=<random>` | Concurrent streams; discard body |
| Upload | POST | `/upload?r=<random>` | `Content-Type: application/octet-stream`; reusable buffer |

Compatible with OpenSpeedTest static hosting and official Docker (`HTTP :3000`, `HTTPS :3001`).

### Sequence

1. Normalize and validate base URL.
2. HTTPS: TLS handshake / probe; apply TLS policy on failure.
3. Connectivity check (`GET /downloading`, `Range: bytes=0-0`); fail fast with clear error.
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
- Ctrl+C / SIGTERM stops the run and reports what was measured (exit 4 if a phase completed); a second Ctrl+C exits immediately (130).
  Blocking network calls are run on threads that are abandoned on cancel, so a stalled server cannot delay the exit; connectivity check and ping requests also time out after 10 s.
- Dual-stack hosts: the IPv6 and IPv4 addresses are raced once per run (250 ms head start for the resolver's first choice) and the family that connects is used first.
- Dial timeout ~10s; phase duration + 5s grace bounds each in-flight request.
- Download reads stop at the phase deadline (the Go version kept reading in-flight bodies, overrunning by up to the grace period).
- Connectivity check and ping fetch one byte (`Range: bytes=0-0`) instead of the ~30 MB payload; servers that ignore `Range` still work. DNS is resolved once per run so ping samples exclude name resolution.
- HTTP/1.1 only (one connection per stream).

## TLS policy

- **Default:** OS certificate verification (`rustls-platform-verifier`: Keychain on macOS, CryptoAPI on Windows, system roots on Linux).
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
src/main.rs           # clap flags, exit codes, TLS policy wiring, Ctrl-C
src/ost/              # URL, ping, download, upload, run orchestration, result types
src/tlsutil.rs        # cert probe, warning text, prompt, crypto provider
src/output.rs         # human + JSON formatters
docs/superpowers/     # design history
.github/workflows/    # ci.yml, release.yml
LICENSE               # MIT
README.md
Makefile              # build, test, lint, cross-compile helpers
Cargo.toml, Cargo.lock
```

## Build & release

- Crate: `ost-cli` (`Cargo.toml`); version baked in from `OST_CLI_VERSION` at build time (default `dev`)
- Cross-compiled with `cargo-zigbuild` via GoReleaser's Rust builder on a macOS runner
- Release assets:

| Platform | Rust target(s) | Asset |
|----------|----------------|-------|
| macOS (universal, signed + notarized, min 11.0) | `aarch64-apple-darwin` + `x86_64-apple-darwin` | `ost-cli_darwin_all.zip` |
| Linux amd64 / arm64 (static) | `x86_64-unknown-linux-musl` / `aarch64-unknown-linux-musl` | `ost-cli_linux_amd64.tar.gz` / `ost-cli_linux_arm64.tar.gz` |
| Windows amd64 / arm64 | `x86_64-pc-windows-gnu` / `aarch64-pc-windows-gnullvm` | `ost-cli_windows_amd64.zip` / `ost-cli_windows_arm64.zip` |
| Linux armv7 (static) | `armv7-unknown-linux-musleabihf` | `ost-cli_linux_armv7.tar.gz` |
| FreeBSD amd64 | `x86_64-unknown-freebsd` | `ost-cli_freebsd_amd64.tar.gz` |

- **CI:** `cargo fmt --check`, `clippy -D warnings`, `cargo test` on Linux/macOS/Windows; GoReleaser snapshot build.
- **Release:** tag `v*` → GitHub Release with the archives + `SHA256SUMS`; Homebrew tap formula updated.

### Install

```bash
brew install ajthom90/tap/ost-cli
# or: cargo install --locked --git https://github.com/ajthom90/ost-cli
# or download the matching asset from GitHub Releases
```

## Distribution & Homebrew

**v1 deliverable:** GitHub Releases + `go install` only (now `cargo install`).

**Immediately after first tagged release (same project plan, not blocking CLI completeness):**

1. Create public tap repo `ajthom90/homebrew-tap` (or equivalent).
2. Wire GoReleaser `brews` to publish/update the formula on each `v*` tag.
3. Document: `brew install ajthom90/tap/ost-cli`.

**Out of scope:** submitting to homebrew-core until the project has stable releases and meaningful usage.

## Testing strategy

- Unit tests: URL normalization, Mbps math, jitter, JSON shape, flag validation.
- Protocol and TLS tests against an in-process HTTP/HTTPS stand-in server (`src/ost/testserver.rs`, self-signed certs via `rcgen`).
- Integration (manual / optional CI if network allows): three servers above — trusted HTTPS, self-signed (`-k`/`-y`/refuse), HTTP.
- Cross-compile smoke: all eight Rust targets produce binaries (`make cross`, GoReleaser snapshot in CI).

## Open decisions resolved

| Topic | Decision |
|-------|----------|
| Language | Go (v0.1.x); Rust from 2026-12 |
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
