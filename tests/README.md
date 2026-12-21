# tests

Cross-process integration tests live here (daemon + client, relay pairing/splice/backpressure,
E2EE pairing flow, self-host smoke).

Unit and in-process tests live with the code:

- desktop Rust tests + fake CLI e2e: `apps/desktop/tests/` (fixtures in `apps/desktop/tests/fixtures/`)
- daemon tests: `daemon/`
- relay tests: `relay/`

Run `node --test tests/relay-smoke.mjs` from the repository root (Node 22.13+ and Go).
The test builds and starts an isolated relay and uses synthetic clients. Daemon/mobile and
E2EE tests are still planned — see [`docs/architecture.md`](../docs/architecture.md).
