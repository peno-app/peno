# AGENTS.md

- Use English for all project artifacts: documentation, code comments, commit messages, issues, and pull requests.

## Orientation

- Read `docs/architecture.md` before changing layout, process boundaries, or protocol design.
- Desktop UI lives in `apps/desktop/`; `daemon/`, `relay/`, `protocol/` are planned skeletons.
- Run desktop commands via `scripts/desktop <cmd>` (or from `apps/desktop/`): `scripts/desktop nsh check`
  before delivering, `scripts/desktop nsh test` for behavior changes.

## Architecture

- Provider quirks stay inside `apps/desktop/src/agent/<provider>/` (shared ACP in `acp/`); everything above
  speaks the provider-neutral `AgentEvent` stream and `Provider` trait. Keep all ten providers
  (Claude, Pi, Codex, Qoder, CodeBuddy, Antigravity, Command Code, OpenCode, DeepSeek Harness, fx) working.
- Planned: Rust daemon reuses the existing agent/state code; Go relay is a blind forwarder that never
  parses business frames; protocol splits envelope/control from E2EE application frames.
- `state.json` (`src/state/persist.rs`) must stay backward compatible: new fields use `#[serde(default)]`.

## NSH UI

- Read nsh.dev/llms.txt docs first (each page has a `.md` version); signals are not hooks.
- Prefer built-in nsh components (Button, Menu, Select, Tabs, Switch, Collapsible) over hand-written controls.
- Timeline items own per-item signals: streaming deltas update only the affected node. User-facing strings
  go through `src/i18n.rs` (`en`/`zh`).

## Tests and commits

- Never run real agent CLIs in tests; use fake CLIs in `apps/desktop/tests/fixtures/` (`NSH_*_BIN` overrides).
  Protocol changes require fixture and test updates.
- Use Conventional Commits (`feat(scope):`, `fix(scope):`, `refactor(scope):`, `docs:`) and `git mv` for moves.
  Keep `docs/architecture.md` and `protocol/frames.md` in sync with decisions.
