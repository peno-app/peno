---
name: peno-release
description: 'Cut, recover and verify Peno releases for macOS arm64, Windows x64 and Android: trigger the Release workflow for a vX.Y.Z tag, handle cancelled macOS runner jobs, complete a draft release with local macOS artifacts, and verify published assets. Use when releasing, retagging, or checking a Peno release.'
---

# Peno release

Peno publishes one GitHub Release per `vX.Y.Z` tag with macOS arm64 and Windows x64 desktop assets, an Android APK, and the signed NSH update manifest. The `Release` workflow builds and publishes; the scripts cover verification and a macOS-only fallback when GitHub's macOS runners are unavailable (the Windows job must still finish or its archive must already be uploaded).

## Platforms and artifacts

- macOS arm64: `Peno-<version>-macos-aarch64.tar.gz` (updater archive), `Peno-<version>-macos-arm64.zip`
- Windows x64: `Peno-<version>-windows-x86_64.zip` (updater archive with `Peno.exe` and `peno-daemon.exe`)
- Android: `peno-mobile-<version>-android.apk`
- Update feed: `latest.json`, `latest.json.sig`, `SHA256SUMS`

## Before tagging

- Confirm the target commit is on `main` and CI is green.
- Never commit, print, or paste secret values. Use repository Secrets only: `NSH_UPDATE_KEY`, `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEY_ALIAS`, `ANDROID_KEYSTORE_PASSWORD`. The Release workflow fails without the Android secrets and asserts the keystore and packaged APK signer match `scripts/apk-release-cert.sha256`.
- When writing a Secret from a local file, strip CR/LF and pass it via stdin; never echo it. Do not rotate the Android keystore without an explicit request: a different signing key breaks upgrades.
- See `docs/development.md` for setup. Use a new tag for a new release.

## Normal release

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

`verify-release` needs `gh`, `python3`, and `node`. It checks the APK signer certificate against `scripts/apk-release-cert.sha256` using `apksigner` from `PATH`, `ANDROID_HOME` / `ANDROID_SDK_ROOT`, or `~/Library/Android/sdk`, and prints a warning when `apksigner` is unavailable. Pass `--apk-cert-sha256 <fingerprint>` to compare against a different expected certificate.

## Recovery

- The `macos` job is `cancelled` with an annotation that no hosted runner acquired it: runner capacity, not a code failure. Do **not** re-tag. Re-run failed jobs:

```sh
gh run rerun <run-id> --failed
```

- If macOS capacity stays unavailable, use the local macOS fallback once the Android job has uploaded its APK to the draft Release. Cancel the queued run first:

```sh
gh run cancel <run-id>
scripts/release-macos-local vX.Y.Z --key <path-to-ignored-update-secret>
```

`release-macos-local` requires a clean checkout at the tag, an unpublished draft with the Android APK, and macOS tools. It reuses `scripts/package-macos-release`, signs the manifest, publishes, and verifies. Never print or copy the key contents.

- To keep publishing in CI instead, upload the local macOS assets to the draft and trigger the publish-only run:

```sh
scripts/release-macos-local vX.Y.Z --upload-only
gh workflow run release.yml --ref vX.Y.Z -f publish_only=true
```

`publish_only=true` skips the macOS, Windows and Android jobs and runs only `prepare` and `publish` against the existing draft; it also recovers a cancelled or failed `publish` job without rebuilding.

- Build or signing failure: fix the cause, commit, push, and run CI. Re-publishing the same version requires explicit confirmation: delete the old Release and tag (`gh release delete vX.Y.Z --yes --cleanup-tag`), then create and push the tag again. Never move a published tag as a routine retry.

## Local scripts

- `scripts/package-macos-release <version> <build> <out>`: build the daemon, package macOS arm64, inject and re-sign the daemon, and create both archives. Shared by CI and the local fallback; needs no secrets.
- `scripts/package-windows-release <version> <build> <out>`: build the Windows daemon, package Windows x64 with `nsh package --target windows`, inject `peno-daemon.exe`, and create the updater zip. Runs on the Windows CI job; needs no secrets.
- `scripts/release-macos-local` and `dry_run=true`: the Release workflow accepts `gh workflow run release.yml --ref <branch> -f dry_run=true` to build macOS and Windows assets as workflow artifacts without opening or publishing a release.
- `scripts/publish-release <tag> --key <file>`: sign `latest.json`, write `SHA256SUMS`, publish the draft Release, and verify it. Shared by the CI `publish` job and the local fallback.
- `scripts/release-macos-local <tag> --key <file>`: complete a draft Release by building macOS artifacts locally, then reusing `scripts/publish-release` with the draft Android APK. Add `--upload-only` (instead of `--key`) to upload the macOS assets without publishing.
- `scripts/verify-release <tag>`: read-only verification of published macOS, Windows and Android assets.
