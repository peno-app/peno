# AGENTS.md

- Use English for all project artifacts: documentation, code comments, commit messages, issues, and pull requests.

## Orientation

- Read `docs/architecture.md` before changing layout, process boundaries, or protocol design.
- Desktop UI lives in `apps/desktop/`, mobile UI in `apps/mobile/`; `daemon/` is the Rust
  session/process owner, `relay/` the Go blind forwarder, and `protocol/` the Link v2 spec and
  Rust/TS contracts. Shared Link and chat-presentation crates live in `apps/peno-link/` and
  `apps/peno-chat-presentation/`; shared TSX controls live in `apps/peno-ui/`.
- Run desktop commands via `scripts/desktop <cmd>` (or from `apps/desktop/`): `scripts/desktop nsh check`
  before delivering, `scripts/desktop nsh test` for behavior changes.

## Architecture

- Provider quirks stay inside `daemon/src/agent/<provider>/` (shared ACP in `daemon/src/agent/acp/`); everything above
  speaks the provider-neutral `AgentEvent` stream and `Provider` trait. Keep all ten providers
  (Claude, Pi, Codex, Qoder, CodeBuddy, Antigravity, Command Code, OpenCode, DeepSeek Harness, fx) working.
- `daemon/` reuses the agent/state code and owns agent processes, sessions, approvals, automations,
  bots, quotas, and the Link v2 host; Go relay is a blind forwarder that never parses business
  frames; protocol splits envelope/control from E2EE application frames.
- `state.json` (`daemon/src/state/persist.rs`) must stay backward compatible: new fields use `#[serde(default)]`.

## NSH UI

- New screens are written in TSX (`apps/*/app/`); Rust owns state and exposes it through
  `src/bridge/<feature>.rs`. TSX strings use `tr()` from `app/lib/i18n.ts`. Run UI tests with
  the `nsh` CLI installed: they build `App.tsx` with `nsh build`.

- Read nsh.dev/llms.txt docs first (each page has a `.md` version); signals are not hooks.
- Prefer built-in nsh components (Button, Menu, Select, Tabs, Switch, Collapsible) over hand-written controls.
- Timeline items own per-item signals: streaming deltas update only the affected node. User-facing strings
  go through `apps/desktop/src/i18n.rs` / `apps/mobile/src/i18n.rs` (`en`/`zh`) and shared labels in
  `apps/peno-chat-presentation/`.

## Tests and commits

- Never run real agent CLIs in tests; use fake CLIs in `tests/fixtures/` (`NSH_*_BIN` overrides).
  Protocol changes require fixture and test updates.
- Use Conventional Commits (`feat(scope):`, `fix(scope):`, `refactor(scope):`, `docs:`) and `git mv` for moves.
  Keep `docs/architecture.md` and `protocol/frames.md` in sync with decisions.
