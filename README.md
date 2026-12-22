# Native Agent IDE

A desktop Agent IDE built with [nsh](https://nsh.dev) (Rust native UI, no Electron or WebView),
inspired by Orca. It drives local agent CLIs — Claude Code, Pi, Codex, Qoder and CodeBuddy — in
workspaces, with streaming Markdown, tool-call cards, approvals, attachments and session resume.

## Run and test

Run these from `apps/desktop/` (or use the `scripts/desktop` wrapper from the repo root):

```sh
scripts/desktop nsh run                      # launch the desktop app (AppKit window on macOS)
scripts/desktop cargo test                   # unit tests + tests/e2e.rs against fake CLIs
scripts/desktop nsh test                     # same as above plus the App.test.tsx TSX smoke test
scripts/desktop nsh check                    # cargo check + TypeScript type check
scripts/desktop nsh package --target macos   # package the app
```

At least one supported CLI must be installed and signed in: `claude` (Claude Code), `pi`,
`codex`, `qodercli` or `codebuddy`. Tests never invoke the real CLIs: they use the fake CLIs in
`apps/desktop/tests/fixtures/`; `NSH_CLAUDE_BIN`, `NSH_PI_BIN`, `NSH_CODEX_BIN`, `NSH_QODER_BIN`
and `NSH_CODEBUDDY_BIN` override the executable paths.

## Mobile relay test (NSH + Rust)

For a one-command desktop + iOS simulator setup, run this from the repo root:

```sh
scripts/mobile-test
```

If NSH 0.10.1 is missing, the script downloads the official macOS Apple silicon release and verifies it against the SHA-256 digest published in GitHub release metadata before installing it. It also selects the newest installed Rust toolchain that supports the desktop and mobile Rust 2024 manifests.

It builds the desktop daemon and launches the desktop app and an iPhone simulator.
Both apps default to `wss://agent-relay.isaced.com/v1/ws`. The script does not build,
start or check a local relay.

1. Open or select a project on the desktop. In **Settings → Mobile test**, check the workspace,
   click **Create invitation**, then **Copy session invitation**. Keep the invitation private.
2. In **Connect desktop** on the phone, scan the QR code shown on the desktop with the system
   camera so the app opens automatically, or paste the invitation and tap **Connect**, within
   five minutes. Check that the codes on both screens match before confirming on both devices.
   The pairing is saved on both sides (the desktop pairing lives in `daemond`); network drops
   reconnect automatically without a new invitation, and reopening the desktop app resumes a
   saved pairing when its workspace is still open.
3. Open a session, or tap **New session** and send a prompt. The phone shows recent text and
   live replies. Only available Ask-enabled agents can receive prompts; approvals can be
   resolved on the phone or the Mac. Full access and agents without an approval gate are
   read-only. Settings can close, but the desktop must stay running.
4. Tap the workspace at the top of Sessions to open **My desktops**. **Add desktop** keeps the
   current pairing. Select a saved computer to reconnect without a new invitation. One desktop
   is active at a time. Check relay support and notification permission here. **Unpair current
   desktop** clears this phone's drafts for that pairing and attempts remote revocation. If the
   relay is offline, also disconnect on the desktop. Pair again with a fresh invitation.

Approval requests show a system notification on the phone when notifications are allowed;
tapping it opens that session. Background wakes use the relay's content-free APNs push, which
requires a signed iOS build and a relay configured with APNs credentials; without them the
phone still notifies while connected.

Keep the terminal open; press `Ctrl+C` to stop both app runners. Logs are written under `.nsh/mobile-test/`.

When more than one iPhone simulator is booted, choose one explicitly with
`NSH_TEST_DEVICE="iPhone 17 Pro" scripts/mobile-test` (a simulator UDID also works).
For manual startup, build the background daemon with
`cargo build --manifest-path daemon/Cargo.toml --bin daemond`, then run `nsh run --target macos`
from `apps/desktop/` and `nsh run --target ios` from `apps/mobile/`. The desktop spawns
`daemon/target/debug/daemond` when sharing starts (or uses `NSH_DAEMON_BIN`); the daemon owns
the relay host, saved pairing and reconnect loop, while the desktop window connects to it over
local loopback IPC. Desktop and phone apps default to the official relay
(`wss://agent-relay.isaced.com/v1/ws`); override it in the Relay address field or with
`NSH_RELAY_URL`. For optional local diagnostics, run `go run ./cmd/relayd` from `relay/`
and select `ws://127.0.0.1:8080/v1/ws` on both the Mac and simulator. A physical phone
needs a reachable `wss://host/v1/ws` address with a valid certificate.

**Diagnostics only:** on the phone, **Test connection only** opens the self-test and the
original **Desktop test**. Expand **Connection diagnostics only** on the desktop and use
**Start test** for a diagnostic invitation (`test1:`) and its QR code; it cannot replace a
`chat1:` invitation.
These disposable probes exchange only random packets, never sessions. A successful probe
closes its sockets; it cannot grant access. Session links instead use [session v1](protocol/frames.md).

With the local relay running, exercise both headless UIs with fake providers:
`scripts/desktop cargo test --test e2e mobile_sessions_share -- --ignored`.

Run `cargo test` in `apps/relay-probe/` and `apps/mobile/`. With the local relay running, use
`cargo test --test relay -- --include-ignored` in `apps/mobile/` for a live self-test. On macOS,
with the development app installed in a booted iPhone simulator, run the following from the
repo root to exercise the desktop settings UI headlessly against the simulator app. It relaunches
the app and supplies a one-use invitation without touching the system clipboard:

```sh
NSH_TEST_SIMULATOR="your-simulator-udid" scripts/desktop cargo test --test e2e mobile_test_with_ios_simulator -- --ignored
```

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
- **System menu (macOS)** — Settings (⌘,), New Session (⌘N), Open Folder (⌘O), session and
  workspace actions, and theme/language choices with live check marks.

## Layout

```
apps/desktop/src/lib.rs    Root component App (window, Store context)
apps/desktop/src/agent/    Provider-neutral AgentEvent/Provider trait, reducer, process runtime;
                           per-provider modules (claude, pi, codex, qoder, codebuddy) + shared acp/
apps/desktop/src/state/    Store: workspaces, sessions, timeline items, approvals, drafts, persistence
apps/desktop/src/ui/       Title bar, sidebar, chat timeline, composer, approval bar, settings
apps/desktop/tests/        e2e.rs end-to-end flow using fake CLIs (tests/fixtures/)
apps/mobile/               NSH Rust client for shared desktop sessions and relay diagnostics
apps/relay-probe/          Shared relay transport, diagnostics and encrypted foreground links
daemon/                    Planned Rust local daemon (see docs/architecture.md)
relay/                     Go WebSocket relay for integration (see relay/README.md)
protocol/                  Protocol spec, Rust/TS relay v1 control types and fixtures
tests/                     Cross-process tests, including the relay binary smoke test
scripts/desktop            Run a command inside apps/desktop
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
