# ost-cli

Command-line internet speed test client for [OpenSpeedTest](https://openspeedtest.com/) servers.

`ost-cli` measures **latency**, **download**, and **upload** against a self-hosted or local OpenSpeedTest instance and prints results in a style similar to classic `speedtest-cli` / Ookla CLI. HTTP and HTTPS are supported, including interactive warnings for self-signed certificates.

## Install

### From source (Go 1.22+)

```bash
go install github.com/ajthom90/ost-cli/cmd/ost-cli@latest
```

### From GitHub Releases

Download the binary for your OS/architecture from the [Releases](https://github.com/ajthom90/ost-cli/releases) page, make it executable, and put it on your `PATH`.

### Homebrew (after first release)

A personal tap is planned right after the first tagged release:

```bash
brew install ajthom90/tap/ost-cli
```

(Not available until the tap is published.)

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

Produces binaries under `dist/` for Windows, macOS, and Linux (amd64 + arm64), plus `ost-cli_darwin_universal` (arm64+amd64 via `lipo`) when Xcode CLT is available.

### Automated releases (including macOS notarization)

Push a version tag (`v*`) to trigger GitHub Actions: multi-platform builds via GoReleaser, a **universal** signed/notarized macOS archive, and an optional stapled universal DMG.

See **[docs/macos-notarization-ci.md](docs/macos-notarization-ci.md)** for the Apple secrets to add once.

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
- **HTTPS with a valid certificate** — proceeds normally.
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

## How it works

OpenSpeedTest serves static endpoints:

- `GET /downloading` — download payload  
- `POST /upload` — accepts upload body  

`ost-cli` opens multiple concurrent connections (default 6, matching the browser client), measures throughput, and reports decimal **Mbps**.

## Development

```bash
make test
make vet
make build
```

## License

[MIT](LICENSE) © 2026 Andrew J. Thom

Not affiliated with OpenSpeedTest™. OpenSpeedTest is a trademark of its respective owners.
