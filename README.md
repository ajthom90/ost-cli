# ost-cli

Command-line internet speed test client for [OpenSpeedTest](https://openspeedtest.com/) servers.

`ost-cli` measures **latency**, **download**, and **upload** against a self-hosted or local OpenSpeedTest instance and prints results in a style similar to classic `speedtest-cli` / Ookla CLI. HTTP and HTTPS are supported, including interactive warnings for self-signed certificates.

## Install

### From source (Rust 1.88+)

```bash
cargo install --locked --git https://github.com/ajthom90/ost-cli
```

### From GitHub Releases

Download the asset for your OS from the [Releases](https://github.com/ajthom90/ost-cli/releases) page, make it executable, and put it on your `PATH`.

| Platform | Asset |
|----------|--------|
| **macOS** 11+ (Apple Silicon + Intel) | `ost-cli_darwin_all.zip` |
| Linux amd64 / arm64 (static, any distro) | `ost-cli_linux_amd64.tar.gz` / `ost-cli_linux_arm64.tar.gz` |
| Linux armv7 (Raspberry Pi and routers on a 32-bit OS) | `ost-cli_linux_armv7.tar.gz` |
| FreeBSD 14+ amd64 (incl. current pfSense, OPNsense) | `ost-cli_freebsd_amd64.tar.gz` |
| Windows amd64 / arm64 | `ost-cli_windows_amd64.zip` / `ost-cli_windows_arm64.zip` |

#### macOS: signed & notarized

Official macOS release builds are a single **zip** containing a universal `ost-cli` binary:

- **Universal** — one binary for Apple Silicon and Intel
- **Signed** with Developer ID Application
- **Notarized** by Apple so Gatekeeper accepts downloads without “unidentified developer” workarounds

```bash
unzip ost-cli_darwin_all.zip
chmod +x ost-cli   # if needed
./ost-cli --version
```

If a browser still quarantines a file, you can clear it with:

```bash
xattr -dr com.apple.quarantine ./ost-cli
```

That should not be necessary for official release assets.

### Homebrew

```bash
brew install ajthom90/tap/ost-cli
```

Tap repo: [ajthom90/homebrew-tap](https://github.com/ajthom90/homebrew-tap). Formulae update automatically on each `v*` release (maintainers: set `HOMEBREW_TAP_GITHUB_TOKEN` — see [docs/homebrew-tap.md](docs/homebrew-tap.md)).

### Build locally

```bash
git clone https://github.com/ajthom90/ost-cli.git
cd ost-cli
make build
./ost-cli --version
```

Cross-compile all release targets:

```bash
make cross
```

Produces binaries under `dist/` for every release target: Windows and Linux (amd64 + arm64), Linux armv7, FreeBSD amd64, and macOS. Needs [zig](https://ziglang.org/) and [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild) plus the targets from `rustup target add` (see `Makefile`). The macOS targets build only on macOS; with Xcode CLT it also builds `ost-cli_darwin_universal`.

### Automated releases

Push a version tag (`v*`) to run GitHub Actions (GoReleaser with its Rust builder): multi-platform archives, with a **universal** macOS zip signed and notarized via Apple’s notary service.

Maintainer setup for Apple credentials: **[docs/macos-notarization-ci.md](docs/macos-notarization-ci.md)**.

## Usage

```bash
ost-cli --server <url> [flags]
```

`--server` / `-s` is **required**. There is no default public server.

### Examples

```bash
# Plain HTTP (e.g. OpenSpeedTest Docker on port 3000)
ost-cli -s http://192.168.0.103:3000

# Trusted HTTPS
ost-cli -s https://speedtest.example.com

# Self-signed HTTPS: skip verification
ost-cli -s https://192.168.0.103:3001 -k

# Self-signed: auto-accept after warning (scripts)
ost-cli -s https://192.168.0.103:3001 -y

# JSON for scripts
ost-cli -s http://192.168.0.103:3000 --json

# Shorter test, fewer streams
ost-cli -s http://192.168.0.103:3000 -d 5 -c 4
```

Example output:

```text
OpenSpeedTest CLI by ost-cli
Server: https://speedtest.example.com
     Latency:     0.99 ms   (0.21 ms jitter)

  Download:    928.40 Mbps (data used: 348.40 MB)
    Upload:    887.50 Mbps (data used: 335.54 MB)
```

With `--json`, the result is a single object on stdout:

```json
{
  "type": "result",
  "timestamp": "2026-12-15T20:10:45Z",
  "server": { "url": "https://speedtest.example.com", "scheme": "https" },
  "ping": { "latency_ms": 0.99, "jitter_ms": 0.21, "samples": 10 },
  "download": { "bandwidth_bps": 928409126.2, "bytes": 348403440, "elapsed_ms": 3002 },
  "upload": { "bandwidth_bps": 887505471.9, "bytes": 335544320, "elapsed_ms": 3024 },
  "client": { "version": "0.2.0", "os": "darwin", "arch": "arm64" }
}
```

`download` / `upload` are omitted when skipped or failed. Progress messages and errors go to stderr.

### Flags

| Flag | Description |
|------|-------------|
| `-s, --server` | OpenSpeedTest base URL (required) |
| `--json` | JSON result on stdout |
| `-k, --insecure` | Skip TLS certificate verification (prints a warning) |
| `-y, --yes` | Auto-accept TLS cert warnings without a prompt |
| `-c, --connections` | Parallel streams (default 6, max 32) |
| `-d, --duration` | Seconds per download/upload phase (default 15) |
| `--no-download` | Skip download test |
| `--no-upload` | Skip upload test |
| `-V, --version` | Print version |
| `-h, --help` | Help |

### TLS behavior

- **HTTP** — no TLS.
- **HTTPS with a valid certificate** — proceeds normally. Certificates are checked against the operating system’s trust store, so a private CA you have installed (Keychain, Windows certificate store, or system CA bundle) is trusted.
- **HTTPS with a bad/self-signed certificate**:
  - Interactive terminal: warning + `Accept this certificate and continue? [y/N]`
  - `-y`: accept after warning
  - `-k`: skip verification from the start (warning printed)
  - Non-interactive without `-y`/`-k`: exit code **3**

Verification is never persisted; accept only applies to that process.

### Exit codes

| Code | Meaning |
|------|---------|
| 0 | Success |
| 1 | Usage / invalid flags |
| 2 | Network / server error |
| 3 | TLS certificate refused |
| 4 | Partial failure |

## Small and vintage systems (ost-cli lite)

`lite/ost-lite.c` is ost-cli in one portable C file, for machines the Rust
build can't reach. It has the same flags, output, JSON and exit codes, but:

- **Plain HTTP only.** There is no TLS, so use the server's HTTP address
  (OpenSpeedTest serves HTTP on port 3000: `-s http://host:3000`). HTTPS URLs
  are refused with a message saying so.
- **One process, no threads.** A single `select()` loop drives every
  connection. It uses no stdio and no floating point.
- **Uploads count bytes the server has acknowledged.** A 1 MiB upload can
  take minutes on a slow link, so the lite build doesn't wait for whole
  uploads to finish. Uploads the server rejects (4xx/5xx) don't count.

Build it on any POSIX system (Linux, macOS, the BSDs) with `make lite`, which
writes `ost-cli-lite`.

### Nugget Linux (Macintosh Plus)

[Nugget Linux](https://github.com/ActionRetro/nugget-linux) runs on a stock
Macintosh Plus, SE or Classic: a 68000 with no MMU, under uClinux. ost-cli
lite builds for it with Nugget's own toolchain:

1. Build Nugget's toolchain and C library (its README, "Building", step 1,
   then `docker/build-uclibc.sh`).
2. Run `make nugget VERSION=0.2.0`. It writes `dist/nugget/ost-cli`, a 78 KB
   bFLT binary that needs about 19 KB of RAM while running.
3. Get it onto the Mac. With Nugget's networking set, serve the folder
   (`python3 -m http.server 8000 -d dist/nugget`) and run this in Nugget's
   shell:

   ```sh
   wget -O /tmp/ost-cli http://YOUR-COMPUTER:8000/ost-cli
   chmod +x /tmp/ost-cli
   /tmp/ost-cli -s http://192.168.0.103:3000 -d 10
   ```

The Nugget build defaults to one connection (`-c`) and expects results in
KB/s, not Mbps.

## How it works

OpenSpeedTest serves static endpoints:

- `GET /downloading` — download payload  
- `POST /upload` — accepts upload body  

`ost-cli` opens multiple concurrent connections (default 6, matching the browser client), measures throughput, and reports decimal **Mbps**.

- **Latency** is the mean time to response headers over 10 requests on a reused connection; **jitter** is the mean difference between successive samples. These requests (and the initial connectivity check) ask for a single byte of `/downloading`, so the test starts immediately.
- **Download / upload** each run for `--duration` seconds; transfers stop at the deadline.
- **Ctrl+C** stops the test and prints what was measured so far (exit code 4 if a phase completed); press it again to quit immediately.

## Development

```bash
make test    # cargo test
make vet     # cargo fmt --check + cargo clippy
make build   # release binary at ./ost-cli
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for setup, coding guidelines, and how to open issues/PRs. AI assistants should follow [AGENTS.md](AGENTS.md).

## License

[MIT](LICENSE) © 2026 Andrew J. Thom

Not affiliated with OpenSpeedTest™. OpenSpeedTest is a trademark of its respective owners.
