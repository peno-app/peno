# daemon

`daemond` is the background host for paired mobile sessions.

Implemented now:

- loopback TCP local IPC with a per-launch bearer token in `endpoint.json` (mode 0600)
- saved host pairing credentials in `state.json` (mode 0600), moved out of the desktop
  `state.json`
- pairing, reconnect/backoff, approval push wake requests and relay session hosting via
  `relay-probe`

The desktop UI connects to the daemon at `NSH_AGENT_DAEMON_DIR` (or the platform state
directory), bridges workspace sessions over local IPC, and automatically reconnects a saved
pairing when the daemon is already running or has saved state. `daemon/target/debug/daemond`
is located automatically in development builds, or set `NSH_DAEMON_BIN`.

Run and test:

```sh
cargo test --manifest-path daemon/Cargo.toml
cargo build --manifest-path daemon/Cargo.toml --bin daemond
```

Planned modules (still stubs or partial): `agent/` (harness adapters), `session/` (daemon-owned
session state and persistence), `api/` (transport-agnostic dispatcher), `local/` (IPC),
`link/` (relay host), `workspace/`, `settings/`, `approval/`.
