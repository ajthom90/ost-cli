# Agent guide — ost-cli

Instructions for AI coding agents and automated assistants working in this repository.

## Project overview

**ost-cli** is a Rust command-line client that runs latency, download, and upload tests against [OpenSpeedTest](https://openspeedtest.com/) servers (self-hosted / LAN). Output resembles classic speedtest-cli; optional `--json` for scripting.

| Item | Value |
|------|--------|
| Crate | `ost-cli` (`Cargo.toml`, edition 2024) |
| Binary | `ost-cli` (`src/main.rs`) |
| License | MIT |
| Rust | stable, 1.88+ (`rust-version` in `Cargo.toml`) |
| Networking | `ureq` (blocking) + `rustls`/ring with the OS platform verifier; one thread per stream |

## Layout

```text
src/main.rs           # clap flags, exit codes, TLS policy wiring, Ctrl-C
src/ost/              # URL parse, ping, download, upload, run orchestration
src/tlsutil.rs        # cert probe, warning text, accept prompt, crypto provider
src/output.rs         # human + JSON formatters
.github/workflows/    # CI + release (GoReleaser)
docs/                 # design, plans, notarization CI notes
```

## Commands

```bash
make test      # cargo test
make vet       # cargo fmt --check + cargo clippy -D warnings
make build     # release binary copied to ./ost-cli (VERSION=x.y.z sets --version)
make cross     # cargo-zigbuild for all release targets into dist/ (+ universal on macOS)
make clean
```

Prefer `make test` and `make vet` before claiming work is done. Do not commit `target/`, `dist/`, `ost-cli` binaries, or credentials.

## Conventions

- **Keep changes focused.** Match existing style; avoid drive-by refactors and unrelated files.
- **TDD when adding behavior.** Unit tests live in `#[cfg(test)] mod tests` beside the code; `src/ost/testserver.rs` is an in-process HTTP/HTTPS stand-in for OpenSpeedTest.
- **No new deps** unless necessary; prefer std. Current deps: `ureq`, `rustls` (ring), `rustls-platform-verifier`, `clap`, `ctrlc`, `x509-parser`, `time`, `serde`/`serde_json`; dev: `rcgen`.
- **Crypto provider:** ring, passed explicitly (`tlsutil::crypto_provider()`); do not switch to aws-lc-rs without checking cross builds.
- **Version:** baked in from the `OST_CLI_VERSION` env var at build time (default `dev`); `Cargo.toml` `version` is not used.
- **CLI flags:** required `--server` / `-s`; human output default; `--json` on stdout, diagnostics on stderr.
- **Exit codes:** 0 ok, 1 usage, 2 network, 3 TLS refused, 4 partial failure — keep stable.
- **TLS:** verify by default; interactive prompt on failure; `-k` / `-y` for automation; never persist trust stores unless explicitly designed.
- **Throughput:** raw Mbps = bytes×8 / seconds / 1e6 (no overhead compensation unless a feature requests it).
- **OpenSpeedTest endpoints:** `GET …/downloading`, `POST …/upload` relative to server base URL; multi-stream default 6 connections.
- **Probes:** the connectivity check and ping samples send `Range: bytes=0-0` (the payload is ~30 MB); ping is time-to-headers on a reused connection, with DNS cached per client. Only the download phase fetches the full payload.

## Releases

- Tags `v*` trigger GoReleaser's Rust builder via cargo-zigbuild on a macOS runner (see `.github/workflows/release.yml`, `.goreleaser.yaml`). Targets: Linux amd64/arm64/armv7 (static musl), Windows amd64/arm64, FreeBSD amd64, macOS universal (minimum 11.0 via `MACOSX_DEPLOYMENT_TARGET`).
- macOS: universal binary (arm64+amd64), signed + notarized, shipped as `ost-cli_darwin_all.zip`.
- Apple signing/notary secrets live only in GitHub Actions secrets — never commit `.p12`, `.p8`, or passwords.
- Team ID in source/docs is public and OK; private keys are not.
- Maintainer notes: [docs/macos-notarization-ci.md](docs/macos-notarization-ci.md).
- Homebrew: personal tap [ajthom90/homebrew-tap](https://github.com/ajthom90/homebrew-tap); GoReleaser updates `Formula/ost-cli.rb` when `HOMEBREW_TAP_GITHUB_TOKEN` is set. See [docs/homebrew-tap.md](docs/homebrew-tap.md).

## Do not

- Commit secrets, certs, or API keys.
- Add homebrew-core submission or DMG packaging unless requested (macOS zip only).
- Depend on a default public OpenSpeedTest.com server (`--server` stays required).
- Expand scope into packet loss, ISP lookup, or speedtest.net result URLs without a clear request.
- Force-push or rewrite published release tags without human approval.

## Human process

- Contributions: [CONTRIBUTING.md](CONTRIBUTING.md)
- Issues / PRs: use the GitHub templates under `.github/`
- Design: `docs/superpowers/specs/2026-08-06-ost-cli-design.md` (keep it in step when behavior or architecture changes)

## Verification checklist

Before finishing a task:

1. `make test` and `make vet` pass.
2. `make build` succeeds.
3. Manual smoke (if network allows): HTTP and/or HTTPS against a real OST server.
4. Update README/CONTRIBUTING only when user-facing behavior or process changes.
