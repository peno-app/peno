# protocol

Shared contract for the daemon, relay and clients. `frames.md` is the human-readable spec and
single source of truth; implementations live alongside the code that uses them.

Relay control v1 is available for integration. Application frames and endpoint encryption are
still pending.

```
frames.md     # envelope/control and application frame spec
rust/         # Rust crate shared by daemon and desktop (and relay control types)
ts/           # TS types for the mobile client
fixtures/     # golden frames for conformance tests across Rust/Go/TS
```

See [`docs/architecture.md`](../docs/architecture.md) and the [relay integration guide](../relay/README.md).
