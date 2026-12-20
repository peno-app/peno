# Native Agent IDE

A desktop Agent IDE built with [nsh](https://nsh.dev) (Rust native UI), inspired by Orca, with
Claude Code and Pi as agents. MVP goal: open a local folder, chat with the local agent CLI
(streaming Markdown, tool-call cards, permission approval, stop, session resume) — all rendered
natively, with no Electron or WebView.

## Run and test

```sh
nsh run                      # launch the desktop app (AppKit window on macOS)
cargo test                   # protocol/reducer/persistence unit tests + tests/e2e.rs (fake CLI)
nsh test                     # same as above plus the App.test.tsx TSX smoke test
nsh check                    # cargo check + TypeScript type check
nsh package --target macos   # package the app
```

Requires `claude` (Claude Code CLI, or `NSH_CLAUDE_BIN`) and/or `pi` (Pi coding agent, or
`NSH_PI_BIN`) installed and signed in. The composer has an Agent selector (Claude Code / Pi),
shown only until the first message of a new session is sent, and a Model selector listing the
current agent's models (switchable at any time, including mid-session). Tests use
`tests/fixtures/fake-claude.py` and `tests/fixtures/fake-pi.py` as stand-ins and never invoke the
real CLIs.

## Layout

```
src/lib.rs                 Root component App (window, default size, provides the Store)
src/agent/events.rs        Provider-neutral AgentEvent / TurnFinished / Usage
src/agent/provider.rs      Provider trait + registry (kind, launch args, wire encoding, history)
src/agent/runtime.rs       Generic child process: spawn, write stdin, read stdout line by line
src/agent/reducer.rs       AgentEvent stream -> timeline items, emitted as fine-grained Changes
src/agent/claude/          Claude Code provider: stream-json protocol, adapter, history loader
src/agent/pi/              Pi provider: RPC JSONL protocol adapter, session history loader
src/state/mod.rs           Store: workspace/session/item signals, process management, permissions, notifications
src/state/persist.rs       state.json (workspaces and their Claude session ids)
src/ui/                    Custom title bar, sidebar, message timeline, composer, approval bar
docs/claude-stream-json.md Observed Claude Code stream-json protocol notes
tests/fixtures/            Sanitized real JSONL captures + fake CLI
```

## Key design

- **Providers**: everything above `agent/` speaks the provider-neutral `AgentEvent` stream and
  `Provider` trait; each provider module under `src/agent/` decodes its CLI output into
  `AgentEvent`s, encodes outbound lines, and loads its own history. `provider.rs` registers them
  (`Claude` today, `Pi` too).
- **Claude Code protocol**: `claude --print --verbose --input-format stream-json --output-format stream-json
  --include-partial-messages --permission-prompt-tool stdio`. The last flag is what makes the CLI
  ask us for approval via `control_request(can_use_tool)` (it is undocumented in `--help`). See
  `docs/claude-stream-json.md`.
- **Pi protocol**: `pi --mode rpc` with JSONL commands (`prompt` / `abort` / `get_state` /
  `get_available_models` / `set_model`) and session events (`message_update` deltas,
  `message_end`, `tool_execution_*`, `agent_settled`). Pi's built-in tools do not ask for
  per-call approval, so the approval bar is Claude-only. Sessions live in
  `~/.pi/agent/sessions/--<encoded cwd>--/*.jsonl` and resume with `--session <id>`.
- **Models**: opening the model selector requests the provider's catalog (Claude Code:
  `control_request` `list_models`; Pi: `get_available_models`) and switching sends the matching
  `set_model` request. The observed model is shown before a catalog is loaded; a model picked
  before the process exists is applied right after spawn.
- **Reactivity**: each timeline item owns a `Signal<ItemData>`; streaming tokens update only that
  one signal (`TextView` incremental markdown parsing) and never rebuild other rows. Only
  structural changes (appending an item) touch the item list.
- **List**: virtualized `list()` with `follow_end` sticky scrolling (scrolling up pauses following;
  returning to the bottom resumes it).
- **Permissions**: allow once / always allow for this session (by tool name, in memory) / deny;
  stopping denies any pending request before sending `interrupt`.
- **Resume**: the provider session id is saved to `state.json` (with its provider); the next send
  resumes it (`--resume <id>` for Claude Code, `--session <id>` for Pi) and history is replayed
  from the provider's own transcripts into the same item timeline.

## Not in the MVP (later)

Git worktree isolation, diff review panel, embedded terminal, multi-agent orchestration,
remote/mobile, attachments/images, model/permission-mode pickers, MCP management UI,
Windows/Linux support.
