# tests

Cross-process integration tests live here (daemon + client, relay pairing/splice/backpressure,
E2EE pairing flow, self-host smoke).

Unit and in-process tests live with the code:

- desktop Rust tests + fake CLI e2e: `apps/desktop/tests/` (fixtures in `apps/desktop/tests/fixtures/`)
- daemon tests: `daemon/`
- relay tests: `relay/`

Run `node --test tests/relay-smoke.mjs` from the repository root (Node 22.13+ and Go).
The test builds and starts an isolated relay and uses synthetic clients. Daemon direct LAN
pairing, resume, revocation and LAN-disable behavior are covered by the default
`daemon/tests/local.rs` suite using an ephemeral listener port. With a local relay running, the
ignored daemon tests also verify direct-candidate precedence with relay-offer cancellation and
fallback from an unreachable direct candidate to the relay.

## Mobile and desktop integration

Start a local relay with `go run ./cmd/relayd` in `relay/` (loopback port 8080, APNs disabled).
Build the relay once, then run each command from the repository root with a Rust 2024 toolchain
(the relay must stay running for live and cross-client cases):

```sh
cargo test --manifest-path apps/mobile/Cargo.toml --test relay -- --include-ignored --test-threads=1
scripts/desktop cargo test --test e2e mobile_sessions_share -- --ignored
scripts/desktop cargo test --test e2e relay_self_test_round_trip -- --ignored
```

The mobile tests cover saved Link v2 pairing reconnect, direct-only LAN route labels, desktop
switching, draft isolation, picker cancellation, background wake completion and the disposable
relay self-test. The cross-client tests use headless UIs, a fake agent and a simulated file
picker. `mobile_sessions_connect_directly_on_lan` runs in the default desktop suite and exercises
LAN-only pairing, direct route labels, push suppression text and a conversation round trip with no
relay; the ignored relay test additionally exercises reconnect, foreground refresh, approvals,
queued prompts and a multi-chunk file upload. Run relay tests sequentially; if the relay
rate-limits repeated pairings, wait a minute before retrying.

These tests do not verify physical-device navigation, Keychain access or APNs delivery.
