# protocol

Shared contract for the daemon, relay and clients. `frames.md` is the human-readable spec and
single source of truth; implementations live alongside the code that uses them.

[Link v2](frames.md) is the single wire protocol: persistent host/phone identities, invitation
links, [relay control v2](frames.md#relay-control-v2), [LAN direct transport](frames.md#direct-transport)
and application frames carried inside the mutually confirmed Noise session. Pairings persist
across launches. The [daemon](../daemon/README.md) connects to the desktop bridge over
authenticated loopback IPC; the desktop owns no agent sessions.

```
frames.md     # Link v2 spec: identities, invitations, relay/direct transport, application frames
rust/         # Rust types for daemon, desktop and the NSH mobile client
ts/           # TypeScript contract and conformance checks
fixtures/     # golden frames for conformance tests across Rust/Go/TS
```

See [`docs/architecture.md`](../docs/architecture.md) and the [relay integration guide](../relay/README.md).
