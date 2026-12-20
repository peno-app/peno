# Native Agent IDE

A desktop Agent IDE built with [nsh](https://nsh.dev) (Rust native UI), inspired by Orca, with
Claude Code as its only agent. MVP goal: open a local folder, chat with the local `claude` CLI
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

Requires the `claude` (Claude Code CLI) installed and signed in. Tests use
`tests/fixtures/fake-claude.py` as a stand-in CLI (pointed to by `NSH_CLAUDE_BIN`) and never
invoke the real CLI.

## Layout

```
src/lib.rs                 Root component App (window, default size, provides the Store)
src/agent/protocol.rs      stream-json protocol: inbound event parsing + outbound JSON
src/agent/runtime.rs       Child process: spawn claude, write stdin, read stdout line by line
src/agent/reducer.rs       Event stream -> timeline items (pure data), emitted as fine-grained Changes
src/agent/history.rs       Read ~/.claude/projects/<cwd>/<session>.jsonl transcripts
src/state/mod.rs           Store: workspace/session/item signals, process management, permissions, notifications
src/state/persist.rs       state.json (workspaces and their Claude session ids)
src/ui/                    Custom title bar, sidebar, message timeline, composer, approval bar
docs/claude-stream-json.md Observed Claude Code stream-json protocol notes
tests/fixtures/            Sanitized real JSONL captures + fake CLI
```

## Key design

- **Protocol**: `claude --print --verbose --input-format stream-json --output-format stream-json
  --include-partial-messages --permission-prompt-tool stdio`. The last flag is what makes the CLI
  ask us for approval via `control_request(can_use_tool)` (it is undocumented in `--help`). See
  `docs/claude-stream-json.md`.
- **Reactivity**: each timeline item owns a `Signal<ItemData>`; streaming tokens update only that
  one signal (`TextView` incremental markdown parsing) and never rebuild other rows. Only
  structural changes (appending an item) touch the item list.
- **List**: virtualized `list()` with `follow_end` sticky scrolling (scrolling up pauses following;
  returning to the bottom resumes it).
- **Permissions**: allow once / always allow for this session (by tool name, in memory) / deny;
  stopping denies any pending request before sending `interrupt`.
- **Resume**: the `session_id` is saved to `state.json` at the end of each turn; the next send
  passes `--resume <id>` and history is replayed from Claude Code's own transcript into the same
  item timeline.

## Not in the MVP (later)

Git worktree isolation, diff review panel, embedded terminal, multi-agent orchestration,
remote/mobile, attachments/images, model/permission-mode pickers, MCP management UI,
Windows/Linux support.
