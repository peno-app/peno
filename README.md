# Native Agent IDE

A desktop Agent IDE built with [nsh](https://nsh.dev) (Rust native UI), inspired by Orca, with
Claude Code, Pi, Codex, Qoder and CodeBuddy as agents. MVP goal: open a local folder, chat with the local agent CLI
(streaming Markdown with syntax-highlighted code blocks, language headers and copy buttons, tool-call cards, permission approval, stop, session resume, model switching)
— all rendered natively, with no Electron or WebView.

## Run and test

```sh
nsh run                      # launch the desktop app (AppKit window on macOS)
cargo test                   # protocol/reducer/persistence unit tests + tests/e2e.rs (fake CLI)
nsh test                     # same as above plus the App.test.tsx TSX smoke test
nsh check                    # cargo check + TypeScript type check
nsh package --target macos   # package the app
```

Requires any of `claude` (Claude Code CLI, or `NSH_CLAUDE_BIN`), `pi` (Pi coding agent, or
`NSH_PI_BIN`), `codex` (Codex CLI, or `NSH_CODEX_BIN`) and `qodercli` (Qoder CLI, or
`NSH_QODER_BIN`) and `codebuddy` (CodeBuddy CLI, or `NSH_CODEBUDDY_BIN`) installed and signed in.
Each workspace has a configurable icon: a built-in icon, a locally uploaded image copied into the
app data directory, or the GitHub repository/owner avatar discovered from its `origin` remote
(also refreshable from the workspace icon picker). The sidebar has a search box that filters
workspaces and sessions, and a header button to collapse or expand all workspaces (collapsed state is
saved in `state.json`). Each workspace row also has a `⋯` More button that opens a dropdown menu
(rename the workspace, open its settings/icon picker, collapse or expand its sessions, or
collapse/expand all workspaces); custom names are saved in `state.json`. Collapsed workspace rows
show an attention/running badge when any session needs approval or is working, and each session row
has a `⋯` actions menu (rename the session inline, regenerate the title with a tool-free one-shot
provider call, copy session ID when saved, delete session).
Session rows show relative last-activity time; automatic titles (derived locally from the first
user message, with no model call; the session menu can regenerate one on demand) and custom session
titles, their source and timestamps are saved in `state.json`.
The composer has an Agent selector (Claude Code / Pi / Codex / Qoder / CodeBuddy), shown only until the first message of a new
session is sent, a Model selector listing the current agent's models (switchable at any time,
including mid-session), and a Thinking effort selector for agents that expose reasoning levels
(Claude Code `--effort`, Pi `set_thinking_level`, Codex per-turn `effort`, Qoder `reasoning_effort`
and CodeBuddy `thought_level` ACP config options). Each session keeps its own draft; files can be attached with the paperclip
button, drag-and-drop or paste (image previews, size/type limits and duplicate checks), `@` opens a
workspace file mention menu, and `/` opens a slash-command menu merging local commands (`/help`,
`/context`, `/clear`, `/model`) with commands advertised by the provider. Local commands run in the
composer without starting a turn; attached text/file paths are added to the prompt and images are
sent as image blocks where the provider protocol supports them. The composer's bottom status strip
shows the workspace Git branch (or detached commit) on the left — click to copy — and current
context usage as a ring plus percentage on the right when the provider reports a token count and
context window, next to a token generation speed chip (live estimate while streaming, last turn's
output tokens per second at rest) whose tooltip summarizes per-session token totals, cached tokens,
average/peak speed and cost; each finished turn's footer also shows its output token count and speed. The Settings panel (title bar "Settings") probes the local machine for installed
agent CLIs (`claude`, `pi`, `codex`, `qodercli`, `codebuddy`, honoring the `NSH_*_BIN` overrides), shows the detected list
with a refresh action, and lets each agent be enabled or disabled. Disabled (or undetected) agents
are filtered out of the composer's Agent selector. The panel also lets you pick the default Agent
for new sessions (falling back to an available agent if it is disabled or undetected), and has an
off-by-default "Refine session titles with AI" switch that makes one lightweight tool-free call
after a session's first completed reply to improve its seed title; choices are saved in `state.json`. Tests
use `tests/fixtures/fake-claude.py`, `tests/fixtures/fake-pi.py`, `tests/fixtures/fake-codex.py`,
`tests/fixtures/fake-qoder.py` and `tests/fixtures/fake-codebuddy.py` (both ACP wrappers run the
shared `tests/fixtures/fake-acp.py`) as stand-ins and never invoke the real CLIs.

## Layout

```
src/lib.rs                 Root component App (window, default size, provides the Store)
src/agent/events.rs        Provider-neutral AgentEvent / TurnFinished / Usage
src/agent/provider.rs      Provider trait + registry (kind, launch args, wire encoding, history)
src/agent/detect.rs        Local CLI detection (PATH + NSH_*_BIN overrides)
src/agent/runtime.rs       Generic child process: spawn, write stdin, read stdout line by line
src/agent/reducer.rs       AgentEvent stream -> timeline items, emitted as fine-grained Changes
src/agent/acp/             Shared ACP (Agent Client Protocol) lines + adapter
src/agent/claude/          Claude Code provider: stream-json protocol, adapter, history loader
src/agent/pi/              Pi provider: RPC JSONL protocol adapter, session history loader
src/agent/codex/           Codex provider: app-server JSON-RPC adapter, rollout history loader
src/agent/qoder/           Qoder provider: `qodercli --acp`, ACP adapter, ~/.qoder history loader
src/agent/codebuddy/       CodeBuddy provider: `codebuddy --acp`, ACP adapter, ~/.codebuddy history loader
src/state/mod.rs           Store: workspace/session/item signals, context usage, process management, permissions, notifications
src/state/composer.rs      Per-session draft, attachments, / and @ triggers, workspace file index
src/state/git.rs           Read the workspace's Git branch / detached commit from .git/HEAD
src/state/persist.rs       state.json (workspaces and their provider session ids)
src/ui/                    Custom title bar, sidebar, message timeline, composer, approval bar, settings
docs/claude-stream-json.md Observed Claude Code stream-json protocol notes
tests/fixtures/            Sanitized real JSONL captures + fake CLI
```

## Key design

- **Providers**: everything above `agent/` speaks the provider-neutral `AgentEvent` stream and
  `Provider` trait; each provider module under `src/agent/` decodes its CLI output into
  `AgentEvent`s, encodes outbound lines, and loads its own history. `provider.rs` registers
  Claude Code, Pi, Codex, Qoder and CodeBuddy.
- **Claude Code protocol**: `claude --print --verbose --input-format stream-json --output-format stream-json
  --include-partial-messages --permission-prompt-tool stdio`. The last flag is what makes the CLI
  ask us for approval via `control_request(can_use_tool)` (it is undocumented in `--help`). See
  `docs/claude-stream-json.md`.
- **Pi protocol**: `pi --mode rpc` with JSONL commands (`prompt` / `abort` / `get_state` /
  `get_available_models` / `set_model`) and session events (`message_update` deltas,
  `message_end`, `tool_execution_*`, `agent_settled`). Pi's built-in tools do not ask for
  per-call approval, so no approval bar appears for Pi. Sessions live in
  `~/.pi/agent/sessions/--<encoded cwd>--/*.jsonl` and resume with `--session <id>`.
- **Codex protocol**: `codex app-server` over stdio JSONL (initialize / initialized, then
  `thread/start` or `thread/resume`, `turn/start` carrying the model override, `turn/interrupt`,
  `model/list`). Server requests `item/commandExecution/requestApproval` and
  `item/fileChange/requestApproval` become the approval bar and are answered with JSON-RPC
  decisions (`accept` / `decline`); thread items stream as tool cards (shell / apply_patch).
  Threads resume with `thread/resume <threadId>` and history is read from
  `~/.codex/sessions/YYYY/MM/DD/rollout-*-<threadId>.jsonl`.
- **Qoder protocol**: `qodercli --acp --permission-mode auto` over stdio ACP JSON-RPC
  (`initialize`, `session/new` or `session/load`, `session/prompt`, `session/cancel`,
  `session/set_model`, `session/request_permission`). `session/new` returns the model catalog
  and permission modes; tool approvals use ACP permission options. History lives in
  `~/.qoder/projects/<encoded cwd>/*.jsonl`; `--acp` resumes via `session/load`.
- **CodeBuddy protocol**: `codebuddy --acp --permission-mode default` over stdio ACP; `session/new`
  returns models/modes/configOptions and may emit `config_option_update`/`available_commands_update`
  before the response (the adapter buffers by session id); tool approvals use ACP
  `session/request_permission` with legacy option-kind normalization (`allow`/`reject`); history
  lives in `~/.codebuddy/projects/<encoded cwd>/*.jsonl` (encoding strips the leading `/`).
- **Models**: opening the model selector requests the provider's catalog (Claude Code:
  `control_request` `list_models`; Pi: `get_available_models`; Codex: `model/list`; Qoder/CodeBuddy:
  the `session/new` response) and switching sends the matching `set_model` request (Codex carries the
  model on the next `turn/start`). The
  observed model is shown before a catalog is loaded; a model picked before the process exists is
  applied right after spawn. Model entries and turn results may carry a `context_window`
  (Claude's `modelUsage.*.contextWindow`, Pi/Codex/ACP catalog fields), which powers the
  composer's context usage ring alongside the latest turn's token usage.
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
