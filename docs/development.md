# Development

This guide covers local development, testing, mobile simulator setup and the repository layout.
For product behavior, start with the [README](../README.md).

## Run and test

Run desktop commands from `apps/desktop/` (or use `scripts/desktop` from the repo root):

```sh
scripts/desktop nsh run                      # build peno-daemon, then launch the desktop app
scripts/desktop cargo test                   # unit tests + e2e tests against fake CLIs
scripts/desktop nsh test                     # Rust tests plus the App.test.tsx TSX smoke test
scripts/desktop nsh check                    # cargo check + TypeScript type check
scripts/desktop nsh package --target macos   # package the app (macOS)
```

CI also enforces `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` for every
Rust crate (`--locked` where a lockfile is committed). Run them locally from the crate directory or
with `scripts/desktop` for the desktop app before pushing.

Run daemon tests separately:

```sh
cargo test --manifest-path daemon/Cargo.toml
cargo build --manifest-path daemon/Cargo.toml --bin peno-daemon
```

Tests never invoke real agent CLIs. Desktop e2e tests use the fake CLIs in
root `tests/fixtures/` (shared by daemon and desktop tests).
Executable paths can be overridden with `NSH_CLAUDE_BIN`, `NSH_PI_BIN`, `NSH_CODEX_BIN`,
`NSH_QODER_BIN`, `NSH_CODEBUDDY_BIN`, `NSH_ANTIGRAVITY_BIN`, `NSH_COMMAND_CODE_BIN`,
`NSH_OPENCODE_BIN`, `NSH_DSH_BIN` and `NSH_FX_BIN`.

The desktop connects to `peno-daemon` at `NSH_PENO_DAEMON_DIR` (or the app data directory) and
starts `daemon/target/debug/peno-daemon` automatically when needed; `NSH_DAEMON_BIN` overrides
the binary path. The local IPC `welcome` frame carries a fingerprint of the daemon source tree;
when a running daemon is stale, debug desktop builds shut it down and start the current binary
automatically (rebuild the binary with `cargo build --manifest-path daemon/Cargo.toml` if it is
stale, or use `scripts/desktop nsh run` which builds it first). Release builds show a restart
banner instead of silently talking to an incompatible daemon.

## Releases

Desktop and Android release independently:

- **Desktop:** pushing a non-prerelease `vX.Y.Z` tag starts `Release` (`release.yml`). Its
  `prepare` job opens a draft Release, and the `windows` and `linux` jobs build the Windows x64
  zip and Linux x64 tarball and upload them to that draft. macOS arm64/x64 are **not** built in
  Actions: build, sign, notarize and upload them locally (see below), then publish the draft with
  `gh workflow run release.yml --ref v1.2.3 -f publish_only=true` (or let
  `release-macos-local --key` publish directly). `publish_only=true` skips the builds, signs
  `latest.json`, writes `SHA256SUMS`, publishes the Release and runs `scripts/verify-release`.
- **Android:** pushing an `android-vX.Y.Z` tag starts `Android Release`
  (`android-release.yml`), which builds the release-keystore-signed APK, publishes its own GitHub
  Release with the mobile `latest.json` / `latest.json.sig`, and refreshes the rolling
  `android-latest` update feed. Run it with
  `gh workflow run android-release.yml --ref android-v0.2.0`.

### Desktop macOS build (local, notarized)

macOS CI runners are not reliable for Peno, so macOS assets are produced on a Mac with a
Developer ID Application certificate and the `asc` CLI signed in (see `asc auth doctor`):

```sh
export PENO_MACOS_SIGN="Developer ID Application: <Name> (<TEAM_ID>)"
rustup target add x86_64-apple-darwin   # needed on an Apple Silicon Mac for the x64 package
scripts/release-macos-local v1.2.3 --key keys/update.secret
```

`release-macos-local` builds and notarizes both architectures via
`scripts/package-macos-release <version> <build> <out> <arm64|x64> --notarize`, uploads the four
macOS assets to the draft, then calls `scripts/publish-release`. To upload only and publish
through CI instead:

```sh
scripts/release-macos-local v1.2.3 --upload-only
gh workflow run release.yml --ref v1.2.3 -f publish_only=true
```

`package-macos-release` needs `arm64` and `x64` Rust targets, signs the app and daemon with
`PENO_MACOS_SIGN`, submits a temporary zip through `asc notarization submit --wait`, staples and
validates the `.app`, then writes one clean zip per architecture (without AppleDouble `._`
entries) used for both manual download and in-app updates. Without `PENO_MACOS_SIGN` it falls
back to ad hoc signing, which cannot be notarized. `--notarize` requires both the identity and
`asc`.

The Windows and Linux jobs can be checked without opening a release with `dry_run=true`:

```sh
gh workflow run release.yml --ref <branch> -f dry_run=true
```

Before the first release, add the shared update signing key to repository secrets:

```sh
gh secret set NSH_UPDATE_KEY < keys/update.secret
```

`keys/update.secret` is generated with `nsh keygen keys/update` (the `keys/` directory is ignored);
its public half is committed in `apps/desktop/nsh.json` and `apps/mobile/nsh.json` under
`updater.publicKey`. Keep the secret private and never commit it.

Android release builds require `ANDROID_KEYSTORE_BASE64` (base64 of a release keystore),
`ANDROID_KEY_ALIAS` and `ANDROID_KEYSTORE_PASSWORD` as repository secrets; the workflow fails
instead of publishing a debug-signed APK. The keystore certificate must match the pinned release
fingerprint in `scripts/apk-release-cert.sha256`, and the packaged APK is checked against it before
upload. Releases signed with different keys cannot upgrade one another. APKs published before
Android in-app updates were added need one manual install of an updater-enabled build; later
`android-v*` releases update through the signed mobile manifest.

Verify published releases after they are live:

```sh
scripts/verify-release v1.2.3
scripts/verify-android-release android-v0.2.0
```

`verify-release` checks the macOS arm64/x64, Windows x64 and Linux x64 archives, checksums,
desktop manifest signature against `apps/desktop/nsh.json`, and updater config inside the packaged
apps. `verify-android-release` checks the Android APK signer certificate against
`scripts/apk-release-cert.sha256` (pass `--apk-cert-sha256` to override), the mobile manifest
signature and checksums, and that the `android-latest` feed matches the published release. It
finds `apksigner` on `PATH`, under `ANDROID_HOME` / `ANDROID_SDK_ROOT`, or in
`~/Library/Android/sdk`.

`publish_only=true` skips the desktop build jobs and only publishes the existing draft; it also
recovers a failed or cancelled `publish` job without rebuilding. The Android workflow has the same
`publish_only` input for its own draft release.

The project scripts are shared tooling; `scripts/package-macos-release` packages one macOS
architecture (arm64 or x64) locally with optional notarization, `scripts/package-windows-release`
packages the Windows x64 zip on Windows, `scripts/package-linux-release` packages the Linux x64
tarball on x86_64 Linux, `scripts/release-macos-local` builds and notarizes both macOS
architectures and uploads them, `scripts/publish-release` signs and publishes desktop releases,
and `scripts/publish-android-release` signs and publishes Android releases and refreshes the
mobile update feed. Never print or commit secret values.

For iOS TestFlight and App Store releases, signing setup, screenshots, and App Store Connect
metadata, see [ios-release.md](ios-release.md).

## Run on the iOS simulator

From the repository root on macOS, run:

```sh
scripts/mobile-test
```

The script builds `peno-daemon`, then starts and verifies the desktop app before building and
starting the iPhone simulator app. It prints the pairing steps only after both app runners report
ready. It uses `wss://relay.peno.app/v2/ws` by default and does not start a local relay.
It selects an installed Rust 2024 toolchain and, if needed, downloads and verifies the NSH release
pinned in `.nsh_version` for Apple silicon. At least 8 GiB of free disk space is required for the
native builds; the script checks this before starting.

The script preserves its test daemon directory across runs so the phone can resume the same
pairing and reuse its sent image cache. Unpair explicitly to remove the saved link.

NSH's verbose build output is streamed to the terminal so you can see crate compilation and
runner startup; the full output is also saved under `.nsh/mobile-test/`. The script confirms iOS
launch through the simulator's app process because NSH does not print a separate iOS ready line.
Keep the terminal open; press `Ctrl+C` to stop both app runners.

The script prefers iPhone 18 Pro, even if another simulator is already booted. If unavailable,
it uses a booted iPhone or one on the latest installed iOS version. It always skips iPhone Duo.
To override the default by name or UDID, run `NSH_TEST_DEVICE="iPhone 17 Pro" scripts/mobile-test`.

For manual startup, build the background daemon with
`cargo build --manifest-path daemon/Cargo.toml --bin peno-daemon`, then run
`nsh run --target macos` from `apps/desktop/` and `nsh run --target ios` from `apps/mobile/`.
The desktop spawns `daemon/target/debug/peno-daemon` on startup (or uses `NSH_DAEMON_BIN`); the
daemon owns the agent processes, session state and persistence, persistent Link v2 host identity,
pairing registry and reconnect loop, while the desktop window connects to it over local loopback
IPC. Desktop and phone apps default to the official route (**Peno official relay**,
`wss://relay.peno.app/v2/ws`) in desktop **Remote → Connection route**. Add a custom
route (name and `wss://host/v2/ws` address) to override it, or use `NSH_RELAY_URL`. Routes are
persisted locally by the desktop. The desktop embeds the selected route in the invitation link / QR
code, and the phone reads it from the invitation internally (the phone UI does not display or edit
the relay address). For optional local development, run `go run ./cmd/relayd` from `relay/` and add
`ws://127.0.0.1:8080/v2/ws` as a route on the Mac before creating the invitation. A physical phone
needs a reachable `wss://host/v2/ws` address with a valid certificate.

LAN direct is off by default. Turn on **LAN access** on the desktop **Remote** page to start
the daemon listener on TCP 6769 (set `NSH_PENO_DIRECT_PORT` to override it; `0` selects an
ephemeral port for tests) and advertise `_peno._tcp` over mDNS while enabled. Invitations include
the host's private direct endpoints in addition to the selected connection route while LAN access is
on. The phone tries direct endpoints first and, when direct wins, completes a secondary relay
enrollment on the same offer without a second SAS so the saved profile keeps relay fallback and push.
When direct is unavailable, the relay path wins and direct endpoints are saved for later upgrades.
If relay registration fails while LAN access is on, the daemon still creates a direct-only invitation
so LAN pairing does not depend on the relay being reachable; direct-only pairings have no relay
fallback or background push until paired again through a relay. The packaged apps
declare the local-network usage description and `_peno._tcp` Bonjour service, so iOS and macOS ask
for local-network permission when LAN direct or discovery is first used; Android targets API 36,
where `INTERNET` already grants local-network access.

Connectivity regressions are covered at the protocol/daemon level by the local-relay integration
suite (`cargo test --manifest-path daemon/Cargo.toml --test local -- --ignored --test-threads=1`):
direct pairing enrolls relay fallback, a cellular hint skips direct candidates and resumes through
the relay, unreachable direct falls back to relay, unreachable relay falls back to direct pairing,
and a live relay session upgrades to direct. Because a fast local relay cannot reproduce WAN timing,
also run the same pairing check against the official relay when network access is available:
`PENO_TEST_RELAY_URL=wss://relay.peno.app/v2/ws cargo test --manifest-path daemon/Cargo.toml --test local direct_pairing_provisions_relay_fallback -- --ignored`.
On the iOS simulator, losing the LAN path can be simulated end-to-end by pairing with LAN access on,
then turning LAN access off on the desktop: the direct connection must fail over to the relay and
return to direct when LAN access is restored. The daemon loopback IPC method `set_lan_access` toggles
the direct listener, and a fresh simulator install after `simctl keychain reset` must be used when
testing first-pair identity registration. Also test re-pairing after an earlier failed attempt so a
stale relay device registration is exercised. When the production desktop app is running it already
owns direct port 6769, so launch the simulator test daemon with `NSH_PENO_DIRECT_PORT=0` to give it a
free ephemeral LAN port.

Session pairing uses the full `peno://pair?v=2` invitation and the
[Link v2 protocol](../protocol/frames.md); the phone never displays the relay address.

The direct LAN end-to-end test does not need a local relay:

```sh
scripts/desktop cargo test --test e2e mobile_sessions_connect_directly_on_lan
```

With the local relay running, exercise both headless UIs with fake providers:

```sh
scripts/desktop cargo test --test e2e mobile_sessions_share -- --ignored
```

Run the mobile pairing suite with a local relay on `127.0.0.1:8080`:

```sh
cargo test --manifest-path apps/mobile/Cargo.toml --test relay -- --include-ignored --test-threads=1
```

Mobile tests cover saved Link v2 pairing reconnect, two-computer switching, draft isolation,
local notifications, file picker cancellation and upload through an injected fake picker. The cross-client e2e test also stages and sends a multi-chunk fake
file. The suites do not validate physical-device Keychain, local-network permission or mDNS
discovery, background permissions or remote push delivery.

## Layout

```
apps/desktop/src/lib.rs    Root component App (window, Store context)
apps/desktop/src/state/    Client mirror of daemon state, drafts/dialogs, and UI-local preferences
apps/desktop/src/ui/       Title bar, sidebar, chat timeline, composer, approval bar, settings
apps/desktop/tests/        e2e tests through the daemon using fake CLIs (../../tests/fixtures/)
daemon/src/agent/          Provider adapters, reducer, process runtime and detection
                           (claude, pi, codex, qoder, codebuddy, antigravity, commandcode,
                           opencode, dsh, fx) + shared acp/
daemon/src/state/          Authoritative workspaces, sessions, timeline, approvals, persistence,
                           mobile views
daemon/src/api/            Command dispatch and the single-threaded session engine
apps/mobile/               NSH Rust client for multiple saved desktops, shared sessions
                           and attachments
apps/peno-chat-presentation/  Shared process grouping, action summaries and en/zh chat labels
apps/peno-link/            Link v2 shared identity, pairing, session primitives and transport codecs
relay/                     Go WebSocket relay for integration (see relay/README.md)
protocol/                  Protocol spec, Link v2 Rust/TS types and fixtures
tests/                     Cross-process tests, including the relay binary smoke test
scripts/desktop            Run a command inside apps/desktop
docs/architecture.md       Architecture, process boundaries and protocol decisions
docs/claude-stream-json.md Observed Claude Code stream-json protocol notes
```

## Design notes

- Everything above `daemon/src/agent/` speaks the provider-neutral `AgentEvent` stream and
  `Provider` trait; each provider decodes its own CLI protocol and history format.
- Timeline items own fine-grained signals, so streaming deltas update only the affected node; the
  message list is virtualized with `follow_end` scrolling.
- The daemon owns agent processes, session metadata (workspaces, provider session ids, titles,
  agent settings, automations, bots), `state.json` persistence and provider transcripts; the
  desktop mirrors daemon snapshots and sends commands for user actions.
