# daemon

`peno-daemon` is the background host for paired mobile sessions.

Implemented now:

- loopback TCP local IPC authenticated by a per-launch bearer token in `endpoint.json`
- saved host relay credentials in the daemon's user-private state directory (mode 0600 on Unix)
- pairing, reconnect/backoff, approval push wake requests and relay session hosting via
  `peno-relay-probe`
- foreground session command/reply forwarding, bounded desktop snapshots and attachment
  upload frame forwarding to the desktop bridge

Agent subprocesses, authoritative session state, workspace management and approval policy
still live in `apps/desktop`. The daemon does not yet keep agent sessions running after the
desktop app exits.

The daemon hosts one shared workspace and phone pairing at a time. A phone can save several
such hosts and switch between them without revocation. The desktop validates and stages
uploads, dispatches prompts, and owns approvals and agent processes. **Quitting the desktop
app interrupts remote control** even if `peno-daemon` is still running.

The desktop UI connects to the daemon at `NSH_PENO_DAEMON_DIR` (or the platform state
directory), bridges workspace sessions over local IPC, and automatically reconnects a saved
pairing when the daemon is already running or has saved state. `daemon/target/debug/peno-daemon`
is located automatically in development builds, or set `NSH_DAEMON_BIN`.

Run and test:

```sh
cargo test --manifest-path daemon/Cargo.toml
cargo build --manifest-path daemon/Cargo.toml --bin peno-daemon
```

Remaining daemon extraction: provider harness adapters and subprocess supervision (`agent/`),
authoritative session state and persistence (`session/`), a shared command dispatcher (`api/`),
workspace/settings ownership, and approval policy. The existing `local/` and `link/` modules
already provide the current authenticated IPC and relay host.
