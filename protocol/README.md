# protocol

Shared contract for the daemon, relay and clients. `frames.md` is the human-readable spec and
single source of truth; implementations live alongside the code that uses them.

Planned contents:

```
frames.md     # envelope/control and application frame spec
rust/         # Rust crate shared by daemon and desktop (and relay control types)
ts/           # TS types for the mobile client
fixtures/     # golden frames for conformance tests across Rust/Go/TS
```

Not implemented yet — see [`docs/architecture.md`](../docs/architecture.md).
