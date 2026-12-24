# tests

Cross-process integration tests live here (daemon + client, relay pairing/splice/backpressure,
E2EE pairing flow, self-host smoke).

Unit and in-process tests live with the code:

- desktop Rust tests + fake CLI e2e: `apps/desktop/tests/` (fixtures in `apps/desktop/tests/fixtures/`)
- daemon tests: `daemon/`
- relay tests: `relay/`

Run `node --test tests/relay-smoke.mjs` from the repository root (Node 22.13+ and Go).
The test builds and starts an isolated relay and uses synthetic clients.

## Mobile and desktop integration

Start a local relay with `go run ./cmd/relayd` in `relay/` (loopback port 8080, APNs disabled).
Build the relay once, then run each command from the repository root with a Rust 2024 toolchain
(the relay must stay running for live and cross-client cases):

```sh
cargo test --manifest-path apps/mobile/Cargo.toml -- --include-ignored
scripts/desktop cargo test --test e2e mobile_sessions_share -- --ignored
cargo test --manifest-path apps/peno-relay-probe/Cargo.toml --test sessions -- --include-ignored --test-threads=1
```

The mobile tests cover saved pairing migration, desktop switching, draft isolation, picker
cancellation, background wake completion and relay diagnostics. The cross-client test uses
headless UIs, a fake agent and a simulated file picker. It exercises pairing, reconnect,
foreground refresh, approvals, queued prompts and a multi-chunk file upload. The transport
suite checks mutual confirmation, encrypted frames, resume and unsupported push registration.
Run sequentially; if the relay rate-limits repeated pairings, wait a minute before retrying.

These tests do not verify physical-device navigation, Keychain access or APNs delivery.
