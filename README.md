<p align="center">
  <img src="assets/logo.png" alt="Peno logo" width="160" />
</p>

<h1 align="center">Peno</h1>

<p align="center">
  A local Agent IDE built with <a href="https://nsh.dev">nsh</a> — Rust native UI, no Electron or WebView.
</p>

<p align="center">
  Claude Code · Pi · Codex · Qoder · CodeBuddy · Antigravity · Command Code · OpenCode · DeepSeek Harness · fx
</p>

Peno is inspired by Orca and drives local agent CLIs in workspaces, with streaming Markdown,
tool-call cards, approvals, attachments, session resume and a mobile remote-control app.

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
`codex`, `qodercli`, `codebuddy`, `agy`, `command-code`, `opencode`, `dsh` or `fx`. Tests never invoke the real
CLIs: they use the fake CLIs in `apps/desktop/tests/fixtures/`; `NSH_CLAUDE_BIN`, `NSH_PI_BIN`,
`NSH_CODEX_BIN`, `NSH_QODER_BIN`, `NSH_CODEBUDDY_BIN`, `NSH_ANTIGRAVITY_BIN`,
`NSH_COMMAND_CODE_BIN`, `NSH_OPENCODE_BIN`, `NSH_DSH_BIN` and `NSH_FX_BIN` override the executable paths.

## Mobile app

Use your phone to work in a project shared from your computer. The background `peno-daemon`
process runs the agents and owns session state, so you can close the desktop app after pairing
as long as the daemon and computer stay awake. You can close Settings after pairing.

### Pair a desktop

For a local development setup, see [Run on the iOS simulator](#run-on-the-ios-simulator).

1. Open or select a project on the desktop. In **Settings → Mobile test**, check the workspace,
   click **Create invitation**, then **Copy session invitation**. Keep the invitation private.
2. In **Connect desktop** on the phone, scan the QR code shown on the desktop with the system
   camera so the app opens automatically, or paste the invitation and tap **Connect**, within
   five minutes. Check that the codes on both screens match before confirming on both devices.
   The pairing is saved on both sides (the desktop pairing lives in `peno-daemon`); network drops
   reconnect automatically without a new invitation, and the daemon resumes a saved pairing when
   its workspace is still open. Closing the desktop app does not stop sessions or the link.
3. Open a session or choose an agent and tap **New session**. To send messages, the agent
   must be enabled and available on this computer, support approvals and be in **Ask** mode.
   Sessions in **Full access** mode cannot receive phone prompts.

### Work from your phone

- **Find a session.** Search by title or agent in the latest 96 non-archived sessions, with
  pinned sessions first. Open **More** in a conversation to rename, pin, archive or delete it.
- **Read live replies.** Scroll up to load earlier messages. Expand a thinking block or tool
  call for details, or copy a code block. The phone shows bounded tool output, not raw inputs.
- **Send and manage turns.** Queue up to eight text prompts during a turn. Use the sliders
  beside the input to change model, reasoning effort or permissions where supported. With an
  empty composer, tap **Stop** to interrupt the turn and deny any pending approval.
- **Attach photos or files.** Tap **+**, then **Choose photos** or **Choose files**. Review
  thumbnails, names and sizes, and remove individual items before sending. Send up to eight
  nonempty files of up to 10 MiB each, with or without text. Unlike text, attachments require
  an idle session. Progress changes to **Waiting for desktop confirmation** after upload.
  The conversation shows file names and sizes, not downloadable copies.
- **Handle approvals.** Allow once, allow for the session when offered, or deny. You can
  respond from either device. An approval already resolved elsewhere cannot be answered twice.

### Switch computers and recover a connection

Tap the workspace above the session list to open **My desktops**. Choose **Add desktop**
for another invitation or tap a saved computer to switch. Only one is active at a time.
Switching keeps the other pairings. Text drafts survive restarts; unsent attachments stay
in memory only. Both are separate for each computer and session.

When the connection drops, use **Retry now** or check **Show recent activity**. Returning
from the background refreshes the open conversation or session list. The app does not resend
prompts automatically. If a send was interrupted, check the conversation before retrying.

**Unpair current desktop** removes that pairing and its phone drafts after confirmation,
not the desktop sessions. If the relay is offline, also disconnect on the desktop. A new
invitation is required to pair again.

### Approval notifications

**My desktops** shows the relay address, whether it is official or self-hosted, system
notification permission and background push registration. Use **Open system settings**
where available to change permission.

Approval requests show a system notification on the phone when notifications are allowed;
tapping it opens that session. Background wakes use the relay's content-free APNs push, which
requires a signed iOS build and a relay configured with APNs credentials; without them the
phone can still notify while connected. Android FCM delivery is not implemented. Reopen the
app to sync if a background notification does not arrive. APNs delivery and Keychain behavior
still need a signed physical-iPhone run; simulator tests do not verify them.

### Run on the iOS simulator

From the repository root on macOS, run:

```sh
scripts/mobile-test
```

The script builds `peno-daemon`, then starts and verifies the desktop app before building and
starting the iPhone simulator app. It prints the pairing steps only after both app runners report
ready. It uses `wss://agent-relay.isaced.com/v1/ws` by default and does not start a local relay.
It selects an installed Rust 2024 toolchain and, if needed, downloads and verifies NSH 0.10.1 for
Apple silicon. At least 8 GiB of free disk space is required for the native builds; the script
checks this before starting.

The script preserves its test daemon directory across runs so the phone can resume the same
pairing and reuse its sent image cache. Unpair explicitly to remove the saved link.

NSH's verbose build output is streamed to the terminal so you can see crate compilation and
runner startup; the full output is also saved under `.nsh/mobile-test/`. The script confirms iOS
launch through the simulator's app process because NSH does not print a separate iOS ready line.
Keep the terminal open; press `Ctrl+C` to stop both app runners.

The script skips iPhone Duo simulators, even if already booted. To choose a different simulator
by name or UDID, run `NSH_TEST_DEVICE="iPhone 17 Pro" scripts/mobile-test`.
For manual startup, build the background daemon with
`cargo build --manifest-path daemon/Cargo.toml --bin peno-daemon`, then run `nsh run --target macos`
from `apps/desktop/` and `nsh run --target ios` from `apps/mobile/`. The desktop spawns
`daemon/target/debug/peno-daemon` on startup (or uses `NSH_DAEMON_BIN`); the daemon owns the
agent processes, session state and persistence, relay host, saved pairing and reconnect loop,
while the desktop window connects to it over local loopback IPC. Desktop and phone apps default to the official relay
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

Run the transport and mobile suites with a local relay on `127.0.0.1:8080`:

```sh
cargo test --manifest-path apps/peno-relay-probe/Cargo.toml --test sessions -- --include-ignored --test-threads=1
cargo test --manifest-path apps/mobile/Cargo.toml -- --include-ignored
```

Mobile tests cover migration of a saved pairing, two-computer switching and draft isolation,
local notifications, file picker cancellation and upload through an injected fake picker.
The cross-client e2e test also stages and sends a multi-chunk fake file. The suites do not
validate physical-device Keychain, background permissions or remote push delivery. On macOS,
with the development app installed in a booted iPhone simulator, run the following from the
repo root to exercise the desktop settings UI headlessly against the simulator app. It relaunches
the app and supplies a one-use invitation without touching the system clipboard:

```sh
NSH_TEST_SIMULATOR="your-simulator-udid" scripts/desktop cargo test --test e2e mobile_test_with_ios_simulator -- --ignored
```

## Desktop features

- **Workspaces** — open local folders; search, rename, collapse; built-in, uploaded or GitHub
  avatar icons; running/attention badges; per-workspace settings.
- **Agents** — Claude Code, Pi, Codex, Qoder, CodeBuddy, Antigravity, Command Code, OpenCode, DeepSeek Harness, fx; agent selector for new sessions, model
  switching (including mid-session), thinking-effort levels where supported.
- **Mobile remote control** — see [Mobile app](#mobile-app) for pairing, desktop switching,
  conversation controls, attachments, notifications, tested limits and platform status.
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
apps/desktop/src/state/    Client mirror of daemon state, drafts/dialogs, and UI-local preferences
apps/desktop/src/ui/       Title bar, sidebar, chat timeline, composer, approval bar, settings
apps/desktop/tests/        e2e.rs end-to-end flow through the daemon using fake CLIs (tests/fixtures/)
daemon/src/agent/          Provider adapters, reducer, process runtime and detection
                           (claude, pi, codex, qoder, codebuddy, antigravity, commandcode, opencode, dsh, fx) + shared acp/
daemon/src/state/          Authoritative workspaces, sessions, timeline, approvals, persistence, mobile views
daemon/src/api/            Command dispatch and the single-threaded session engine
apps/mobile/               NSH Rust client for multiple saved desktops, shared sessions, attachments and relay diagnostics
apps/peno-chat-presentation/  Shared process grouping, action summaries and en/zh chat labels
apps/peno-relay-probe/     Shared relay transport, diagnostics and encrypted foreground links
daemon/                    Rust session/agent daemon, relay link, saved pairing, reconnect and local IPC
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
- The daemon owns agent processes, session metadata (workspaces, provider session ids, titles,
  agent settings, automations, bots), `state.json` persistence and provider transcripts;
  the desktop mirrors daemon snapshots and sends commands for user actions.

## Roadmap

The [architecture guide](docs/architecture.md#mobile-app) describes the daemon/session split,
mobile link and relay. Other planned work: git worktree isolation, diff review panel, embedded
terminal, multi-agent orchestration, MCP management UI, Windows/Linux desktop support.
