# Agent guide — ost-cli

Instructions for AI coding agents and automated assistants working in this repository.

## Project overview

**ost-cli** is a Go command-line client that runs latency, download, and upload tests against [OpenSpeedTest](https://openspeedtest.com/) servers (self-hosted / LAN). Output resembles classic speedtest-cli; optional `--json` for scripting.

| Item | Value |
|------|--------|
| Module | `github.com/ajthom90/ost-cli` |
| Binary | `ost-cli` (`cmd/ost-cli`) |
| License | MIT |
| Go | 1.25+ (see `go.mod`) |
| Networking | stdlib `net/http`; multi-stream OST protocol |

## Layout

```text
cmd/ost-cli/          # main, flags, exit codes, TLS policy wiring
internal/ost/         # URL parse, ping, download, upload, Run orchestration
internal/tlsutil/     # cert failures, insecure client, accept prompt
internal/output/      # human + JSON formatters
.github/workflows/    # CI + release (GoReleaser)
docs/                 # design, plans, notarization CI notes
```

## Commands

```bash
make test      # go test ./...
make vet       # go vet ./...
make build     # local ost-cli binary
make cross     # multi-OS/arch into dist/ (+ universal on macOS with lipo)
make clean
```

Prefer `make test` and `make vet` before claiming work is done. Do not commit `dist/`, `ost-cli` binaries, or credentials.

## Conventions

- **Keep changes focused.** Match existing style; avoid drive-by refactors and unrelated files.
- **TDD when adding behavior.** Prefer tests next to packages (`internal/foo/foo_test.go`).
- **No new deps** unless necessary; prefer stdlib. Current non-stdlib: `golang.org/x/term`.
- **CLI flags:** required `--server` / `-s`; human output default; `--json` on stdout, diagnostics on stderr.
- **Exit codes:** 0 ok, 1 usage, 2 network, 3 TLS refused, 4 partial failure — keep stable.
- **TLS:** verify by default; interactive prompt on failure; `-k` / `-y` for automation; never persist trust stores unless explicitly designed.
- **Throughput:** raw Mbps = bytes×8 / seconds / 1e6 (no overhead compensation unless a feature requests it).
- **OpenSpeedTest endpoints:** `GET …/downloading`, `POST …/upload` relative to server base URL; multi-stream default 6 connections.

## Releases

- Tags `v*` trigger GoReleaser (see `.github/workflows/release.yml`, `.goreleaser.yaml`).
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
- Design history: `docs/superpowers/` (reference only; do not invent conflicting architecture without updating docs if behavior changes)

## Verification checklist

Before finishing a task:

1. `make test` and `make vet` pass.
2. `make build` succeeds.
3. Manual smoke (if network allows): HTTP and/or HTTPS against a real OST server.
4. Update README/CONTRIBUTING only when user-facing behavior or process changes.
