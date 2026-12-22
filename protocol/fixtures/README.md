# protocol fixtures

Golden frames used by conformance tests across the Rust, Go and TS implementations.

Each fixture is UTF-8 JSON Lines (one frame per line) and follows `protocol/frames.md`. Fixtures are updated with the envelope/control and application frame contracts in
`protocol/frames.md`. The Rust and TypeScript suites check session commands, snapshots,
attachment upload frames and representative relay payloads.
