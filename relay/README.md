# relay

Planned Go relay server. Not implemented yet — see [`docs/architecture.md`](../docs/architecture.md)
for the design and Phase 2 delivery plan.

Intended layout:

```
cmd/relayd/          # entrypoint and config loading
internal/
  control/           # envelope/control codec, handshake, limits
  pairing/           # pairing codes, device registration, revocation
  splice/            # connection splicing, forwarding, backpressure
  push/              # APNs push (optional capability)
  store/             # SQLite schema, migrations, admin queries
go.mod
```

The relay is a blind forwarder: it never parses application frames and only handles the
envelope/control layer described in [`protocol/frames.md`](../protocol/frames.md).
