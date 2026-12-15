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

- Rust stable 1.88 or newer ([rustup](https://rustup.rs/)) with `rustfmt` and `clippy`
- `make` (optional but recommended)
- For `make cross` only: [zig](https://ziglang.org/) and [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild)

```bash
# Clone your fork (or this repo directly if you have write access):
git clone https://github.com/<your-username>/ost-cli.git
cd ost-cli
make test
make build
./ost-cli --version
```

Useful targets (plain `cargo` equivalents shown for environments without `make`):

| Command | Without `make` | Purpose |
|---------|----------------|---------|
| `make test` | `cargo test` | Run unit tests |
| `make vet` | `cargo fmt --check && cargo clippy --all-targets -- -D warnings` | Formatting + lints |
| `make build` | `cargo build --release` | Build `ost-cli` for the host |
| `make cross` | see `Makefile` | Cross-compile release targets into `dist/` |

## Coding guidelines

The project's conventions — style, layout, dependencies, CLI flags, exit codes, TLS policy, and testing expectations — live in the [Conventions section of AGENTS.md](AGENTS.md#conventions) and apply to human and AI contributors alike. On top of those:

- Keep PRs **small and focused** on one concern.
- Document intentional breaking changes (flags, exit codes) clearly in the PR.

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

Security-sensitive reports (e.g. credential handling, TLS bugs that should not be public) — report privately via [GitHub's private vulnerability reporting](https://github.com/ajthom90/ost-cli/security/advisories/new) rather than filing a public issue with exploit detail.

## Releases

Releases are cut by maintainers via `v*` tags and GitHub Actions (GoReleaser). Contributors do not need Apple signing certificates.

macOS release artifacts are universal, signed, and notarized zips. Details for maintainers: [docs/macos-notarization-ci.md](docs/macos-notarization-ci.md).

## License

By contributing, you agree that your contributions are licensed under the same [MIT License](LICENSE) as the project.
