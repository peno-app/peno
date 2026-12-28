---
name: peno-release
description: 'Cut, recover and verify Peno desktop and Android releases: Trigger the desktop Release workflow for a vX.Y.Z tag (macOS arm64 and Windows x64) or the independent Android Release workflow for an android-vX.Y.Z tag, handle cancelled macOS runner jobs, complete a desktop draft release with local macOS artifacts, and verify published assets. Use when releasing, retagging, or checking a Peno release.'
---

# Peno release

Peno publishes desktop and Android releases independently:

- **Desktop** (`vX.Y.Z` tag): `.github/workflows/release.yml` builds macOS arm64 and Windows x64 assets and publishes them with the signed desktop NSH update manifest.
- **Android** (`android-vX.Y.Z` tag): `.github/workflows/android-release.yml` builds the release-keystore-signed APK, publishes its own GitHub Release with the signed mobile update manifest, and refreshes the rolling `android-latest` update feed.

Neither workflow waits for the other. Desktop has its own version line; Android has its own version line and tag prefix. iOS TestFlight/App Store releases use the separate `ios-testflight-release` skill.

## Platforms and artifacts

Desktop release (`vX.Y.Z`):

- macOS arm64: `Peno-<version>-macos-aarch64.tar.gz` (updater archive), `Peno-<version>-macos-arm64.zip`
- Windows x64: `Peno-<version>-windows-x86_64.zip` (updater archive with `Peno.exe` and `peno-daemon.exe`)
- Desktop update feed: `latest.json`, `latest.json.sig`, `SHA256SUMS` (id `app.peno.desktop`)
- `apps/desktop/nsh.json` `updater.github` points at `peno-app/peno`; packaged builds read `releases/latest/download/latest.json`.

Android release (`android-vX.Y.Z`):

- APK: `peno-mobile-<version>-android.apk`
- Mobile update feed: `latest.json`, `latest.json.sig`, `SHA256SUMS` (id `app.peno.mobile`, platform `android`)
- Rolling feed release: `android-latest` (prerelease, not GitHub "Latest"), holding the current `latest.json` / `latest.json.sig`. `apps/mobile/nsh.json` `updater.url` points at `https://github.com/peno-app/peno/releases/download/android-latest/latest.json`.

The two manifests are signed with the same `NSH_UPDATE_KEY`; its public half is in both `apps/desktop/nsh.json` and `apps/mobile/nsh.json`.

## Before tagging

- Confirm the target commit is on `main` and CI is green.
- Never commit, print, or paste secret values. Use repository Secrets only: `NSH_UPDATE_KEY`, `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEY_ALIAS`, `ANDROID_KEYSTORE_PASSWORD`. The Android Release workflow fails without the Android secrets and asserts the keystore and packaged APK signer match `scripts/apk-release-cert.sha256`.
- When writing a Secret from a local file, strip CR/LF and pass it via stdin; never echo it. Do not rotate the Android keystore without an explicit request: a different signing key breaks upgrades.
- Use a new tag for a new release. Android tags use `android-vX.Y.Z`, with a version higher than the latest published Android build (the APK versionCode is derived from the tag). Do not reuse a version between desktop and Android expectations.
- See `docs/development.md` for setup.

## Normal desktop release

1. Push tag `vX.Y.Z` from the commit to release (or run `gh workflow run release.yml --ref vX.Y.Z`).
2. Find and watch the run:

```sh
gh run list --workflow Release --limit 1
gh run watch <run-id> --exit-status --interval 30
```

3. Verify the published release:

```sh
scripts/verify-release vX.Y.Z
```

`verify-release` needs `gh`, `python3`, and `node`. It checks the macOS/Windows archives, checksums, desktop manifest signature against `apps/desktop/nsh.json`, and updater config inside the packaged archives.

## Normal Android release

1. Push tag `android-vX.Y.Z` from the commit to release (or run `gh workflow run android-release.yml --ref android-vX.Y.Z`).
2. Find and watch the run:

```sh
gh run list --workflow "Android Release" --limit 1
gh run watch <run-id> --exit-status --interval 30
```

3. Verify the published release and rolling feed:

```sh
scripts/verify-android-release android-vX.Y.Z
```

`verify-android-release` needs `gh`, `python3`, and `node`. It checks the APK signer certificate against `scripts/apk-release-cert.sha256` using `apksigner` from `PATH`, `ANDROID_HOME` / `ANDROID_SDK_ROOT`, or `~/Library/Android/sdk`, verifies checksums and the mobile manifest signature against `apps/mobile/nsh.json`, and checks that `android-latest` carries the same manifest and signature. Pass `--apk-cert-sha256 <fingerprint>` to compare against a different expected certificate.

Note: APKs released before in-app updates were added have no updater config; those users need one manual install of an updater-enabled build. After that, Android updates arrive through the signed feed.

## Recovery

### Desktop

- The `macos` job is `cancelled` with an annotation that no hosted runner acquired it: runner capacity, not a code failure. Do **not** re-tag. Re-run failed jobs:

```sh
gh run rerun <run-id> --failed
```

- If macOS capacity stays unavailable, use the local macOS fallback. Cancel the queued run first:

```sh
gh run cancel <run-id>
scripts/release-macos-local vX.Y.Z --key <path-to-ignored-update-secret>
```

`release-macos-local` requires a clean checkout at the tag, an unpublished desktop draft Release, and macOS tools. It builds the macOS assets, checks that the Windows archive is already in the draft, then reuses `scripts/package-macos-release` and `scripts/publish-release`. Never print or copy the key contents.

- To keep publishing in CI instead, upload the local macOS assets to the draft and trigger the publish-only run:

```sh
scripts/release-macos-local vX.Y.Z --upload-only
gh workflow run release.yml --ref vX.Y.Z -f publish_only=true
```

`publish_only=true` skips the macOS and Windows build jobs and runs only `prepare` and `publish` against the existing draft; it also recovers a cancelled or failed `publish` job without rebuilding.

### Android

- Build or signing failure: fix the cause or rerun the failed job without moving the tag:

```sh
gh run rerun <run-id> --failed
```

- APK already uploaded to the draft but publishing failed: rerun only the publish path:

```sh
gh workflow run android-release.yml --ref android-vX.Y.Z -f publish_only=true
```

- Do not edit the rolling `android-latest` release manually. `scripts/publish-android-release` uploads both manifests to the new release and clobbers the rolling feed atomically enough for verification; rerun `scripts/verify-android-release` afterward.

### Retagging

Re-publishing the same version requires explicit confirmation: delete the old Release and tag (`gh release delete <tag> --yes --cleanup-tag`), then create and push the tag again. Never move a published tag as a routine retry. Apply this to both `vX.Y.Z` and `android-vX.Y.Z` tags; `android-latest` is a rolling feed release, not a source tag to delete.

## Local scripts

- `scripts/package-macos-release <version> <build> <out>`: build the daemon, package macOS arm64, inject and re-sign the daemon, and create both archives. Shared by CI and the local fallback; needs no secrets.
- `scripts/package-windows-release <version> <build> <out>`: build the Windows daemon, package Windows x64 with `nsh package --target windows`, inject `peno-daemon.exe`, and create the updater zip. Runs on the Windows CI job; needs no secrets.
- `scripts/release-macos-local` and `dry_run=true`: the Release workflow accepts `gh workflow run release.yml --ref <branch> -f dry_run=true` to build macOS and Windows assets as workflow artifacts without opening or publishing a release.
- `scripts/publish-release <tag> --key <file>`: sign the desktop `latest.json`, write `SHA256SUMS`, publish the desktop draft Release, and verify it. Shared by the CI `publish` job and the local fallback.
- `scripts/release-macos-local <tag> --key <file>`: complete a desktop draft Release by building macOS artifacts locally, then reusing `scripts/publish-release`. Add `--upload-only` (instead of `--key`) to upload the macOS assets without publishing.
- `scripts/verify-release <tag>`: read-only verification of published macOS and Windows desktop assets.
- `scripts/publish-android-release <tag> --key <file>`: sign the mobile `latest.json` from the draft APK, write `SHA256SUMS`, publish the Android draft Release (`--latest=false`), refresh `android-latest`, and verify it.
- `scripts/verify-android-release <tag>`: read-only verification of published Android assets, APK certificate, mobile manifest signature, checksums, and rolling `android-latest` feed.
- Android workflow accepts `gh workflow run android-release.yml --ref <branch> -f dry_run=true` to build the APK as a workflow artifact without touching releases.
