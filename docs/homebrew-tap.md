# Homebrew tap

Users install with:

```bash
brew install ajthom90/tap/ost-cli
```

## Pieces

| Piece | Role |
|-------|------|
| [ajthom90/homebrew-tap](https://github.com/ajthom90/homebrew-tap) | Public tap; `Formula/ost-cli.rb` |
| GoReleaser `brews:` in `.goreleaser.yaml` | Regenerates the formula on each `v*` tag and pushes to the tap |
| Secret `HOMEBREW_TAP_GITHUB_TOKEN` | PAT so CI can push to `homebrew-tap` (default `GITHUB_TOKEN` only covers `ost-cli`) |

## One-time: create a PAT for the tap

1. GitHub → **Settings** → **Developer settings** → **Personal access tokens**
2. Prefer a **fine-grained** token:
   - Resource owner: `ajthom90`
   - Repository access: **Only select** → `homebrew-tap`
   - Permissions: **Contents: Read and write**
3. Copy the token once
4. In **ost-cli** repo → **Settings** → **Secrets and variables** → **Actions**:

```bash
gh secret set HOMEBREW_TAP_GITHUB_TOKEN -R ajthom90/ost-cli
# paste the PAT when prompted
```

Without this secret, releases still publish GitHub assets; the Homebrew formula may fail to update (check the Release workflow log).

## Manual install test

```bash
brew uninstall ost-cli 2>/dev/null || true
brew untap ajthom90/tap 2>/dev/null || true
brew install ajthom90/tap/ost-cli
ost-cli --version
```

## Manual formula bump (if CI cannot push)

Edit `Formula/ost-cli.rb` in `homebrew-tap`: update `version`, `url`, and `sha256` from the release’s `SHA256SUMS`, then commit and push to `main`.

## Not homebrew-core

This is a **personal tap**, not official `brew install ost-cli` from homebrew-core. Core submission needs more usage and a separate process; keep the tap for now.
