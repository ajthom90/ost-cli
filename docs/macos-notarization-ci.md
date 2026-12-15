# macOS signing & notarization in CI

GitHub Actions can ship a **signed + notarized** universal macOS zip on every `v*` tag.

## How it works

| Job | Runner | What it produces |
|-----|--------|------------------|
| `release` | `macos-latest` | Rust builds via cargo-zigbuild (the Apple targets link the macOS SDK's Security framework); Linux/Windows archives + **one universal macOS zip** (`ost-cli_darwin_all.zip`, arm64+amd64 via GoReleaser `universal_binaries`); Darwin signed & notarized with [quill](https://github.com/anchore/quill) |

Without the secrets below, `release` still builds all platforms but **skips** notarization.

macOS is shipped as a **zip** (not a DMG): better fit for a CLI — unzip and run.

## One-time: export secrets

### 1. Export Developer ID certificate as `.p12`

On your Mac (where the cert already lives in Keychain):

1. Open **Keychain Access** → **login** → **My Certificates**
2. Find **Developer ID Application: Andrew Thom (LL334G7KP2)**
3. Expand it, select the cert **and** private key
4. Right-click → **Export 2 items…** → save as `Certificates.p12`
5. Set a strong export password (this becomes `MACOS_SIGN_PASSWORD`)

Base64-encode for GitHub:

```bash
# macOS
base64 -i Certificates.p12 -o Certificates.p12.b64
# or
base64 -i Certificates.p12 | pbcopy
```

### 2. Create an App Store Connect API key

1. Open [App Store Connect → Users and Access → Integrations → App Store Connect API](https://appstoreconnect.apple.com/access/integrations/api)
2. **Team Keys** → **Generate** (or use an existing key with **Developer** or **Admin** access)
3. Download the `.p8` file once (e.g. `AuthKey_XXXXXXXXXX.p8`)
4. Note:
   - **Key ID** → `MACOS_NOTARY_KEY_ID` (also in the filename)
   - **Issuer ID** (UUID at the top of the keys page) → `MACOS_NOTARY_ISSUER_ID`

Base64 the key:

```bash
base64 -i AuthKey_XXXXXXXXXX.p8 | pbcopy
```

### 3. Add GitHub repository secrets

Repo → **Settings** → **Secrets and variables** → **Actions** → **New repository secret**:

| Secret name | Value |
|-------------|--------|
| `MACOS_SIGN_P12` | Base64 of `Certificates.p12` |
| `MACOS_SIGN_PASSWORD` | Password you set when exporting the `.p12` |
| `MACOS_NOTARY_KEY` | Base64 of the `.p8` file |
| `MACOS_NOTARY_KEY_ID` | Key ID (e.g. `ABC123DEFG`) |
| `MACOS_NOTARY_ISSUER_ID` | Issuer UUID |

CLI alternative:

```bash
gh secret set MACOS_SIGN_P12 < Certificates.p12.b64
gh secret set MACOS_SIGN_PASSWORD
gh secret set MACOS_NOTARY_KEY < AuthKey.p8.b64
gh secret set MACOS_NOTARY_KEY_ID
gh secret set MACOS_NOTARY_ISSUER_ID
```

## Trigger a release

```bash
git tag vX.Y.Z
git push origin vX.Y.Z
```

Watch **Actions** → **Release**. When finished, the GitHub Release will include:

- `ost-cli_darwin_all.zip` — universal binary (Apple Silicon + Intel), signed + notarized
- `ost-cli_linux_*`, `ost-cli_windows_*`
- `SHA256SUMS`

macOS users only need **one** download; unzip and run `ost-cli`.

## Local dry-run (optional)

Needs macOS with Xcode CLT, Rust (`rustup`), [zig](https://ziglang.org/), [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild) and GoReleaser (`brew install rustup zig cargo-zigbuild goreleaser`). Without signing secrets, `goreleaser release --snapshot --clean --skip=publish,notarize --parallelism 1` builds every archive into `dist/`.

To exercise signing and notarization too, export the same env vars:

```bash
export MACOS_SIGN_P12="$(base64 -i Certificates.p12)"
export MACOS_SIGN_PASSWORD='...'
export MACOS_NOTARY_KEY="$(base64 -i AuthKey_XXX.p8)"
export MACOS_NOTARY_KEY_ID='...'
export MACOS_NOTARY_ISSUER_ID='...'

goreleaser release --snapshot --clean --skip=publish --parallelism 1
```

## Troubleshooting

| Issue | Fix |
|-------|-----|
| Notarization skipped | `MACOS_SIGN_P12` secret missing or empty |
| `security import` fails | Wrong `MACOS_SIGN_PASSWORD` or corrupt base64 |
| Notary auth failed | Wrong Key ID / Issuer ID / `.p8` contents |
| Identity not found | Identity must match cert: `Developer ID Application: Andrew Thom (LL334G7KP2)` |

## Security notes

- Never commit `.p12`, `.p8`, or passwords.
- Prefer App Store Connect API keys over Apple ID + app-specific passwords in CI.
- Rotate the API key if it leaks; re-export `.p12` if the cert is revoked.
