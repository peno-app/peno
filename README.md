# Native Agent IDE

A desktop Agent IDE built with [nsh](https://nsh.dev) (Rust native UI, no Electron or WebView),
inspired by Orca. It drives local agent CLIs — Claude Code, Pi, Codex, Qoder and CodeBuddy — in
workspaces, with streaming Markdown, tool-call cards, approvals, attachments and session resume.

## Run and test

```sh
nsh run                      # launch the desktop app (AppKit window on macOS)
cargo test                   # unit tests + tests/e2e.rs against fake CLIs
nsh test                     # same as above plus the App.test.tsx TSX smoke test
nsh check                    # cargo check + TypeScript type check
nsh package --target macos   # package the app
```

At least one supported CLI must be installed and signed in: `claude` (Claude Code), `pi`,
`codex`, `qodercli` or `codebuddy`. Tests never invoke the real CLIs: they use the fake CLIs in
`tests/fixtures/`; `NSH_CLAUDE_BIN`, `NSH_PI_BIN`, `NSH_CODEX_BIN`, `NSH_QODER_BIN` and
`NSH_CODEBUDDY_BIN` override the executable paths.

## Features

- **Workspaces** — open local folders; search, rename, collapse; built-in, uploaded or GitHub
  avatar icons; running/attention badges; per-workspace settings.
- **Agents** — Claude Code, Pi, Codex, Qoder, CodeBuddy; agent selector for new sessions, model
  switching (including mid-session), thinking-effort levels where supported.
- **Chat** — streaming Markdown with highlighted code blocks and copy buttons, thinking blocks,
  tool-call cards, token/speed/context-usage indicators.
- **Composer** — per-session drafts, attachments via paperclip/drag-drop/paste, `@` file
  mentions, `/` slash commands (local commands merged with provider commands).
- **Approvals** — allow once, always allow for the session, or deny; stopping denies pending
  requests first.
- **Sessions** — auto seed titles from the first message (optional AI refinement), inline rename,
  regenerate title, delete, resume from provider history.
- **Settings** — detect and enable/disable local agent CLIs, choose the default agent, theme and
  language.

## Layout

```
src/lib.rs                 Root component App (window, Store context)
src/agent/                 Provider-neutral AgentEvent/Provider trait, reducer, process runtime;
                           per-provider modules (claude, pi, codex, qoder, codebuddy) + shared acp/
src/state/                 Store: workspaces, sessions, timeline items, approvals, drafts, persistence
src/ui/                    Title bar, sidebar, chat timeline, composer, approval bar, settings
tests/e2e.rs               End-to-end flow using fake CLIs (tests/fixtures/)
docs/architecture.md       Target architecture: Rust daemon, Go relay, protocol, mobile
docs/claude-stream-json.md Observed Claude Code stream-json protocol notes
```

## Design notes

- Everything above `src/agent/` speaks the provider-neutral `AgentEvent` stream and `Provider`
  trait; each provider decodes its own CLI protocol and history format.
- Timeline items own fine-grained signals, so streaming deltas update only the affected node;
  the message list is virtualized with `follow_end` scrolling.
- Session metadata (workspaces, provider session ids, titles, agent settings) is saved in
  `state.json`; provider transcripts are loaded for resume/history.

## Roadmap

The planned split into a Rust local daemon, Go relay and mobile client (phone remote control) is
described in `docs/architecture.md`. Not yet implemented: git worktree isolation, diff review
panel, embedded terminal, multi-agent orchestration, MCP management UI, Windows/Linux desktop
support.
