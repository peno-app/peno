# tests

Cross-process integration tests live here (daemon + client, relay pairing/splice/backpressure,
E2EE pairing flow, self-host smoke).

Unit and in-process tests live with the code:

- desktop Rust tests + fake CLI e2e: `apps/desktop/tests/` (fixtures in `apps/desktop/tests/fixtures/`)
- daemon tests: `daemon/`
- relay tests: `relay/`

Placeholder for Phase 1/2 — see [`docs/architecture.md`](../docs/architecture.md).
