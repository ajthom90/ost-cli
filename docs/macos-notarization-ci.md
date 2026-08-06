# macOS signing & notarization in CI

GitHub Actions can ship **signed + notarized** macOS binaries on every `v*` tag.

## How it works

| Job | Runner | What it produces |
|-----|--------|------------------|
| `release` | `ubuntu-latest` | Linux/Windows archives + **one universal macOS binary** (`ost-cli_darwin_all.tar.gz`, arm64+amd64 via GoReleaser `universal_binaries`); Darwin signed & notarized with [quill](https://github.com/anchore/quill) |
| `macos-dmg` | `macos-latest` | One stapled **universal** DMG (`ost-cli_darwin_universal.dmg`); attached to the same GitHub Release |

Without the secrets below, `release` still builds all platforms but **skips** notarization. The DMG job is skipped if `MACOS_SIGN_P12` is empty.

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
| `KEYCHAIN_PASSWORD` | Optional random string for the CI keychain (DMG job); if omitted, CI generates one |

CLI alternative:

```bash
# After you have the files and values locally:
gh secret set MACOS_SIGN_P12 < Certificates.p12.b64
gh secret set MACOS_SIGN_PASSWORD
gh secret set MACOS_NOTARY_KEY < AuthKey.p8.b64
gh secret set MACOS_NOTARY_KEY_ID
gh secret set MACOS_NOTARY_ISSUER_ID
gh secret set KEYCHAIN_PASSWORD  # optional
```

## Trigger a release

```bash
git tag v0.1.0
git push origin v0.1.0
```

Watch **Actions** → **Release**. When both jobs finish, the GitHub Release will include:

- `ost-cli_darwin_all.tar.gz` — universal binary (Apple Silicon + Intel), signed + notarized
- `ost-cli_darwin_universal.dmg` — same binary in a stapled DMG (best Gatekeeper UX)
- `ost-cli_linux_*`, `ost-cli_windows_*`
- `SHA256SUMS`

macOS users only need **one** download; `lipo`/`universal_binaries` embeds both architectures.

## Local dry-run (optional)

With the same env vars exported:

```bash
export MACOS_SIGN_P12="$(base64 -i Certificates.p12)"
export MACOS_SIGN_PASSWORD='...'
export MACOS_NOTARY_KEY="$(base64 -i AuthKey_XXX.p8)"
export MACOS_NOTARY_KEY_ID='...'
export MACOS_NOTARY_ISSUER_ID='...'

goreleaser release --snapshot --clean
```

## Troubleshooting

| Issue | Fix |
|-------|-----|
| Notarization skipped | `MACOS_SIGN_P12` secret missing or empty |
| `security import` fails | Wrong `MACOS_SIGN_PASSWORD` or corrupt base64 |
| Notary auth failed | Wrong Key ID / Issuer ID / `.p8` contents |
| DMG job skipped | Secret not available to workflow (check repo secrets, not environment-only) |
| Identity not found on macOS job | Identity string in workflow must match cert exactly: `Developer ID Application: Andrew Thom (LL334G7KP2)` |

## Security notes

- Never commit `.p12`, `.p8`, or passwords.
- Prefer App Store Connect API keys over Apple ID + app-specific passwords in CI.
- Rotate the API key if it leaks; re-export `.p12` if the cert is revoked.
