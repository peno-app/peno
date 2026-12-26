# tests

Cross-process integration tests live here (daemon + client, relay pairing/splice/backpressure,
E2EE pairing flow, self-host smoke).

Unit and in-process tests live with the code:

- shared fake CLI and golden fixtures: `tests/fixtures/`
- desktop Rust tests + fake CLI e2e: `apps/desktop/tests/` (fixtures in `tests/fixtures/`)
- daemon tests: `daemon/` (fixtures in `tests/fixtures/`)
- relay tests: `relay/`

Run `node --test tests/relay-smoke.mjs` from the repository root (Node 22.13+ and Go).
The test builds and starts an isolated relay and uses synthetic clients. Daemon direct LAN
pairing, resume, revocation and LAN-disable behavior are covered by the default
`daemon/tests/local.rs` suite using an ephemeral listener port.

Mobile unit tests and headless UI tests run without `relayd` and have no `#[ignore]` cases:

```sh
cargo test --manifest-path apps/mobile/Cargo.toml
```

The auto-discovered `pairing_ui_flows` target (`apps/mobile/tests/pairing_ui_flows.rs`) is a
headless UI suite that never connects to `relayd`. It covers pairing form validation and scan/URL
flows, saved pairing reconnect and forget UI, direct-only LAN route labels, desktop switching and
draft isolation, and offline pairing guidance.

## Mobile and desktop integration with relayd

Start a local relay with `go run ./cmd/relayd` in `relay/` (loopback port 8080, APNs disabled).
Run each command below from the repository root with a Rust 2024 toolchain while `relayd` stays
running on `127.0.0.1:8080`:

```sh
# daemon/tests/local.rs: 5 #[ignore = "requires local relayd on 127.0.0.1:8080"] tests
cargo test --manifest-path daemon/Cargo.toml --test local -- --ignored --test-threads=1

# apps/desktop/tests/e2e/settings.rs: 2 ignored cross-client relay tests
scripts/desktop cargo test --test e2e mobile_sessions_share -- --ignored --test-threads=1
```

The ignored daemon tests cover saved Link auto-resume after daemon restart, direct-candidate
precedence with relay-offer cancellation, fallback from an unreachable direct candidate to the
relay, phone unpair removing the desktop link, and multiple relay phones connecting and
disconnecting independently. The two ignored desktop tests (`mobile_sessions_share_a_workspace_and_stream_a_fake_agent_reply`
and `mobile_sessions_share_workspace_skills_without_auto_sending`) use headless desktop and phone
UIs, a fake agent and a simulated file picker to verify workspace session streaming and shared
workspace skills over the relay.

The non-ignored `mobile_sessions_connect_directly_on_lan` desktop test runs in the default desktop
e2e suite without `relayd`: it exercises LAN-only pairing, direct route labels, push suppression
text and a conversation round trip over LAN. Run relay tests sequentially; if the relay
rate-limits repeated pairings, wait a minute before retrying.

These tests do not verify physical-device navigation, Keychain access or APNs delivery.
