---
name: peno-release
description: 'Cut, recover and verify Peno desktop releases (macOS arm64/x64 built and notarized locally, Windows x64 and Linux x64 built in CI) and independent Android releases. Use when releasing, retagging, verifying, or preparing a Peno release.'
---

# Peno release

Peno publishes desktop and Android releases independently:

- **Desktop** (`vX.Y.Z` tag): `.github/workflows/release.yml` creates a draft and builds Windows x64 and Linux x64 assets in CI. macOS arm64 and x64 are built, signed, notarized and uploaded locally with `scripts/release-macos-local`. Then `publish_only=true` signs the desktop NSH update manifest, publishes the Release and verifies every asset.
- **Android** (`android-vX.Y.Z` tag): `.github/workflows/android-release.yml` builds the release-keystore-signed APK, publishes its own GitHub Release with the signed mobile update manifest, and refreshes the rolling `android-latest` update feed.

Neither waits for the other. iOS TestFlight/App Store releases use the separate `ios-testflight-release` skill.

## Platforms and artifacts

Desktop release (`vX.Y.Z`):

- macOS arm64: `Peno-<version>-macos-aarch64.zip` (clean zip, used for download and update)
- macOS x64: `Peno-<version>-macos-x86_64.zip` (clean zip, used for download and update)
- Windows x64: `Peno-<version>-windows-x86_64.zip` (updater archive with `Peno.exe` and `peno-daemon.exe`)
- Linux x64: `Peno-<version>-linux-x86_64.tar.gz` (updater archive with the GTK 4 runner and `peno-daemon`)
- Desktop update feed: `latest.json`, `latest.json.sig`, `SHA256SUMS` (id `app.peno.desktop`, platforms `macos-aarch64`, `macos-x86_64`, `windows-x86_64`, `linux-x86_64`)

Android release (`android-vX.Y.Z`):

- APK: `peno-mobile-<version>-android.apk`
- Mobile update feed: `latest.json`, `latest.json.sig`, `SHA256SUMS` (id `app.peno.mobile`, platform `android`)
- Rolling feed release: `android-latest` (prerelease, not GitHub "Latest"), holding the current `latest.json` / `latest.json.sig`. `apps/mobile/nsh.json` `updater.url` points at `https://github.com/peno-app/peno/releases/download/android-latest/latest.json`.

Both manifests are signed with the same `NSH_UPDATE_KEY`; its public half is in `apps/desktop/nsh.json` and `apps/mobile/nsh.json`.

## Before tagging

- Confirm the target commit is on `main` and CI is green.
- Never commit, print, or paste secret values. Use repository Secrets only: `NSH_UPDATE_KEY`, `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEY_ALIAS`, `ANDROID_KEYSTORE_PASSWORD`.
- For macOS local builds export a Developer ID Application identity and check `asc auth doctor`:
  `export PENO_MACOS_SIGN="Developer ID Application: <Name> (<TEAM_ID>)"`
  Ensure the x64 Rust target is installed for cross-building on Apple Silicon: `rustup target add x86_64-apple-darwin`.
- Use a new tag for a new release. Android tags use `android-vX.Y.Z` with a version higher than the latest published Android build. Do not rotate the Android keystore without explicit approval.
- See `docs/development.md` for setup.

## Normal desktop release

1. Push tag `vX.Y.Z` from the commit to release (`git push origin vX.Y.Z`). This opens the draft and runs the Windows and Linux jobs:

```sh
gh run list --workflow Release --limit 1
gh run watch <run-id> --exit-status --interval 30
```

Wait for Windows and Linux to upload their assets to the draft. Do not wait for macOS CI; there is no macOS CI job.

2. Build, notarize and upload both macOS architectures locally from the tagged checkout:

```sh
export PENO_MACOS_SIGN="Developer ID Application: <Name> (<TEAM_ID>)"
scripts/release-macos-local vX.Y.Z --upload-only
```

This runs `scripts/package-macos-release ... arm64 --notarize` and `... x64 --notarize`, signs with the Developer ID identity, submits through `asc notarization submit --wait`, staples/validates each `.app`, and uploads both macOS zips to the draft. The zips are written with `ditto --norsrc` (no AppleDouble `._` entries) so the updater's zip extraction keeps the code signature and notarization ticket valid.

3. Publish and verify the desktop draft (or pass `--key <path-to-ignored-update-secret>` to `release-macos-local` instead of step 3, which calls `publish-release` directly):

```sh
gh workflow run release.yml --ref vX.Y.Z -f publish_only=true
scripts/verify-release vX.Y.Z
```

`verify-release` needs `gh`, `python3`, and `node`. It checks all macOS/Windows/Linux archives, checksums, desktop manifest signature against `apps/desktop/nsh.json`, and updater config inside the packaged apps. macOS zip checks also reject AppleDouble entries and verify codesign on macOS.

## Normal Android release

1. Push tag `android-vX.Y.Z` from the commit to release (or run `gh workflow run android-release.yml --ref android-vX.Y.Z`).
2. Watch the run and verify:

```sh
gh run list --workflow "Android Release" --limit 1
gh run watch <run-id> --exit-status --interval 30
scripts/verify-android-release android-vX.Y.Z
```

`verify-android-release` needs `gh`, `python3`, and `node`. It checks the APK signer certificate against `scripts/apk-release-cert.sha256` using `apksigner` from `PATH`, `ANDROID_HOME` / `ANDROID_SDK_ROOT`, or `~/Library/Android/sdk`, verifies checksums and the mobile manifest signature against `apps/mobile/nsh.json`, and checks that `android-latest` carries the same manifest and signature. Pass `--apk-cert-sha256 <fingerprint>` to compare against a different expected certificate.

Note: APKs released before in-app updates were added have no updater config; those users need one manual install of an updater-enabled build.

## Recovery

### Desktop Windows/Linux CI

- Fix the cause, commit, push, and rerun the failed job without moving the tag:

```sh
gh run rerun <run-id> --failed
```

- Assets already uploaded to the draft can be republished without rebuilding:

```sh
gh workflow run release.yml --ref vX.Y.Z -f publish_only=true
```

- `publish_only=true` skips the Windows/Linux build jobs and runs only `prepare` and `publish` against the existing draft.

### Desktop macOS local

- If `PENO_MACOS_SIGN` is unset, ad hoc signing is used; that cannot be notarized, so `--notarize` fails. Export the Developer ID Application identity.
- `asc notarization submit --wait` may fail on network/auth; check `asc auth doctor` and retry `scripts/release-macos-local vX.Y.Z --upload-only`. The tagged checkout must be clean.
- If `rustup target list --installed` lacks `x86_64-apple-darwin` on Apple Silicon, run `rustup target add x86_64-apple-darwin`.
- You may rerun `scripts/release-macos-local vX.Y.Z --upload-only` to replace the macOS assets in the draft (`--clobber`).

### Android

- Build or signing failure: fix the cause or rerun the failed job without moving the tag:

```sh
gh run rerun <run-id> --failed
```

- APK already uploaded to the draft but publishing failed:

```sh
gh workflow run android-release.yml --ref android-vX.Y.Z -f publish_only=true
```

- Do not edit `android-latest` manually; `scripts/publish-android-release` refreshes it, and `scripts/verify-android-release` checks it.

### Retagging

Re-publishing the same version requires explicit confirmation: delete the old Release and tag (`gh release delete <tag> --yes --cleanup-tag`), then create and push the tag again. Never move a published tag as a routine retry. Apply this to both `vX.Y.Z` and `android-vX.Y.Z` tags; `android-latest` is a rolling feed release.

## Local scripts

- `scripts/package-macos-release <version> <build> <out> [arm64|x64] [--notarize]`: build the matching Rust daemon target, package macOS, inject/sign the daemon, optionally notarize/validate via `asc`, and write one clean zip (`Peno-<version>-macos-aarch64.zip` or `macos-x86_64.zip`). Uses `PENO_MACOS_SIGN` (default `-` ad hoc).
- `scripts/release-macos-local <tag> --key <file>`: build and notarize both macOS architectures, upload both macOS zips to the desktop draft, then run `scripts/publish-release`.
- `scripts/release-macos-local <tag> --upload-only`: upload the macOS zips only; publish with `gh workflow run release.yml --ref <tag> -f publish_only=true`.
- `scripts/package-windows-release <version> <build> <out>`: build the Windows daemon, package Windows x64 with `nsh package --target windows`, inject `peno-daemon.exe`, and create the updater zip. Runs on the Windows CI job; needs no secrets.
- `scripts/package-linux-release <version> <build> <out>`: build the Linux x86_64 daemon, package Linux with `nsh package --target linux` (GTK 4), inject `peno-daemon`, and create the `Peno-<version>-linux-x86_64.tar.gz` updater archive. Runs on the Linux CI job (`ubuntu-24.04` with `libgtk-4-dev`).
- `scripts/publish-release <tag> --key <file>`: sign the desktop `latest.json`, write `SHA256SUMS`, publish the desktop draft Release, and verify it. Requires macOS arm64/x64, Windows x64 and Linux x64 assets.
- `scripts/verify-release <tag>`: read-only verification of all published desktop assets, manifest signature and checksums.
- `scripts/publish-android-release <tag> --key <file>`: sign the mobile `latest.json` from the draft APK, write `SHA256SUMS`, publish the Android draft Release (`--latest=false`), refresh `android-latest`, and verify it.
- `scripts/verify-android-release <tag>`: read-only verification of published Android assets, APK certificate, mobile manifest signature, checksums, and rolling `android-latest` feed.
- `dry_run=true`: either Release workflow accepts `gh workflow run release.yml --ref <branch> -f dry_run=true` (Windows/Linux assets) or `gh workflow run android-release.yml --ref <branch> -f dry_run=true` (APK) to build workflow artifacts without touching releases.
