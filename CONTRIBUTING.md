# Contributing to ost-cli

Thanks for your interest in improving ost-cli. This document covers how to propose changes and what we expect in pull requests.

## Code of conduct

Be respectful and constructive. Harassment or bad-faith behavior is not welcome.

## How to contribute

1. **Search existing [issues](https://github.com/ajthom90/ost-cli/issues)** and PRs before opening a new one.
2. For larger changes, **open an issue first** to discuss approach.
3. Fork the repo (or use a branch if you have write access).
4. Create a focused branch: `fix/…`, `feat/…`, or `docs/…`.
5. Make your changes with tests where behavior changes.
6. Open a pull request using the PR template.

## Development setup

Requirements:

- Go 1.22 or newer
- `make` (optional but recommended)

```bash
git clone https://github.com/ajthom90/ost-cli.git
cd ost-cli
make test
make build
./ost-cli --version
```

Useful targets:

| Command | Purpose |
|---------|---------|
| `make test` | Run unit tests |
| `make vet` | Run `go vet` |
| `make build` | Build `ost-cli` for the host |
| `make cross` | Cross-compile release targets into `dist/` |

## Coding guidelines

- Keep PRs **small and focused** on one concern.
- Match existing Go style and package layout (`cmd/`, `internal/…`).
- Prefer the standard library; justify new dependencies in the PR.
- Preserve CLI exit codes and flag names unless the PR intentionally changes them (document breaking changes clearly).
- Add or update tests for bug fixes and new behavior.
- Do not commit binaries, `dist/`, certificates, or secrets.

AI-assisted contributors should follow [AGENTS.md](AGENTS.md).

## Testing

Before submitting:

```bash
make test
make vet
make build
```

If you change network/TLS behavior, test against an OpenSpeedTest server when you can:

```bash
./ost-cli -s http://<host>:3000 -d 3
./ost-cli -s https://<host> -d 3
# self-signed:
./ost-cli -s https://<host>:3001 -k -d 3
```

## Pull requests

- Fill out the PR template.
- Link related issues (`Fixes #123`).
- Describe *what* changed and *why*.
- Note any follow-ups or known limitations.
- Ensure CI is green.

Maintainers may ask for changes, squash commits, or request splits of large PRs.

## Issues

Use the issue templates:

- **Bug report** — unexpected behavior with repro steps
- **Feature request** — new capability or improvement

Security-sensitive reports (e.g. credential handling, TLS bugs that should not be public) — contact the maintainer privately if possible rather than filing a public issue with exploit detail.

## Releases

Releases are cut by maintainers via `v*` tags and GitHub Actions (GoReleaser). Contributors do not need Apple signing certificates.

macOS release artifacts are universal, signed, and notarized zips. Details for maintainers: [docs/macos-notarization-ci.md](docs/macos-notarization-ci.md).

## License

By contributing, you agree that your contributions are licensed under the same [MIT License](LICENSE) as the project.
