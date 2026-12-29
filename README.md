<h1 align="center">
  <img src="assets/logo.png" alt="Peno logo" width="64" valign="middle" /> Peno
</h1>

<p align="center">
  A local Agent IDE built with <a href="https://nsh.dev">nsh</a> — Rust native UI, no Electron or WebView.
</p>

<p align="center">
  Claude Code · Pi · Codex · Qoder · CodeBuddy · Antigravity · Command Code · OpenCode · DeepSeek Harness · fx
</p>

Peno is a desktop Agent IDE. It puts your local agent CLIs in one workspace UI
with streaming Markdown, tool-call cards, approvals, attachments and session resume — and lets
you continue the same sessions from your phone.

- **Use the agents you already have.** Run local CLIs with your existing subscriptions and
  project environments; nothing is uploaded to a hosted agent service.
- **Close the window, keep the session.** The background daemon owns agent processes and state,
  so running turns do not stop when the desktop app is closed.
- **Leave the desk.** Pair a phone to watch live sessions, send prompts or attachments, and answer
  approvals wherever you are.

## Features

- **Workspaces** — open local folders; search, rename and collapse workspaces; built-in, uploaded or
  GitHub-derived icons; running/attention badges; per-workspace settings.
- **Agents** — all ten supported CLIs; choose the default agent for new sessions and switch models
  or reasoning effort, including mid-session.
- **Chat** — streaming Markdown with code blocks and copy buttons, thinking blocks, collapsible
  tool calls, and token/speed/context-usage indicators.
- **Composer** — per-session drafts, file attachments via picker, drop or paste, `@` file mentions,
  and `/` commands merged from local commands, skills and provider commands.
- **Approvals** — allow once, allow for the session when offered, or deny; stopping a turn denies
  any pending approval.
- **Sessions** — automatic seed titles with optional AI refinement, rename, regenerate title,
  delete, pin/archive and resume from provider history.
- **Settings** — detect, enable and configure local agent CLIs, choose the default agent/model, and
  set theme and language.
- **Updates** — packaged desktop builds (macOS arm64/Intel, Windows x64, Linux x64) check for
  signed releases on launch and from Settings → About, verify the manifest signature and archive
  checksum, then install and restart. Android APKs check their signed mobile feed on launch and
  from Devices → About, then hand off to the system installer.
- **Mobile remote control** — pair a phone to watch live sessions, send prompts and attachments,
  answer approvals and switch between multiple desktops, over a relay or an opt-in LAN direct
  connection.

## Get started

Peno targets macOS (AppKit), Windows and Linux desktops. A supported agent CLI must be installed and signed in:
`claude`, `pi`, `codex`, `qodercli`, `codebuddy`, `agy`, `command-code`, `opencode`, `dsh` or
`fx`.

Build the daemon once, then start the desktop app:

```sh
cargo build --manifest-path daemon/Cargo.toml --bin peno-daemon
scripts/desktop nsh run
```

Package the desktop app with:

```sh
scripts/desktop nsh package --target macos
```

The daemon owns agent processes and session state. The desktop UI connects to it over local IPC,
so closing the desktop window does not stop running turns.

## Mobile remote control

Pair once from the desktop app:

1. Choose **Remote** in the left sidebar and click **Generate pairing code**. The phone can access
   all open project workspaces. Keep the pairing code private.
2. On the phone, open **Connect desktop** and tap **Scan pairing QR code** to scan with the in-app camera
   (or import a QR screenshot from Photos). You can also scan the QR with the system Camera or any
   other QR scanner — the `peno://` link opens Peno automatically — or paste the pairing code and
   tap **Connect**. Finish within five minutes.
3. Verify that the codes shown on both devices match, then confirm on both.

To add a second computer later, open **My desktops → Add desktop → Scan pairing QR code**. The simulator
has no camera, so use **Choose from Photos** with a screenshot of the desktop QR code on it.

The desktop can then be closed; `peno-daemon` keeps the sessions and link alive as long as the
daemon and computer stay awake. Enable **Keep computer awake** in Remote to
prevent idle sleep while remote control is enabled (the screen can still turn off; closing a
laptop lid still sleeps). Network drops reconnect automatically without a new pairing code.

**LAN direct:** turn on **LAN access** in Remote to start the daemon's private
network listener (TCP 6769) and include local endpoints in new pairing codes alongside the selected
connection route. The phone pairs over LAN first when reachable, then enrolls the relay fallback over
the same one-time code using the already-confirmed SAS. If LAN is unavailable it pairs through the
relay and saves the direct endpoints for later. If relay registration fails while LAN access is on,
the daemon still creates a direct-only pairing code so LAN pairing does not depend on the relay.
Direct connections still use the same Noise end-to-end encryption and SAS verification.

From the phone you can:

- Browse and search sessions, rename, pin, archive or delete them.
- Watch live replies, load earlier messages, and expand thinking or tool-call details.
- Send prompts (queue up to eight while a turn is running), change model/effort/permissions where
  supported, stop a turn, and answer approvals.
- Attach up to eight photos or files up to 10 MiB each; attachments require an idle session.
- Switch between saved desktops from **My desktops**. Drafts, notifications and connections are
  kept per computer.

Phone prompts use the same agent and permissions as the desktop session. Any enabled, available
agent can receive prompts, including in **Full access** mode. The phone warns when actions can run
without approval and asks before enabling **Full access**. If an agent is unavailable, you can
still read its history. Approval notifications use the relay's content-free APNs wake; Android FCM
is not implemented yet.

For simulator, relay and mobile development setup, see [docs/development.md](docs/development.md).

## Development

Run the desktop commands from the repository root:

```sh
scripts/desktop nsh check     # cargo check + TypeScript type check
scripts/desktop cargo test    # unit tests + e2e tests against fake CLIs
scripts/desktop nsh test      # Rust tests + App.test.tsx smoke test
```

Daemon tests live under `daemon/`:

```sh
cargo test --manifest-path daemon/Cargo.toml
```

Tests never invoke real agent CLIs; they use fake CLIs from the shared root `tests/fixtures/` directory
(provider contract fixtures live there too). See [docs/development.md](docs/development.md)
for fixture overrides, mobile/relay test setup and the full repository layout.

```
apps/desktop/              NSH desktop UI and daemon client
apps/mobile/               NSH mobile remote-control app
apps/peno-chat-presentation/  Shared process grouping, action summaries and en/zh chat labels
apps/peno-link/            Link v2 shared identity, pairing, E2EE session, relay/direct/LAN
                           discovery codecs
daemon/                    Agent harnesses, session state, local IPC and Link v2 host
relay/                     Go WebSocket relay for integration
protocol/                  Protocol spec, Rust/TS contracts and fixtures
scripts/desktop            Run a command inside apps/desktop
docs/architecture.md       Architecture, process boundaries and protocol decisions
docs/development.md        Local development, mobile simulator and testing guide
```

## Roadmap

The [architecture guide](docs/architecture.md) describes the daemon/session split, relay protocol
and mobile link. Planned work includes git worktree isolation, diff review, an embedded terminal,
multi-agent orchestration and MCP management UI.
