# protocol

Shared contract for the daemon, relay and clients. `frames.md` is the human-readable spec and
single source of truth; implementations live alongside the code that uses them.

[Relay control v1](frames.md#envelope-and-control-frames) handles pairing, reconnect and
optional APNs wakes. [Foreground sessions v1](frames.md#foreground-sessions-v1) carries
commands, snapshots, history and attachment uploads inside the mutually confirmed Noise link.
Pairings persist across launches. The [daemon](../daemon/README.md) connects to the desktop
bridge over authenticated loopback IPC; the desktop still owns agent processes and sessions.

```
frames.md     # envelope/control and application frame spec
rust/         # Rust types for daemon, desktop and the NSH mobile client
ts/           # TypeScript contract and conformance checks
fixtures/     # golden frames for conformance tests across Rust/Go/TS
```

See [`docs/architecture.md`](../docs/architecture.md) and the [relay integration guide](../relay/README.md).
