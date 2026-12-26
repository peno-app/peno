# daemon

`peno-daemon` is the background host for Peno agents, sessions and paired phones.

Implemented:

- loopback TCP local IPC authenticated by a per-launch bearer token in `endpoint.json`, with
  multi-client snapshot subscriptions, synchronous command calls and an explicit shutdown frame
- a single-threaded session engine (`api::engine`) owning the headless state store: provider
  detection, model catalogs, workspaces, sessions, timeline reducers, approvals, model/effort
  settings, titles, attachments, skills, automations, bots and `state.json` persistence
- agent harness adapters and child-process supervision moved from the desktop into
  `daemon/src/agent` (Claude Code, Pi, Codex, Qoder, CodeBuddy, Antigravity, Command Code,
  OpenCode, DeepSeek Harness, fx and shared ACP)
- desktop UI as a client: `apps/desktop/src/state` mirrors daemon snapshots into NSH signals,
  sends commands over local IPC, and keeps drafts, dialogs, image preview and window state local
- persistent Link v2 host identity and per-relay bearer tokens in `identity.json`, plus the
  pairing registry in `links.json` (both mode 0600 in the daemon's private state directory)
- pairing, reconnect/backoff, approval push wake requests and relay session hosting via
  `peno-link`; phone commands, snapshots and attachment frames dispatch directly against the
  daemon session engine without a connected desktop client
- opt-in LAN direct hosting (off by default; toggle **LAN access** in desktop Settings →
  Remote connection): a private-address-only WebSocket listener on TCP 6769 (`NSH_PENO_DIRECT_PORT`
  overrides the port) with mDNS `_peno._tcp` advertisement while enabled, direct pairing and
  resume with the same Noise session as the relay, direct-only credentials without relay fallback
  or push, and revocation that closes matching direct sessions and rejects future direct
  connections
- opt-in idle-sleep prevention (`prevent_sleep`) while the daemon runs: `/usr/bin/caffeinate -i -w
  <pid>` on macOS and `systemd-inhibit --what=idle --mode=block … cat` on Linux, supervised on the
  engine thread and released when disabled or when the daemon exits

The daemon hosts one shared workspace and phone pairing at a time. A phone can save several
such hosts and switch between them without revocation. Agent processes keep running after the
desktop app disconnects; closing the desktop window does not stop turns.

The desktop UI connects to the daemon at `NSH_PENO_DAEMON_DIR` (or the app data directory) and
bridges state snapshots and commands over local IPC. The daemon resumes its active saved pairing
on startup, waiting for a direct LAN resume when the pairing has no relay credentials; the
desktop also reattaches a saved pairing when its workspace is open.
`daemon/target/debug/peno-daemon` is located automatically in development builds, or set
`NSH_DAEMON_BIN`.

Run and test:

```sh
cargo test --manifest-path daemon/Cargo.toml
cargo build --manifest-path daemon/Cargo.toml --bin peno-daemon
```

`daemon/tests/engine.rs` covers turns completing with no desktop client attached and phone
commands dispatching directly against the daemon. Provider fixtures live in
the shared root `tests/fixtures/` directory for harness contract tests.
