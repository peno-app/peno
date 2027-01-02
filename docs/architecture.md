# Peno Architecture

> Status: current implementation and target architecture, 2026-12-25.
> The background `peno-daemon` process owns agent subprocesses, authoritative session/workspace
> state, persistence, approvals, automations, bots, skills and the Link v2 session host. The
> desktop UI is a local-IPC client that mirrors daemon snapshots into NSH signals and sends
> commands; drafts, dialogs and window state stay in the UI. Phone commands and snapshots
> dispatch directly against the daemon engine, so turns keep running and remote control remains
> available when the desktop app is closed. The standalone [Go relay](../relay/README.md) and
> [Link v2](../protocol/frames.md) can be tested independently with simulated endpoints.

## Goals

- Keep everything that works today: native desktop UI, ten local agent CLIs (Claude Code, Pi,
  Codex, Qoder, CodeBuddy, Antigravity, Command Code, OpenCode, DeepSeek Harness, fx), streaming timelines, approvals, session resume,
  workspaces.
- Let agents keep running when the desktop window is closed.
- Let a phone remote-control the same sessions: watch streams, send prompts, answer approvals.
- Prefer a direct LAN connection when the phone and daemon share a network, while the relay
  remains the zero-config pairing, remote fallback and push path.
- Make the UI replaceable: desktop and mobile are both clients of the same daemon protocol.
- Offer an official hosted relay with zero setup, and allow self-hosted relays with the same
  relay binary. The relay must never be able to read session content.
- No accounts required for the MVP.

## System overview

The table describes the target split. For the current division of responsibilities, see
[Mobile app](#mobile-app).

| Layer | Process | Tech | Responsibility |
|---|---|---|---|
| Desktop UI | `apps/desktop` | NSH mixed mode: TSX shell over Rust state and bridge modules | Rendering, interaction, local view preferences. Client of the daemon; owns no agent or session state. |
| Mobile UI | `apps/mobile` | NSH mixed mode: TSX shell over Rust state and bridge modules (iOS/Android) | Remote session UI, desktop selection, drafts, attachments, approvals and notifications. |
| Local daemon | `daemon` | Rust, reusing the existing agent/state code | Spawns and supervises harness processes, normalizes events, owns sessions, approvals, persistence, workspaces/attachments, local IPC, Link v2 pairing, relay links, an opt-in LAN direct listener, E2EE and pairing identity. |
| Relay | `relay` | Go static binary + SQLite | Link v2 relay control v2, offer/device registration, connection splicing, frame forwarding, APNs push (optional capability). Never parses business frames. |

Design principles:

- **The daemon outlives the UI.** Closing the window or quitting the desktop app does not stop
  agents. State lives in the daemon, never in a window. This is what makes phone remote control
  possible at all.
- **The UI is only a client.** Desktop and mobile speak the same application protocol to the
  daemon. If NSH fails validation, desktop can switch to pure Swift without touching the daemon.
- **Two transports, one encrypted session.** Daemon and phone speak Link v2 over either an
  outbound relay WSS connection or an opt-in LAN direct listener (`ws://…/v2/link`). Both use the
  same persistent host/phone identities, Noise KKpsk0 session and application frames; the relay
  only splices and forwards opaque ciphertext, so it sees minimal routing metadata.
- **LAN direct is opt-in and private-only.** The daemon starts its direct listener only when LAN
  access is enabled in desktop **Remote** (TCP 6769 unless
  `NSH_PENO_DIRECT_PORT` configures another port), accepts private/CGNAT addresses only, and still
  encrypts and mutually authenticates every connection with Noise. mDNS discovery only supplies
  candidates; it never authenticates a host.
- **Same relay binary for hosted and self-hosted.** Official relay = the same binary with hosted
  config, APNs credentials, monitoring and backups. Self-hosters run the same binary with their
  own config.
- **No accounts to start.** Pairing uses a one-time code plus public-key pinning. Accounts, if
  ever added, are an official-relay feature (billing/quotas); the protocol does not depend on them.

## Stack and language decisions

> **UI migration (2027-01-01 proposal, TSX cutover on `refactor/tsx-ui` 2027-01-02):** both UI apps
> now ship TSX shells over app-owned Rust nshm crates at each app root, keeping the daemon, protocol
> and relay unchanged. The `ext/` crate move and `theme.json` merge remain follow-up work; see
> [UI migration to TSX](ui-tsx-migration.md) and
> [UI TSX performance report](ui-tsx-performance.md).

| Component | Choice | Why |
|---|---|---|
| Local daemon | **Rust** (not Go) | Reuse `src/agent/` (10 providers + shared ACP + reducer + history loaders) and the process/approval/persistence logic in `src/state/`. Only 1 of 25 files in `src/agent/` touches `nsh_`, so the extraction is mostly pure Rust; `tokio` is already a dependency; existing `tests/fixtures` fake CLIs and golden JSONL become daemon contract tests. A Go daemon would mean rewriting the agent layer and maintaining Go/Rust/TS type copies. |
| Desktop UI | **NSH mixed mode (TSX shell)** | TSX screens edit and rebuild without recompiling the crate. Rust keeps the daemon client (UDS/named pipes and framing that NSH's JS `net` module cannot do) and all authoritative view state, and exposes it to TSX through `src/bridge/`. `src/ui` holds helpers/models/formatting, native menu/theme and tests; no Rust UI components are registered in `src/lib.rs`. |
| Relay | **Go** | Blind forwarding is I/O-bound and needs no E2EE work. Goroutine per connection plus bounded channels makes backpressure straightforward. Stdlib gives TLS/autocert, HTTP/2 for APNs and net/http routing. Pure-Go SQLite (`modernc.org/sqlite`) with `CGO_ENABLED=0` gives a truly static binary and trivial cross-compilation. Keeps the public-facing service small, auditable and isolated from the agent codebase. Rust relay only makes sense if a single language is a hard requirement. |
| Protocol types | **Shared Rust crate** + hand-synced TS | Daemon, desktop and the NSH mobile test use `protocol/rust` directly. `protocol/ts` mirrors the contract for TypeScript consumers. The relay only needs the thin envelope/control layer and must not depend on the business-frame schema. `protocol/frames.md` is the spec; `protocol/fixtures/` golden frames keep implementations in sync. |

The key split: **Rust for anything that touches agent protocols, session state or UI; Go only for
the relay; TypeScript for the parallel protocol contract.**

## Directory layout

```
peno/
  apps/
    desktop/                # NSH desktop UI; only UIs live under apps/
      App.tsx, app/          # TSX entry: lib/, ui/ (shared controls), features/, shell/
      src/                  # client state, src/bridge/ (TSX API), ui/ helpers/menu/theme and tests; no Rust UI screens
      tests/                # existing e2e.rs + fixtures/ (in-process/desktop tests)
      Cargo.toml
      Cargo.lock
      nsh.json
      tsconfig.json
      App.test.tsx
    mobile/                 # foreground workspace sessions and diagnostics
    peno-ui/                     # shared TSX design-system controls (NSH mixed mode)
    peno-chat-presentation/      # shared process grouping, action summaries and en/zh chat labels
    peno-provider-icons/         # shared bundled provider SVG marks and ID lookup (no wire icons)
    peno-link/                   # Link v2 identity, pairing, session primitives and transport codecs
  daemon/                   # Rust local daemon (owns agents, sessions and persistence)
    src/
      agent/                # harness adapters (10 providers), shared acp/, runtime, quota adapters
      state/                # Store/session runtime, approvals, workspaces/settings, composer, bots,
                            # automations, git, quotas, mobile views and state.json persistence
      api/                  # single-thread engine loop and command dispatcher (`api::dispatch`)
      local/                # daemon endpoint/token file, bounded JSONL helpers, spawn/connect client
      server.rs             # local loopback TCP IPC server
      link/                 # Link v2 host: relay links, LAN direct listener, pairing, device keys
      env_overrides.rs      # per-launch environment overrides passed from local IPC (never global env)
    Cargo.toml
  relay/                    # Go relay, blind forwarder
    cmd/relayd/             # Entrypoint and config loading
    internal/
      control/              # envelope/control codec, handshake, limits
      pairing/              # offers, device registration, pairing and revocation
      splice/               # connection splicing, forwarding, backpressure
      push/                 # APNs push (optional capability)
      store/                # SQLite schema, migrations, admin queries
    go.mod
  protocol/
    frames.md               # Human-readable Link v2 spec: identities, relay/direct transport, app frames
    rust/                   # Rust types: Link v2 control/direct frames + application frames
    ts/                     # TypeScript contract and conformance checks
    fixtures/               # Golden frames for conformance tests across Rust/Go/TS
  docs/
    architecture.md         # This document
    claude-stream-json.md
  tests/                    # Cross-process integration tests (unit/in-process tests live with code)
  scripts/                  # Build, packaging, service installers, dev helpers
  README.md
```

Rationale:

1. **`apps/` holds the UIs plus small shared client crates** (`peno-link` for the Link v2 session
transport and `peno-chat-presentation` for shared presentation/label rules). Daemon and relay are
peers at the root: independent processes, independent builds, independent deploys. Split by
process boundary, not by feature.
2. **Existing tests move with the code.** `tests/e2e.rs` resolves fixtures via
   `CARGO_MANIFEST_DIR/tests/fixtures`, so `e2e.rs` and `fixtures/` must move to
   `apps/desktop/tests/` when `Cargo.toml` moves. Root `tests/` is then free for cross-process
   suites.
3. **Desktop and phone share the same daemon engine thread.** Desktop local IPC calls go through
   `api::dispatch` on the single engine thread (`api/engine.rs`); phone Link commands enter through
   `state::mobile` on the same engine `Store`, so both use the same session/send/approval paths.
   Both also share model/skill catalogs and pure rules from daemon state or
   `peno-chat-presentation` rather than maintaining client copies.
4. **`workspace/` and `settings/` are part of the daemon**, because sessions, file mentions,
   attachments and provider detection must be consistent across clients.
5. **`protocol/` is split by audience.** Envelope/control messages are shared by daemon, relay and
   clients; app frames are only between UI and daemon and are never parsed by the relay.
6. **`harness/` means one subpackage per provider.** Protocol quirks stay sealed inside adapters,
   which expose only normalized events. Adding a provider = adding a subpackage; the session layer
   does not change. Its brand mark is added once as `assets/<provider_id>.svg` in
   `peno-provider-icons` and embedded locally by both UIs, never sent over Link v2; a daemon catalog
   parity test fails when `ProviderKind` and the bundled marks drift.

## Current repo to target mapping

| Today | Target |
|---|---|
| `src/lib.rs`, `src/ui/`, `src/i18n.rs` | `apps/desktop/src/` (UI stays; state becomes a daemon client) |
| `src/agent/*` (providers, reducer, events, runtime, detect) | `daemon/src/agent/` and `daemon/src/settings/` |
| `src/state/` (`store`/`types`, `events`, `chat`, `permission`, `settings`/`catalog`, `mobile`, `workspaces`, `git`, `sessions`, `titles`, `persist`) | Split into `daemon/src/session/`, `approval/`, `api/`, plus client state in `apps/desktop` |
| `src/state/persist.rs` (`state.json`) | Daemon persistence with a migration from `state.json`; UI-local preferences stay local |
| `tests/e2e.rs`, `tests/fixtures/` | `apps/desktop/tests/` during Phase 0; fixtures reused as daemon harness contract tests |
| `nsh.json`, `tsconfig.json`, `Cargo.toml`, `Cargo.lock`, `App.test.tsx` | `apps/desktop/` |

## Delivery phases

### Phase 0 — Repository restructure (no behavior change)

1. `git mv src/ Cargo.toml Cargo.lock nsh.json tsconfig.json App.test.tsx apps/desktop/`.
2. `git mv tests/e2e.rs tests/fixtures apps/desktop/tests/` and fix path assumptions.
3. Update `.gitignore` (`.nsh/` per app, `target/`, Go binaries, `*.db*`, `.DS_Store`), README
   commands (run `nsh ...` from `apps/desktop` or via `scripts/`), and add `scripts/` wrappers.
4. Create `daemon/`, `relay/`, `protocol/` with READMEs only; write `protocol/frames.md` skeleton.
5. Verify: `cargo test`, `nsh check`, `nsh test`, `nsh package` all work from `apps/desktop`, and
   the app runs unchanged.

### Phase 1 — Rust daemon extraction and desktop cut-over (local only)

**Status:** Implemented. Agent harnesses and process supervision live in `daemon/src/agent`;
authoritative state, persistence, workspace/settings ownership, approvals, mobile views and the
command dispatcher live in `daemon/src/state` and `daemon/src/api`. The desktop store is a
snapshot/command client over authenticated loopback IPC; provider/golden fixtures are daemon
tests and e2e runs through the daemon. Closing the desktop window leaves the daemon and running
turns alive.

1. Create the daemon crate; move `src/agent/` in as the harness layer; extract session,
   approval, persistence and process supervision from `src/state/`.
2. Add `api/` and `local/` (local IPC over loopback TCP with token auth in a 0600 endpoint file).
   Define app frames + envelope in `protocol/rust` and `frames.md`.
3. Desktop becomes a daemon client: connect/subscribe/command; daemon-owned state; UI-local
   preferences stay in the UI; migrate existing `state.json` (workspaces, sessions, titles,
   agent settings) into daemon persistence.
4. Adapt e2e tests to run through the daemon; keep provider/golden-JSONL tests as daemon tests.
5. Exit criteria: all ten providers pass e2e through the daemon; closing and reopening the
   desktop window does not interrupt a running turn; approvals still work; NSH kill-criteria
   benchmarks still pass. Relay is not involved yet.

### Phase 2 — Relay, pairing and remote control

**Status:** Implemented: the Go relay, Link v2 one-time mutually confirmed pairing and resume
over relay and opt-in LAN direct transports, direct-only pairings, session commands, timeline
snapshots, approval handling, foreground push registration and bounded attachment upload. Session
commands and snapshots dispatch in the daemon over daemon-owned sessions, including while the
desktop app is closed; broader production operations remain planned.

**Link v2:** The single target wire protocol is specified in
[`protocol/frames.md`](../protocol/frames.md) and mirrored by `protocol/rust` and `protocol/ts`
with golden fixtures in `protocol/fixtures/`. It replaces the earlier relay control v1 and
foreground sessions v1 envelopes with persistent host/phone identities, `peno://pair?v=2`
invitations, [relay control v2](../protocol/frames.md#relay-control-v2) and an opt-in
[LAN direct transport](../protocol/frames.md#direct-transport) using the same Noise session.
Development state from v1 is discarded rather than migrated; runtime migration proceeds against
the Link v2 contract.

1. Build the Go relay: control envelope, pairing, splice/backpressure, store, push capability,
   config, deployment docs and self-host kit.
2. Build daemon `link/`: device keys, E2EE, pairing QR + SAS, multiple relay connections,
   reconnect/resync, push trigger requests.
3. Add desktop pairing UI: show QR, show/confirm SAS, list paired phones, revoke.
4. Tests: pairing expiry/rate limits, splice, backpressure/coalescing, reconnect/resync, E2EE
   fixtures, revocation, self-host smoke via Docker Compose.
5. Exit criterion met: the mobile client pairs through an official or self-hosted relay or an
   opt-in LAN direct connection, watches a session stream, sends text and attachments, and
   answers approvals while the daemon remains running. Still pending: broader production
   operations.

### Phase 3 — Mobile app

- **Implemented:** system-camera and in-app QR pairing links (plus photo-library QR import),
  saved desktop switching, session management,
  live conversations, approvals, queued text, photo and document uploads, foreground resync,
  local notifications, iOS Keychain storage and APNs wake handling.
- **Remaining:** Android Keystore and FCM integration, physical-device verification of
  permissions, background delivery and native interactions.
- **Exit criteria:** daily-use remote control with reliable reconnect and resync, including
  background notifications on supported builds. See [Mobile app](#mobile-app).

## Local daemon design

### Harness integration (observed 2026-12-20/21)

| Provider | Launch | Transport | Session topology | Approvals | History / resume |
|---|---|---|---|---|---|
| Claude Code | `claude --print --verbose --input-format stream-json --output-format stream-json --include-partial-messages --permission-prompt-tool stdio --permission-mode default|acceptEdits|auto|bypassPermissions` | stdin/stdout JSONL | One process per session | `control_request(can_use_tool)`; `AskUserQuestion` answered through `updatedInput.answers` keyed by question text | `~/.claude`, `--resume <id>` |
| Pi | `pi --mode rpc --extension <permission-gate.ts>` | stdin/stdout JSONL commands + events | One process per session; needs a process pool and reaping | Injected permission-gate extension intercepts `tool_call`, prompts via `ctx.ui.select`, and blocks on `extension_ui_request` / `extension_ui_response` | `~/.pi/agent/sessions/...`, `--session <id>` |
| Codex | `codex app-server` (thread policy: Ask = `on-request` + `read-only` + `approvalsReviewer: user`; Auto = `on-request` + `workspace-write` + `approvalsReviewer: auto_review`; Full access = `never` + `danger-full-access`) | JSON-RPC 2.0 over JSONL | One process, many threads; list/resume supported | Native server-initiated requests: accept / acceptForSession / decline / cancel; blocking `item/tool/requestUserInput` (and legacy `tool/requestUserInput`) questions with `experimentalApi: true`, answered as `{answers: {id: {answers: [...]}}}`; async `request_user_input_async` question metadata on `agentMessage` items | `~/.codex/sessions/...`, `thread/resume` |
| Qoder | `qodercli --acp --permission-mode default` | ACP JSON-RPC over stdio | ACP `session/new` or `session/load` | ACP `session/request_permission`; questions via `elicitation/create` form (advertised `elicitation.form` capability) | `~/.qoder/projects/...` |
| CodeBuddy | `codebuddy --acp --permission-mode default` | ACP JSON-RPC over stdio | ACP `session/new` or `session/load` | ACP `session/request_permission` (normalized options); `AskUserQuestion` arrives as a permission request with `rawInput.questions` (advertised `_meta["codebuddy.ai"].question`), answered via permission response plus `_codebuddy.ai/resolveInterruption` (also supports the legacy `_codebuddy.ai/question` extension request) | `~/.codebuddy/projects/...` |
| Antigravity | `agy acp` | ACP JSON-RPC over stdio | ACP `session/new` or `session/load` | ACP `session/request_permission`; questions via `elicitation/create` form (advertised `elicitation.form` capability, option `const` values returned) | `~/.gemini/antigravity-cli/brain/<id>/.system_generated/logs/transcript*.jsonl` (indexed by `cache/conversation_metadata.json`) |
| Command Code | `command-code acp` | ACP JSON-RPC over stdio | ACP `session/new` or `session/load` | ACP `session/request_permission` | `~/.commandcode/projects/<slug>/<id>.jsonl` |
| OpenCode | `opencode acp` | ACP JSON-RPC over stdio | ACP `session/new` or `session/load` | ACP `session/request_permission`; questions via `elicitation/create` form in 2.x (advertised `elicitation.form` capability) | `$XDG_DATA_HOME/opencode/opencode.db` (`session`/`message`/`part` or `session_v2`/`session_message`/`session_part`), legacy `storage/` JSON |
| DeepSeek Harness | `dsh --profile acp` | ACP JSON-RPC over stdio | ACP `session/new` or `session/resume` (no `session/load`) | ACP `session/request_permission` (no native modes; Ask + host-enforced Full access) | `$DSH_HOME/sessions/<encoded-cwd>/<id>/session.vN.jsonl(.zstd)` (v0–v4; subagent sessions skipped) |
| fx | `fx acp --permission-mode ask|auto|full-access` | ACP JSON-RPC over stdio | ACP `session/new` or `session/load` | ACP `session/request_permission` (native `ask`/`auto`/`full-access` modes through the `mode` config option) | `fx sessions --json` / `fx session <id> --json` (covers v1/v2 storage formats); resume via `session/load` |

Qoder, CodeBuddy, Antigravity, Command Code, OpenCode, DeepSeek Harness and fx share the ACP module. Any provider-specific behavior stays inside its adapter;
the session layer sees only normalized events (messages, tool calls, approval requests, file
changes, usage, titles). Inline images are normalized too: tool results may carry base64 images
(rendered in tool cards and the shared image viewer), history replay restores user and tool
images, and Claude/Pi/Qoder/CodeBuddy/Antigravity/Command Code/OpenCode/fx send image attachments as native image content blocks.

### Message queue and mid-turn steering

The daemon owns one in-memory prompt queue per session, shared by the desktop and the phone
(capacity 8; not persisted across daemon restarts or session deletion). Each entry carries its
full text and attachments; the legacy snapshot `queued: Vec<String>` field remains as a
display-text projection (attachment names when there is no text), while Link v2
`conversation.queued` carries `{id, text, attachment_count?}` entries plus optional `queue_paused`.
A global `follow_up_behavior` setting (`queue` by default or `steer`, persisted in
`state.json`) chooses what Enter/Send does while a turn is running. The desktop exposes it in
Settings -> General, and a queued row can be promoted to steer (or sent immediately when idle)
from the queue panel. Local composer commands still run immediately.

- While running with `queue`, `send_composer` enqueues and returns `Queued { id }`; a full queue
  returns `QueueFull` and leaves the draft untouched. When a turn ends, `drain_queued` sends only
  the head prompt as the next turn, so subsequent entries wait for their turn.
- With `steer`, the daemon checks provider capability, status (`WaitingPermission` falls back),
  slash commands, and whether another steer is pending/awaiting confirmation. Unavailable cases
  return `QueuedFallback { id, reason }` and enqueue instead. Provider wire support (verified
  against installed CLIs on 2026-12-26):
  - Claude Code 2.1.355: a user frame with top-level `"priority": "now"` interrupts the current
    request (`result` `error_during_execution`, empty result) and then answers the injected
    prompt in the same process/session. The daemon records the user bubble immediately and
    swallows that one expected interrupt `result` (`steer_interrupt_pending`) so the session
    stays running and the queue does not drain between the two results.
  - Codex 0.180.0: JSON-RPC `turn/steer` with `{threadId, expectedTurnId, input}` acknowledged by
    a response (`{turnId}` on success, JSON-RPC error when no active turn/invalid). Steering is
    injected into the active turn's next model step; the current streaming step is not preempted.
  - Pi 1.12.0: RPC `{"type":"steer","message":...,"images":[...]}` acknowledged by a `response`
    with `command: "steer"` (`data.disposition: "queued"`). Pi echoes the steered user message and
    continues with a new assistant message inside the same agent run, before `agent_settled`.
    Old Pi builds reply `Unknown command: steer`; the daemon then disables steering for that
    process and queues the message.
  - CodeBuddy 2.192.0 (verified on 2026-12-31): ACP `session/steer` with
    `{sessionId, contentBlocks}`, answered by `{steered: true}` or
    `{steered: false, reason: "idle"|"stale"}`. The message is injected before the next model
    request of the same turn, and the echoed `user_message_chunk` is ignored because the daemon
    records the bubble on acknowledgement. CLIs without the method report `Method not found` in
    `error.data.details`, which disables steering for that process.
  - The other ACP providers (Qoder, Antigravity, Command Code, OpenCode, DeepSeek Harness, fx)
    do not support steering and always fall back to the queue.
- Acknowledged steer requests are single-flight with a 5-second timeout or process exit treated as
  refusal: the prompt returns to the queue with a warning notice, and an idle unpaused session
  sends it immediately.
- Stop interrupts the active turn and pauses a non-empty queue (or pending steer) so nothing is
  auto-sent after stopping. `resume_queue`, promoting a row, or sending/queueing any new message
  clears the pause; the phone exposes the same Resume, edit/withdraw, remove and promote actions
  through `queue_actions`-gated commands. Pending acknowledged steers lock that row's edit/remove/
  promote actions on both clients until the provider settles; `can_steer`/`steering_id`/
  `steer_interrupts` drive the phone's Send now/Steer now/Interrupt & steer labels. On ack success the attempted entry is removed from the
  queue and the user bubble is appended; editing a queue row withdraws it back into the composer.
- Desktop UI: the composer send slot switches its icon and label between Send, Queue, and Steer
  with a mode tooltip (Claude steer warns that it interrupts the current reply); an empty draft
  while running swaps the same slot for a matching icon-only Stop button. The queue panel
  shows the first three entries with attachment names and long-text expansion; each row keeps
  Send now/Steer now visible and reveals Edit/Remove icon actions on hover or keyboard focus.
  The phone projects the shared queue as a separate list with a count and a non-interrupting hint
  and substitutes its send icon with the queue glyph while running; each entry has Send now,
  Edit (text-only entries) and Remove actions, and a paused queue shows a Resume row. Older
  daemons without `queue_actions` keep the read-only string queue display.

### Local agent installation and launch settings

Each agent header in Settings → Agents toggles an inline editor across its full width, except
for the independent enable switch or install action. On Unix and Windows, the desktop can install
allowlisted npm packages into isolated user prefixes under `~/.local/share/peno/agents` without
administrator privileges or overwriting existing files. Unix publishes the expected executable
in `~/.local/bin`. Windows moves the verified prefix into `<command>/` and discovers only its
`<command>.cmd` shim after explicit overrides and existing commands, preserving the shim's relative
`node_modules` layout without symlinks or editing PATH. For Antigravity and
Vercel fx on supported Macs and Linux hosts, the desktop fetches the same official archives as
the vendor installers, checks SHA-512 or SHA-256 respectively, and publishes only the named
executable without running a remote shell script or editing shell profiles. Other platforms
retain official guides. Installation jobs are local to the desktop app and survive closing Settings;
no remote installation command is exposed. The existing `refresh_agents` call confirms detection
and preserves the current default and disabled choices. Sign-in stays with the CLI.

The editor has Command, Arguments and Environment fields.
Detected agents (or agents given an explicit command) also show a Thinking level field when the
provider/model catalog exposes reasoning effort options. Commands and arguments are parsed as
literal tokens without a shell, environment values accept `KEY=VALUE` entries (single-line
space-separated or one per line), and everything is persisted per provider under `agent_launch` in `state.json`. Overrides apply to session
processes and model-catalog probes; an explicit command also makes an undetected agent
selectable. Explicit environment values replace provider fallback values for the same key, and
the configured Thinking level seeds new sessions and provider switches. Settings → Agents also
uses one composite select for the default agent, model and thinking level, plus a separate
per-provider default permission select (`default_permission_modes` in `state.json`); the default
permission seeds new sessions and provider switches, while unsupported modes fall back to the
provider default (Auto where offered, otherwise Ask). There is no automatic
third-party wrapper detection; Antigravity sends ACP `gemini-api-key` authentication only when
`GEMINI_API_KEY` comes from the environment or the launch override.

### Model catalog cache

Model catalogs are cached per provider and shared by Settings, new sessions and restored sessions,
instead of living only on each session process. A standalone probe lists the catalog without
starting a session: Codex skips `thread/start`/`thread/resume`, and ACP providers use a throwaway
`session/new` (never `session/load`, so history is not replayed); providers that persist probe
sessions (OpenCode) delete them afterwards with ACP `session/delete`; DeepSeek Harness has no delete
and every `session/new` persists, so its catalog probe launches with a temporary `--patch` redirecting
session persistence out of the user's history. DeepSeek Harness also exposes models as grouped
`configOptions` entries with JSON-tuple ids, and its child environment strips `DSH_PERMISSION_MODE` so
chat permissions flow only through ACP. fx keeps `session/new` in memory until the first prompt, so
its probe leaves no persisted session; it opts into `_meta.fx.configOptionUpdates` during
`initialize`, strips `FX_PERMISSION_MODE`/`FX_MODEL`/`FX_EFFORT` from the child environment and
aligns the launch mode with `--permission-mode`. Its binary is verified through the `--help` marker
`Fast, native coding agent for the terminal.` (fail-closed), since `fx --version` only prints a
bare version and unrelated tools may share the name. Listings reported by live session
processes write back to the shared catalog. New and restored sessions seed from the catalog
immediately; sessions that already listed their own live catalog keep it.

The cache is persisted in `state.json` under `agent_model_catalogs`. Freshness is provider-aware:
dynamic catalogs (`Pi`, `Codex`, `OpenCode`) expire after 15 minutes, `CommandCode` and
`Antigravity` after one hour, and stable local CLIs after six hours. The input stamp is a sha256
digest over the detected binary path, launch command/arguments/environment (so secrets never enter
`state.json` or snapshots), and relevant provider config files/directories (for example Pi's
`~/.pi/agent/models.json` and extensions, Codex config/models cache, OpenCode config, and Claude
settings); it also tracks CLI version. New and switched sessions select that agent's configured
default model from Settings, else the provider-reported default model in the catalog (ACP current
model, the model Claude's `default` row resolves to, Codex `isDefault`, Pi's active state model);
when none is known they keep the provider default. Cached catalogs carry a schema revision so
entries stored before new default metadata exist are re-probed once. Changing launch overrides or
the CLI version triggers a debounced background re-validation; the daemon also re-validates cached
catalogs once a minute so long-lived instances notice TTL expiry and config-file changes without a
picker opening. Each probe carries a generation and its starting stamp: results from a superseded
probe or from a configuration that changed mid-probe are discarded, and live session listings
advance the generation so an older probe cannot overwrite them.

A probe that lists nothing keeps the previous listing on display, records its error, and backs off
exponentially from 30 seconds up to 15 minutes; a later success, configuration change, or explicit
refresh clears the backoff. `refresh_agent_models { provider, force }` (desktop Settings/picker
Refresh models, and the phone `refresh_models` command) forces a probe and bypasses TTL/backoff,
updating shared-catalog sessions including their live lists. Picker open uses the non-forced path:
cached models show immediately and only stale/changed providers probe in the background.

All desktop agent and model selectors — Settings defaults, bot/automation editors and the
composer — use one `agent_model_picker` component in `ui/pickers.rs`, with presentation flags
for the composite popover, form fields and the settings default selector. In a draft,
the composer's combined picker previews one agent at a time. An icon rail and the
agent's titled model list scroll independently. Search filters agents and their cached models;
explicitly browsing an agent can request its catalog without changing the session. Choosing a
model, thinking level or the agent's default commits the provider. Once the session starts, only
its own model list remains. Each model row's trailing affordance and hover flyout choose that
model's thinking level. The flyout prefers the hovered half of the model row, or the right for
the trailing button, and flips to fit the screen. The row's chevron always points right.
A level applies model and effort together through `set_session_model_effort` (or updates
effort alone when the model is already active). Effort levels are remembered per model in the session (`effort_by_model`, keyed by
`<provider>:<model key>`, with `null` recording an explicit Default), persisted with the
non-draft session in `state.json` and restored across restarts. Models whose effort configuration
follows the active model (Qoder, CodeBuddy, Command Code, OpenCode, DeepSeek Harness, fx) are probed lazily
when their flyout opens; an empty probe hides the affordance. When the catalog advertises each
model's effort choices directly (CodeBuddy's `_meta.effortOptions`), those populate the flyout
before the model is selected. Unavailable remembered ids fall back
to the agent default or the model/provider default instead of being sent.

### Session permission modes

Every session carries a provider-neutral permission mode (`ask`, `accept-edits`, `auto`, or
`full-access`), persisted in `state.json` (`permission_mode`) and chosen from the composer's
bottom-left selector. Only modes a provider advertises are shown (the per-session catalog can
narrow further from the agent's handshake); switching to Full access asks for a native
confirmation first.

- **Ask:** every provider asks through its approval protocol; "Always Allow for Session"
  keeps a per-session tool allow-list.
- **Accept edits:** the agent approves file edits automatically while other tools still ask.
- **Auto (default):** the agent decides safe actions itself and asks only for riskier ones.
  Providers that do not offer Auto (Command Code, OpenCode, DeepSeek Harness) fall back to Ask.
- **Full access:** Claude launches with `--permission-mode bypassPermissions`; Codex uses
  `approvalPolicy: never` + `sandbox: danger-full-access`; Qoder, CodeBuddy, Antigravity and Command Code keep
  their ACP transport and resolve access through their native modes, while OpenCode keeps its ACP
  transport and host-enforces Full access by auto-answering permission requests (with the host
  auto-answer fallback if an agent does not advertise a full-access mode). Any pending request is
  auto-resolved when switching to Full access.

ACP agents advertise native permission-mode catalogs parsed from `session/new`, `session/load`,
`modes` and `configOptions` mode selects, and kept current by `config_option_update` /
`current_mode_update`. Provider modules own the raw mappings: Qoder maps to
`default` / `acceptEdits` / `auto` / `yolo`, CodeBuddy maps to `default` / `acceptEdits` / `auto` /
`fullAccess`, Antigravity maps to `default` / `acceptEdits` / `auto` / `yolo` (with
`bypassPermissions` accepted as a Full-access alias), and Command Code maps to `default` / `auto-accept` / `bypass` (with `plan` and `dont-ask` unoffered, and no mode
config option: switching falls back to `session/set_mode`); `dontAsk`, `plan` and
`bypassPermissions` are intentionally not offered as separate modes. fx maps `ask` / `auto` /
`full-access` through its `mode` config option (with `session/set_mode` as fallback), reports
`usage_update` (`used`/`size`/`cost`) for turn usage, supports inline images, and restores history
from `fx session <id> --json` while `session/load` replays are suppressed. Its catalog probe launches
with `--permission-mode auto` and never needs `session/delete`. OpenCode leaves its
`build`/`plan` agent `mode` config option unmapped (it selects primary agents, not permission
levels), so only Ask and Full access are offered and Full access is host-enforced. DeepSeek Harness
advertises no native permission modes over ACP, so it offers the same Ask + host-enforced Full access
pair. Command Code also
reports its context window through `usage_update` and packages `ask_user_question` as
an `allow_once`-only permission request rendered as dynamic choice buttons, which stays out of
Full-access auto-approval and the session allow-list. OpenCode
reports `usage_update` (`used`/`size`/`cost`) as the turn's context usage, buffers tool calls whose
`rawInput` arrives in a later `tool_call_update`, fills permission requests that omit `rawInput`,
and drops child-session updates tagged with `_meta["opencode/child-session"]`. Its model switch
writes the `model` config option, and titles are read from `opencode run --format json`. Switching
sends one serialized `session/set_config_option` for the mode config id (falling back to
`session/set_mode` when no config id is present). The desired mode persists immediately while the
runtime tracks the agent-reported mode, the in-flight request and pending reports: prompts wait
until the mode write settles, busy rejections retry after the turn ends, and rejected or downgraded
writes roll back to the reported mode with a notice. The host only auto-answers permission
requests for Full access once the agent confirms it (or when the provider does not advertise a
native Full-access mode, preserving the legacy fallback).

"Always Allow for Session" on a Claude approval forwards the CLI's
`permission_suggestions` as `updatedPermissions`; a session-scoped `setMode` suggestion
(for example `acceptEdits` after a Write request) updates the live CLI mode, the persisted session
permission mode and therefore the desktop selector and mobile options in sync. Resuming the
session launches the CLI with the persisted mode.

Claude and Codex apply the mode when a process starts, and also switch it live while the process
is running: Claude sends `control_request(set_permission_mode)` and Codex sends
`thread/settings/update` (`approvalPolicy`, `approvalsReviewer`, `sandboxPolicy`). A successful
live switch updates the launched mode in place, so the next message reuses the running process;
if a live switch is refused, the desired mode applies on the next spawn (the next message resumes
the session, same mechanism as launch-time effort). Claude refuses `bypassPermissions` on a
session it did not launch with, so switching to Full access respawns with
`--permission-mode bypassPermissions` (and a pending approval is auto-allowed). ACP switches in
place without a restart. Claude advertises all four modes, mapping them to `--permission-mode`
`default` / `acceptEdits` / `auto` / `bypassPermissions`. Codex advertises three modes (no Accept
edits), mapping Ask to `on-request` + `read-only` + `approvalsReviewer: user`, Auto to
`on-request` + `workspace-write` + `approvalsReviewer: auto_review`, and Full access to
`never` + `danger-full-access`. Qoder, CodeBuddy and Antigravity advertise the four provider
modes; Command Code advertises three (Ask, Accept edits, Full access), narrowed to what the
agent's ACP catalog exposes; OpenCode and DeepSeek Harness advertise two (Ask, Full access); fx
advertises three native modes (Ask, Auto, Full access). Pi has no native permission modes:
its selector stays hidden; the injected permission-gate extension asks before each tool call
through `ctx.ui.select`, which the app shows as dynamic approval options (including a
session-scoped tool allow-list inside the extension).

Multiple-choice prompts (Command Code `ask_user_question`, Qoder/Antigravity/OpenCode form
elicitation, CodeBuddy `AskUserQuestion` permission requests, Claude `AskUserQuestion`, Codex
`item/tool/requestUserInput` / `request_user_input_async` and Pi extension UI selects) use the
same pending bar as approvals but carry `kind: "question"` with `multi_select` and the
provider's options. The desktop renders one button per option (multi-select prompts toggle
choices and submit); the local IPC `respond_permission` call accepts
`{ "decision": "select", "options": [...] }` in addition to `allow_once` / `allow_always` /
`deny`. Multi-question batches are asked one at a time and the daemon accumulates answers until
the provider's response is sent. CodeBuddy's permission-wrapped questions answer the original
`session/request_permission` and, when answered, also send
`_codebuddy.ai/resolveInterruption` with the selected answers. Claude answers through
`control_response` with `updatedInput.answers` keyed by question text; Codex blocking questions
answer with per-question `{answers: [...]}` arrays, while Codex's async
`request_user_input_async` emits an `agentMessage` with `questions` metadata and its selected
answer is sent back as a new user message. ACP form elicitations return option `const` values
and skip free-text companion fields (`_other` / `_custom`), declining forms with no
choice-backed fields. Questions are never auto-answered by Full access or the tool allow-list;
DeepSeek Harness and fx expose no ACP question protocol (their `ask_user_question` is
unavailable or out of scope in ACP mode).

### Scheduled automations

Scheduled tasks run inside the daemon (`daemon/src/state/automations/`), which owns schedule
evaluation, cron scheduling logic and `automations.json` persistence and keeps running when the
desktop window is closed. `apps/desktop/src/state/automations/` re-exports the daemon's model and
schedule types for the UI (so cron previews cannot drift from the scheduler) and talks to the
daemon through RPC/snapshots.
`automations.json` in the app data directory stores definitions and up to 20 finished runs per automation
(atomic writes; missing or corrupt files load as empty). Schedules are canonical 5-field cron expressions
evaluated in an IANA timezone with `croner` plus `chrono-tz`; presets (hourly, daily, weekdays, weekly)
map to canonical cron. A 30-second interval tick advances `next_run_at` from the cron expression rather
than accumulating intervals. A due occurrence runs only when its automation has no active run and fewer
than three automation runs are in flight; otherwise it is recorded as skipped. Missed occurrences collapse
into the newest one: within the 30-minute grace window it runs once on startup/ticks, and beyond grace it
is recorded as skipped and the schedule advances. Unfinished runs from a previous process are marked
failed on load.

Each run creates a new session in the target workspace (automation name as a user title, origin recorded
on the session and persisted) and sends the prompt through the provider-neutral send path with the
automation's provider, model, effort, and permission mode. The run settles to succeeded/failed from the
existing turn-finished, spawn-failed, process-exit, and session-deleted hooks; pending approvals behave
like any other session and leave the run running. The sidebar's Automations entry switches the
main pane to the Automations page (sessions, new-session actions and workspace opens switch back
to chat) for creating, editing, toggling, running now, and inspecting history; run rows link back
to their
session. The page header exposes creation as an icon-only button, an empty list shows a centered
empty-state icon with its own create entry, and the create/edit form opens as a modal overlay above
the list instead of replacing it.

### Desktop interactive controls

Shared interactive controls live in `apps/desktop/src/ui/controls.rs`: `app_select` with
`select_trigger` and `OptionRow` for selects and custom option lists, plus `pill_button`,
`primary_button`, `ghost_button`, `panel_button`, `compact_button`, `icon_button`, `switch_control`,
`segmented_control`, provider icon tiles and field size tokens. Pill buttons use solid theme
primary/secondary fills instead of translucent glass so light and dark modes stay high-contrast.
Selects share popup, trigger, focus and row styling in Regular and Compact densities;
rich rows compose icons, descriptions, badges and a selection check. Composer action controls (the add,
permission and agent/model pickers) use the shared quiet trigger chrome: no border or fill at rest, a
border and subtle fill on hover, and the open state keeps the border with an accent tint. Pages use these
wrappers instead of restyling raw NSH selects, switches or segmented radios, and custom popovers
reuse `OptionRow` so option rows stay visually consistent with native selects.

Brand theme tokens live in `apps/peno-ui/theme.json`, named by each app's `nsh.json` `"theme"`; TSX classes
and the remaining Rust `theme()` reads share it. The fixed 76 pt
charcoal navigation rail (`rail-*`) is separate from the resizable directory and Settings
(`sidebar`); `sidebar_width` continues to store only the resizable region. Hiding it is local to
the window. Sessions, Schedule, Bots and Usage each have a searchable directory. Schedule and
Usage rows filter the corresponding pane by automation ID or provider without changing daemon
settings. Sessions and Bots reuse the conversation pane; bot rows open their single Home chat.
Remote opens a full-width main pane without a directory. Its pairing controller lives in the
window shell so invitations and device connections survive navigation. Only Settings opens a
secondary window. Provider marks use
`controls::provider_icon_view` or `controls::agent_icon_tile`. Both clients use tinted user messages,
plain agent replies, charcoal/ivory primary actions and small orange signals. See
`apps/desktop/DESIGN.md` and `apps/mobile/DESIGN.md` for the visual and interaction specifications.

### Process supervision and lifecycle

- The daemon spawns and owns every harness subprocess: stdin writes, line reading, stderr capture,
  exit/reap, stop/kill, and process-group cleanup. Dropping the last session handle closes stdin
  and gives the child two seconds to exit. A turn interrupt still uses the provider protocol.
  Windows starts each owned CLI or installer suspended, attaches it to a private kill-on-close
  Job Object, then resumes it. Closing the job before draining inherited pipes cleans up descendants.
  The desktop-launched daemon is deliberately outside these jobs.
- Pi's one-process-per-session topology requires a supervisor that tracks many children without
  leaking zombies; Codex shares one process across threads.
- **Daemon crash or restart:** in-flight turns are interrupted and marked as such; sessions remain
  resumable via their persisted provider session id. Stale child processes from the previous
  daemon instance are found and cleaned up on startup (pid/journal tracking).
- **Daemon as a login service:** separate binary installed to start at login (launchd LaunchAgent,
  systemd user unit, Windows service/startup task), with a single-instance lock. The desktop app
  may spawn it on demand during development, but remote control must work with the desktop app
  closed. Daemon and desktop app upgrade independently; the protocol handshake negotiates
  versions. The local IPC `welcome` frame includes a fingerprint of the daemon source tree; a
  mismatched debug desktop shuts the old daemon down and spawns the current binary automatically,
  while release builds surface a restart banner instead of accepting incompatible snapshots.
- **Host availability:** remote control works only while the host machine is awake and online.
  An opt-in daemon setting (`prevent_sleep`, default off) inhibits idle system sleep while
  enabled; the screen may still turn off, and closing a laptop lid still sleeps. The desktop
  exposes it as **Keep computer awake** in Remote. Windows uses a `PowerRequestSystemRequired`
  handle, released on disable or daemon exit; no display or away-mode request is made.

### State ownership

| Owner | State |
|---|---|
| Daemon | Workspaces, sessions, provider session ids, titles, timelines/reducer state, context/token usage, pending approvals, agent settings (detected/disabled/default, launch overrides, HTTP proxy), per-session drafts, attachment metadata and files, workspace file index, git branch, local API state |
| Client (desktop / mobile) | Theme, language, window geometry, sidebar width/layout, scroll position, transient input/menu state, drafts before debounce sync |

On desktop, `theme`, `language` and `sidebar_width` are persisted locally in NSH `Storage` (`state/ui_prefs.rs`); incoming daemon snapshots do not overwrite them. Daemon still accepts these fields in `state.json` for compatibility. Bots and automations create background sessions without mutating the user's currently selected workspace/session (only explicit `open_bot` / session-open navigation changes selection).

UI preferences stay on the device. Anything that must look the same from the phone and the
desktop lives in the daemon. Existing `state.json` fields are split along these lines; daemon-owned
fields are migrated once during Phase 1.

### Provider usage and quotas

The daemon owns provider usage cards (`quotas` in `StateSnapshot`). Quota adapters read existing
local sign-ins for Claude Code, Codex, Qoder, CodeBuddy, Antigravity, Command Code, OpenCode and
DeepSeek Harness (Pi and fx have no usage source); credentials are read in-process and never appear
in snapshots or logs. A background worker fetches the selected providers concurrently on startup
and every five minutes, honoring `Retry-After` for rate limits; opening the desktop Usage pane does
not trigger a refresh, while clients can still request an immediate refresh through `refresh_quotas`,
optionally scoped to one provider, and duplicate requests for providers already queued or in flight
are coalesced. Each refresh batch is bounded by `quota::REFRESH_TIMEOUT` (20 s, above the 15 s
HTTP/CLI timeouts): cards from a batch that has not reported back by the deadline transition from
`loading` to `error` with `timeout`, the in-flight slot is released for new refreshes, and late
worker output from the expired batch is ignored. The selected set defaults to providers whose agents
are enabled, so disabling an agent also drops its usage unless the user overrides it; the first
change through `set_quota_provider_enabled` freezes an explicit provider list in `state.json`
(`quota_providers`), and the effective list is exposed as `quota_enabled_providers` in snapshots.
Disabled providers are neither fetched nor shown, and in-flight results for a provider disabled
mid-refresh are discarded.
The selection is a discovery list, not a list of accounts. The daemon starts with no cards.
Adapters report a local sign-in from the worker before requesting usage; providers whose CLI
reports sign-in and usage together appear on receipt of the report. Only known accounts receive
loading cards. Desktop `quota_refreshing` covers discovery before any cards exist. Both clients
use `quotas` independently of CLI installation, display names and the new-session picker.
A signed-out result removes the card; an authenticated request failure does not.
Other failures keep the last successful windows and timestamp beside a provider-neutral error code so
the desktop can show stale data with a retry action instead of faking zeros. Provider quirks stay
inside each provider module (`daemon/src/agent/<provider>/quota.rs`); the desktop **Usage** pane
groups provider windows in a responsive table and all user-facing copy is localized through `src/i18n.rs`. The mobile
client reaches the same store through Link v2 application frames when `capabilities.quotas`
is set: `quotas` fetches the current `View::Usage` snapshot, and while connected the daemon
also pushes `View::Usage` (`reply: 0`) alongside the 160 ms snapshot tick whenever quota cards
change — independently of the session or directory subscription, so mobile can render an
slim horizontal usage chip strip at the top of Home (tapping a chip opens a detail sheet). `refresh_quotas` queues the same
coalesced refresh (`quota.pump` runs immediately on the engine thread). As a client-side safety net,
the mobile client also clears a stuck loading indicator after 22 s (`USAGE_LOADING_TIMEOUT`), marking
any locally `loading` cards as `timeout` with a retry action while keeping prior windows.

An optional daemon setting (`http_proxy`, with optional `http_proxy_bypass`, both persisted in
`state.json`) routes quota HTTP requests through an explicit `http`/`https`/`socks*` proxy and injects
the matching proxy environment variables into spawned agent CLI processes. Blank keeps system and
inherited proxy behavior; loopback always bypasses the explicit proxy.

### Model-switch dividers

The first message sent after a model change gets a divider above it (desktop and phone). Several
changes collapse into one, and changing back shows none. The first message of a session, effort
changes, steers and provider-side fallbacks add no divider. Provider transcripts do not record
dividers, so `state.json` keeps each one per session (`model_log`), anchored to the user message
below it by text and time; one whose message cannot be found on replay is dropped.

### Persistence and resync

- Daemon persistence is the authority for session metadata and settings. Provider native history
  files remain the source for past turns and are loaded lazily via `spawn_blocking` (never on the
  single-thread engine runtime); timelines are served from the daemon's in-memory normalized
  store and resync snapshots. Daemon JSON, backups, desktop migration and bot documents use exclusive
  same-directory temporary files with private access before writing (Unix `0600`; Windows protected
  current-user DACL on a volume with persistent ACLs). Replacement never deletes the destination first;
  migration uses no-clobber publication. Windows startup also restricts legacy JSON and backups.
  The store is compact `state.json` plus `automations.json`/`bots.json` in the canonical daemon directory
  (`NSH_PENO_DAEMON_DIR` or the platform `peno/daemon` dir). Desktop and standalone daemon resolve
  the same canonical directory; on first run desktop one-time copies a legacy `data_dir()/state.json`
  when the canonical one does not exist. Corrupt `state.json`/`identity.json` are moved aside to
  `.corrupt` before defaults/regeneration, `links.json` is mirrored to `links.json.bak` for recovery,
  and link save/removal failures are reported instead of silently dropped. SQLite remains an option
  for future long-term event-log/retention storage.
- Every session has a monotonic sequence number. Clients subscribe with `since_seq`; the daemon
  replies with a snapshot or the missed deltas. On any gap or reconnect the client requests a
  snapshot. Reliable frames are never dropped; droppable deltas may be dropped and recovered this
  way.

### Multi-client semantics

- Commands carry a client-generated request id; the daemon deduplicates and returns the result.
- An approval has one id and one resolution. The first valid response wins; the resolution is
  broadcast to all subscribed clients, and late responses get `already_resolved`.
- Session events are broadcast to all subscribed clients; each client owns its local view state.
- Approval policy lives in `approval/`. Remote clients may have a stricter policy than local ones
  (for example, the phone cannot grant "always allow" by default; configurable — see Open
  decisions).

### Local IPC and key storage

- Local API listens on `127.0.0.1` with an OS-assigned ephemeral TCP port and newline-delimited
  JSON frames (16 MiB maximum line length; oversized lines close the connection). The endpoint
  address and a fresh 32-byte bearer token are written atomically to `endpoint.json` with private
  access (`local/mod.rs`, `private_file.rs`); `Hello` must present that token before any RPC or subscription.
  Desktop reuses one request-id counter per RPC, sends environment overrides only when changed
  (stored in `env_overrides` for child process spawns, never mutating daemon process `std::env`),
  reconnects dropped subscriptions with bounded backoff and surfaces `daemon_error` while
  disconnected. Daemon publishes snapshots only when state is dirty and fans them out over a
  latest-wins `watch` slot per connection (slow clients coalesce instead of accumulating full
  snapshots); `CallResult` still carries the current snapshot for compatibility. Moving to UDS +
  peer credentials later is an optional hardening step.
- The daemon stores its persistent Link v2 host identity and per-relay bearer tokens in
  `identity.json` and the pairing registry in `links.json` with the same private access in its state
  directory. A relay bearer token is saved to `identity.json` immediately after relay
  registration, before pairing completes; a stale token retries registration on a fresh
  socket, and a `device_conflict` during registration rotates the local host identity so a
  previously registered `device_id` without its token cannot permanently block invitations. The phone stores its persistent identity, relay tokens and paired-host profiles in
  the device-only Keychain on iOS and app-private storage elsewhere. The relay only ever sees
  public keys and hashed bearer tokens; secret material is redacted from debug output and logs.

## Protocol

Single source of truth: `protocol/frames.md`, with `protocol/rust` (daemon, desktop, NSH mobile),
`protocol/ts` (TypeScript) and `protocol/fixtures/` (golden frames). Types are synced by hand
with the spec as arbiter; golden fixtures are run against every implementation so drift fails CI.
There is one wire version, Link v2 (`v: 2`); the relay, daemon and clients must speak it.
Incompatible versions produce an explicit error, not a hang. Development state from the earlier
v1 envelopes is discarded rather than migrated.

### Two layers

1. **Link control** — visible to the relay only on the relay transport. Persistent identity
   registration, offer registration/claim, relayed Noise handshake, confirmation, splice binding,
   push token registration/requests, unpair/revoke, capacity/limit errors and close codes. On
   the direct transport the same session establishment runs in direct frames between phone and
   daemon without relay involvement. The relay sees only the outer envelope fields (version,
   type, `droppable`, opaque routing identifiers) and ciphertext payloads; it never sees
   application content.
2. **Application frames** — end-to-end encrypted between daemon and client inside the Noise
   session, identical on relay and direct transports. Commands (send prompt, stop, respond to
   approval, rename, delete, subscribe), events (normalized agent events, timeline changes,
   approval requests/resolutions, session state, usage), snapshots and attachment transfer.
   The relay never parses these.

Application frames include `device_info`, `attachment_start`, `attachment_chunk` and
`send_attachments`; their size, order, integrity and temporary-storage rules are specified in
[Link v2 application frames](../protocol/frames.md#attachment-uploads).

### Reliability classes and batching

- **Reliable frames** (commands, approvals, messages, tool results, session state changes) must be
  delivered; if a client's send queue is full the relay disconnects it and the client resyncs.
- **Noise ciphertext frames are never droppable on the wire.** Noise `TransportState` decrypt
  nonces increment per message, so dropping or skipping an encrypted frame permanently desyncs
  the session; envelope `droppable` is ignored for session data frames and coalescing happens
  before encryption or inside encrypted payloads (see `protocol/frames.md`). A client whose
  bounded receive queue overflows is closed so it reconnects and requests a fresh snapshot.
- The daemon batches high-frequency deltas over a 16–50 ms window before pushing (never token by
  token). This protects remote links and any future TSX/QuickJS client bridge.
- Binary attachments (images/files from phone or desktop) are chunked with size limits and
  hashes; frames stay in the application layer and are E2EE. Limits and chunking live in
  `frames.md`.

## Pairing, device identity and E2EE

### Invitation payload

The daemon creates a Link v2 invitation URL:
`peno://pair?v=2&host=<host_id>&key=<host_public_key>&pairing=<pairing_id>&code=<code>&secret=<psk>[&relay=<url>][&direct=<url>...]`.
It carries the daemon's persistent host id and public key, a locally generated pairing id, a
one-time code, a 32-byte PSK and optional relay/direct endpoints. The desktop renders it as a QR
code and copyable text; the mobile app claims the `peno` URL scheme so the system camera can
open it. Clients validate every field after scanning and treat the link as untrusted input;
the whole URL is secret because it contains the code and PSK.

### Mutual authentication

- The phone pins the daemon's static public key from the invitation on every transport, and
  every Noise handshake uses that static key plus the invitation PSK. This stops the relay or a
  LAN attacker from impersonating the daemon.
- The daemon pins the phone's persistent static public key from the claim and both users compare
  and confirm the SAS on first pairing; resumes authenticate with the saved static keys and PSK
  without a prompt. "Desktop shows a final confirmation" means both devices compare the same
  short code.
- Pairing codes are single-use, expire after 5 minutes, and are rate-limited on the relay and on
  the direct listener; pending direct attempts also have connection, frame and timeout limits.
- Pairings are bound to the local `(host_id, phone_id, pairing_id)` identities and PSK, not to a
  relay URL. A pairing may carry relay credentials (for relay fallback and push) or be
  direct-only (LAN only, no relay fallback or push until re-paired with a relay). A daemon can
  hold multiple pairings and a phone can pair with several desktops; the mobile UI shows the
  endpoint/route and whether the pairing uses the official relay, a self-hosted relay or direct
  LAN only. The daemon serves every saved pairing concurrently on one shared authenticated host
  relay socket (or independent direct connections), keeps per-pairing session state, and reports
  the paired phones in the desktop remote-connection page with their phone-provided display
  names, optional phone model/OS metadata, optional desktop-side aliases and a derived
  connection phase (connected, connecting, retrying, unreachable, or pairing invalid) backed by
  retry count, last-online time, transport and last failure. A phone's system default
  device name only upgrades toward more descriptive values and never downgrades to generic
  placeholders; a user-set custom name is reported separately with `set_device_name` (after the
  host advertises `capabilities.device_name`) and is kept apart from the system default, so it can
  be renamed or cleared at any time. Each device can be
  disconnected, retried, or re-paired independently.

### E2EE requirements (locked in `frames.md`)

- Suite: `Noise_KKpsk0_25519_ChaChaPoly_SHA256` with persistent static keys and the per-pairing
  PSK. The handshake prologue binds `peno-link-v2`, the transport (`relay` or `direct`),
  `host_id`, `phone_id` and `pairing_id`, preventing cross-transport reflection.
- Mutual authentication as above; fresh ephemeral keys per connection with no resumed Noise
  state; AEAD for every application frame; encrypted `peno-link-v2:ready` exchange after
  handshake.
- Sequence numbers and replay protection inside the encrypted payload; the relay cannot reorder,
  drop or inject reliably-delivered frames without detection.
- Key rotation/rekeying and clean revocation remain required; removing a pairing revokes it on
  its relay and closes matching direct sessions.

### Revocation and trust model

- Unpair from either side removes that pairing locally, removes it on the relay and closes its
  active splices; an active session carries the encrypted `unpair` application frame over relay
  and direct transports alike, so a phone-initiated unpair reaches the desktop over LAN direct
  too, and direct-only pairings unpaired offline are cleared locally on that device until
  removed on the other. The persistent device identity and its bearer token remain for other
  pairings. Lost phone: revoke its relay tokens and remove its pairings on the daemon; the next
  relay or direct connection is rejected. Self-hosted admins get an admin CLI for the same
  operation.
- E2EE protects content from the relay (official included) and from LAN observers on the direct
  transport. The relay still sees metadata: IP addresses, connection times, frame sizes and
  which devices are paired. mDNS advertises only host id, port, version and display name on the
  local network while LAN access is enabled. Official relay logs are minimized and retention
  documented; self-hosting is the way to avoid even relay metadata.

## Relay design (Go)

### Implementation

- Stdlib `net/http` + a lightweight WebSocket library (`coder/websocket`); no web framework.
  TLS via built-in `autocert` or a Caddy/reverse-proxy front. HTTP/2 comes from stdlib for APNs.
- SQLite via a pure-Go driver (`modernc.org/sqlite`) with `CGO_ENABLED=0`; single-writer access,
  schema migrations, documented backups. Single instance at MVP (SQLite); hosted scale-out to
  Postgres later if needed.
- Deployment: single static binary + systemd, Docker image and Compose file, health endpoint.

### Forwarding, backpressure and reconnect

- Cap every connection's send queue. When full: coalesce/drop frames marked `droppable` in the
  envelope; for reliable frames, disconnect and let the client resync. Never let one slow client
  consume memory.
- Cap frame size, connections per device and per IP; add idle/read timeouts.
- WebSocket ping/pong for liveness; reconnect with the device token and re-splice; application
  sequence numbers detect gaps and trigger snapshot resync (daemon is authoritative).

### Control plane

- Link v2 persistent device registration (`host_id`/`phone_id` + public key, relay-issued bearer
  token), host-generated pairing offers (`pairing_id`, code hash, expiry), phone claim, relayed
  Noise handshake, mutual confirmation, splice binding and capability negotiation (e.g.
  `push: supported`).
- One device socket may splice multiple pairings; `data` and `pair_handshake` frames route by
  `pairing_id`. The relay never inspects Noise ciphertext or application frames.
- Push token register/update from the phone; push request from the daemon. A push request carries
  only what the relay needs to route and wake (pairing id + opaque or generic payload), never
  business plaintext. The daemon does not request a wake while a direct session for that pairing
  is active.
- Unpair/revoke from either side: unpair removes one pairing and drops its active splice;
  device revoke invalidates the device token and all its pairings, and the relay rejects future
  connections with that identity.
- Quota/limit failures are control-level errors or close codes, never business frames, so
  self-hosted relays without quotas can ignore them.

### Store (starting schema)

- `devices` (client-proposed id: `host_id`/`phone_id`, role host|mobile, public key, name,
  token hash, created_at, revoked_at)
- `pairing_offers` (pairing_id, host_id, code hash, expires_at, attempts, consumed/revoked)
- `pairings` (client pairing_id, host_id, mobile_id, host_ok, mobile_ok, created_at, expires_at,
  revoked_at)
- `push_tokens` (phone device_id, APNs token, updated_at, last_push)
- revocation state via `revoked_at` columns plus a revoked-token table as needed
- schema v2; development relay state from v1 is discarded rather than migrated

Device bearer tokens are stored hashed; only public keys are stored; APNs tokens are
access-restricted. The schema supports M:N pairings from day one; multiple pairings can share a
device socket. Direct-only pairings have no relay rows.

### APNs push as an optional capability

- Token-based APNs auth (`.p8` JWT via ES256) over HTTP/2; coalesce and rate-limit pushes; skip
  push when the phone currently has an active splice.
- Payload policy (content-free wake-up vs. E2EE-encrypted preview) is an open decision; in both
  cases the relay does not read business content.
- The relay advertises push support during hello. The official relay holds APNs credentials;
  self-hosted relays support push only if configured with their own credentials (or a future
  official push gateway).

### Abuse resistance and operations

- Rate-limit pairing attempts, cap connections per device/IP, cap frame size and queue depth,
  limit push frequency; the relay is a public service and is designed as scanned-from-day-one.
- Minimize logs; never log frame payloads. Health/metrics endpoints; backups of SQLite; version
  upgrades stay on the single Link v2 control protocol and reject incompatible clients explicitly.

## Official hosted relay and self-hosting

- **Same binary, configuration-driven.** Official relay = hosted infrastructure, official APNs
  credentials, monitoring, backups and abuse operations; later quotas/billing, implemented only in
  the relay's control layer. Self-hosters run the same binary with their own domain, database path
  and limits. The protocol has no official-only special cases.
- **Self-host requirements:** `wss://` with valid TLS (Caddy example or built-in autocert; no
  certificate-bypass option in clients), config for listen address, public URL, DB path, limits,
  log level and optional own APNs credentials; Docker/systemd/Compose files; health endpoint;
  migrations/backup docs; admin CLI for listing/revoking devices.
- **Push limitation:** the official iOS/Android app receives push only through the official relay
  (or a future optional push gateway), because APNs/FCM credentials belong to the official app.
  Self-hosted relays work without push: clients reconnect and resync when foregrounded, and the
  mobile UI states whether the current relay supports push.
- **No call-home:** except the deferred optional push gateway, the relay does not call any official
  service; daemon and mobile do not hardcode the official relay as the only option (it is only a
  suggested default). The official URL (`wss://relay.peno.app/v2/ws`) is built in as the
  default address for desktop and mobile, including the iOS simulator. Desktop **Remote → Connection
  route** lists the built-in official route and desktop-persisted custom routes
  (with `NSH_RELAY_URL` still overriding the official URL for development); the selected route is
  embedded in new invitations. When relay registration fails while LAN access is enabled, the
  daemon still creates a direct-only invitation so LAN pairing remains independent of the relay.
- **Version skew:** there is one Link v2 control protocol. Relay, daemon and clients must speak
  `v: 2`; incompatible versions return an explicit error instead of hanging. Self-hosters
  upgrade the relay together with clients.
- **Conformance kit:** run `protocol/fixtures/` control-frame tests and local splice tests against
  every relay build (including self-host smoke in CI) so self-hosted and official do not drift.

## Mobile app

`App.tsx` is the entry and imports `peno-mobile/native` from the app's crate. Rust owns the
pairing, protocol, Keychain, offline cache and push state. The screens are still Rust, mounted as
the `Shell` component; they move to `app/` one feature at a time. The shared
`apps/peno-ui/theme.json` holds the palette for both sides, and a unit test keeps the Rust constants
equal to it. UI tests build the TSX
entry with `nsh build`, so they need the `nsh` CLI.

The [NSH mobile client](../README.md#mobile-app) saves multiple desktops and connects to the desktop's
open workspaces using [Link v2 application frames](../protocol/frames.md#application-frames).
Pairing is not bound to a workspace: the session index lists every open non-bot workspace as
independent inline disclosures. The host selects the first open workspace as active until the phone
selects another (by opening a session in another group or by choosing a target workspace in `new`),
retaining that selection across transient reconnects. The new-session entry (the header "+" and an
empty workspace's action) opens a draft chat page directly: the empty state
shows the agent mark and "Start a chat with {agent}", and the composer action row holds one Chat
options pill showing the agent's provider mark, current model and reasoning effort (or
permission/agent fallback). The draft workspace stays in the header subtitle and as the first Chat
options row, so the action row never wraps. Tapping the pill opens one options sheet with in-sheet
pages: Home lists Workspace and Agent on drafts, plus Model, Reasoning effort and Permissions, each
with a leading icon; choices are radio rows with Back/Done.
Choosing workspace or agent sends `new { agent, workspace? }` for the untouched draft
(reusing/replacing the workspace's empty draft), preserving typed text and attachments and keeping
the mounted chat page; the link's active workspace follows the chosen target. Model/effort/
permission picks return Home with the sheet open. The options pill disappears once the session has
no controls or draft choices left. Workspace pages show the selected workspace first and
add a search field when the directory is long; no folder creation is offered. Creating in an empty
or folded group never depends on opening an existing session there first and never mutates the
desktop window's active workspace. Omitting `workspace` creates in the link's selected workspace as
before. On first load the phone
expands the active workspace and any workspaces with `collapsed: false` in the first desktop
directory. Later refreshes preserve the phone's local disclosure choices.
A single `workspaces` request subscribes to summaries for all visible workspaces, including
collapsed and empty groups. The daemon sends changed directory snapshots while browsing. Large
snapshots span ordered, bounded frames; the phone replaces the index only after the last frame.
Disclosure is local and never fetches rows. Session search on the phone matches titles, agent names and
workspace names across all workspaces in the directory (not only the active workspace) and groups
results under workspace folder headers so same-named sessions remain distinguishable; opening a match
in another workspace switches that workspace first.
To open a row in another group, the phone uses `select_workspace` and `open`.
The desktop supplies `updated_at_ms` from the same metadata used to order sessions; the phone
formats relative times locally without polling.
The daemon projects each session's provider ID and display name plus the selectable agent list;
it never sends provider icon markup in application frames. Desktop and mobile share the
`apps/peno-provider-icons` crate, which owns editable `.svg` files embedded at compile time and
resolves marks by stable provider ID (with an exact official display-name fallback for legacy
summaries without `agent_id`). The same marks serve the session rows, the draft chat agent picker,
conversation headers and quota cards without frame-budget or version-skew dependencies.
The session list uses the icon for agent identity and keeps the name for search and accessibility.
Generic UI glyphs in both clients come from `nsh-icon` + `nsh-icon-lucide`: TSX renders them with
`<Icon>` from `apps/peno-ui/src/ui/Icon.tsx` and the Lucide-backed semantic map in
`apps/peno-ui/src/ui/icons.ts` (mobile TSX maps the same set in `apps/mobile/app/lib/icons.ts`);
Rust bridges use `Lucide::Name.data_uri()`. Custom SVG markup stays only for artwork rather than
UI icons: the Peno open-ring orange-dot mark, empty-state and orbit illustrations, bot avatars,
progress rings, QR/scan frames, and provider marks in `apps/peno-provider-icons`.
NSH's `svg` element accepts only `data:`, file, asset or HTTP sources, so bridges hand TSX a
`data:image/svg+xml` URI (`peno_provider_icons::data_uri()`) and shared `iconSource()` /
`rawIconData()` encode any remaining artwork markup before it reaches `<Icon>` or `<Image>`.
Decorative icons are hidden from assistive technology; standalone meaningful icons set a label.

**Icon audit (source of truth, 2027-01-02):** both `apps/desktop/nsh.json` and
`apps/mobile/nsh.json` declare `nsh-icon` 0.2.6 and `nsh-icon-lucide` ^0.2.6; both headless test
harnesses register `nsh_icon::registry()`. All generic UI icons resolve through three Lucide
surfaces: 61 semantic entries in `apps/peno-ui/src/ui/icons.ts`, 41 entries in
`apps/mobile/app/lib/icons.ts`, and 85 `Lucide::...data_uri()` references in desktop/mobile Rust
bridges and UI modules. There are zero hand-drawn 24×24 UI icons, zero raw `ICON_*` SVG constants,
zero glyph/unicode icons (`▾ › ✕ × ☰ ⚙ …`), and zero unencoded SVG data URIs in app TSX/Rust UI.
The remaining custom artwork exceptions (all encoded as `data:image/svg+xml` URIs or wrapped with
`ImageSrc::svg_markup` / `iconSource()` / `rawIconData()` before rendering) are:

| Exception | Locations |
| --- | --- |
| Peno brand signal / open-ring mark | `apps/desktop/src/ui/theme.rs`, `apps/desktop/app/features/composer/ComposerStatus.tsx`, `apps/mobile/app/features/pairing/ProgressScreen.tsx`, `apps/mobile/src/ui/loading.rs`, `apps/mobile/src/ui/sessions.rs` (`SIGNAL_MARK`), `apps/mobile/src/ui.rs` (`LINK_PROGRESS_MARK`) |
| Context progress ring (14×14) | `apps/desktop/app/features/composer/ComposerStatus.tsx` |
| Empty-state / orbit / theme-preview illustrations | `apps/desktop/app/ui/EmptyState.tsx`, `apps/desktop/app/features/settings/themePreview.ts`, `apps/desktop/app/features/overlays/FolderDrop.tsx`, `apps/desktop/src/ui/chat/welcome.rs`, `apps/mobile/src/ui/sessions.rs`, `apps/mobile/src/chat/pairing.rs` |
| Bot avatars | `apps/desktop/src/ui/bot_avatars.rs` (3 marks), `apps/desktop/app/features/sidebar/lists.tsx`, `apps/desktop/app/features/editors/BotDialog.tsx` |
| QR / scanner frames | `apps/desktop/src/remote/qr.rs`, `apps/desktop/app/features/remote/RemotePage.tsx`, `apps/mobile/src/scan.rs` |
| Provider marks (10 bundled SVGs) | `apps/peno-provider-icons/assets/*.svg`, exposed via `svg()` and `data_uri()` |

`apps/desktop/tests/icon_audit.rs` guards this boundary: it fails the desktop `cargo test` suite if
app TSX/Rust UI reintroduces a raw 24×24 SVG, a hand-drawn `icon="<path ...>"` prop, a raw
`ICON_*` SVG constant, an unencoded SVG data URI, or a glyph/unicode icon, and verifies both apps'
`nsh.json` icon dependencies.
The subtitle previews the latest user or assistant message. For unopened restored sessions, the
engine reads provider history off-thread with bounded concurrency and caches only the preview in
memory. Live timeline items take precedence. Late previews update the existing rows in place.
If a list omits a preview, the phone can reuse a message it has already read for the same
session revision on this connection. It does not open other sessions to fetch previews.
The phone UI uses NSH's native navigation stack (`nav_stack`/`nav_page`, a `UINavigationController`
on iOS with the system header, back button and swipe back): the root page shows pairing or the
session list, and opening a session or connection diagnostics pushes a page (popping it leaves
the session or resets the probe). Invitations are shown as QR codes encoding
`peno://pair?v=2&host=…&key=…&pairing=…&code=…&secret=…[&relay=…][&direct=…]` links. Both scan
paths converge on the same validated invitation flow:
- **External scanners (system Camera, third-party QR apps):** the mobile app claims the `peno`
  URL scheme via `nsh.json` `schemes` (NSH writes `CFBundleURLTypes` on iOS and an `ACTION_VIEW`
  intent filter on Android). Scanning the QR anywhere opens Peno and delivers the URL through
  `next_url_scheme_open()`. Links are checked with `Invite::parse`; invalid links are ignored.
  If no desktop is connected, pairing starts on Home (dismissing any open scan/Add sheet). If a
  desktop is already connected, the phone asks for confirmation (`offer_pairing`) before adding
  and switching to the new computer, never dropping the current pairing silently.
- **In-app QR scanner:** an inline **QR icon button** on the right edge of the Pairing code input
  (alongside the **Paste icon button**, both on Home and inside the Add-desktop sheet) presents a full-screen scanner (`src/scan.rs`, `nsh-scanner` for the live
  Camera2 / AVFoundation viewfinder). It decodes QR codes and accepts only `peno://pair?v=2` links,
  ignoring or explaining non-Peno QR codes inline without interrupting the preview. It also
  offers **Choose from Photos** to decode a QR screenshot offline (and keeps that path working
  on the iOS simulator, which has no camera, plus an Open system settings shortcut when camera
  permission is denied). A successful scan runs the same pairing flow as an external link (or
  `connect_add` when scanning from the Add-desktop modal).
`apps/peno-link` handles both transports with one Noise session: persistent `phone_id` and static keypair, per-host profile
(pinned host key, pairing id, PSK, relay and direct endpoints) and the invitation-derived PSK.
The phone attempts direct pairing first; when direct wins it completes a secondary relay enrollment
for the same offer over the authenticated pairing window (no second SAS), so the saved profile carries
both the LAN endpoints and relay credentials. If direct is unavailable it pairs through the relay and
saves the direct endpoints for later. When resuming it tries the last successful direct endpoint, other
saved or invitation direct endpoints and mDNS candidates before falling back to the relay, and a live
relay session probes and upgrades to a reachable LAN route. Only invitations without a relay, or where
relay enrollment fails, remain direct-only (LAN only, no relay fallback or push until re-paired).
Cellular connections skip LAN candidates and dial the relay directly. The iOS client uses the
device-only Keychain;
the desktop daemon uses its private state directory and enables its LAN listener (TCP 6769 unless
`NSH_PENO_DIRECT_PORT` configures another port) only when **LAN access** is on. mDNS advertises
only host id, port, version and display name while enabled. They reconnect automatically with
backoff when the link drops; the daemon resumes its active saved pairing on startup, and the
desktop restores its saved link status when its app restarts.
Explicit unpairing from the phone sends an encrypted `unpair` application frame on the active
session (relay or LAN direct), removes the local pairing and attempts relay revocation; the
desktop removes the pairing, stops retrying and closes its session. Daemon revocation closes
matching direct sessions and rejects later direct connections. Direct-only pairings unpaired
while the desktop is unreachable remain listed as unreachable on the desktop until removed there.
Switching computers closes the active connection without revoking the pairing.

### Device storage and recovery

On iOS the pairing registry and phone identity live in the device-only Keychain, accessible after
first unlock. Android currently uses app-private storage; development state from earlier formats
is discarded. **My desktops** shows the endpoint, route (official relay, self-hosted relay, LAN
direct only) and connection state for saved profiles; an active direct session also shows its
transport, and successful direct resumes update the saved last direct endpoint. Direct candidates
carried by an invitation become active with the LAN direct transport.

On reconnect or return from the background, the phone requests `open` for the visible
conversation or `workspaces` for the session index. If another request is pending, it defers the
refresh or notification navigation until the reply arrives. It does not replay mutations.

**My desktops** also has a **This phone** section where the phone's own device name can be set or
cleared; the custom name is stored locally (`device_name_v1` in NSH `Storage`) and synced to the
connected desktop immediately (or on the next connection when offline). The daemon pushes the
desktop's own display name (the Remote page rename when set, otherwise the host computer's system
name) with a `host_name` host event on every link connection and after a desktop rename; the phone
stores it with the pairing and uses it as the desktop's default label until a phone-local alias is
set. Without a custom name the
phone derives its default identity on the UI thread at startup: iOS uses a non-generic
`UIDevice.name` when available, otherwise maps the hardware identifier (`hw.machine`) to a
marketing model name, while Android reads `ro.product.model` / `ro.build.version.release`. The
daemon stores the system default and custom name separately and marks custom names in its
`DeviceInfo` snapshot so the desktop does not filter them as generic placeholders.

While connected and the host advertises `capabilities.latency`, the phone probes the encrypted
link with out-of-band `ping`/`pong` frames about every five seconds and keeps the median of the
last five samples; it reports the displayed value back with `latency_report`. The daemon answers
pings in the link task without the session engine, stores the value on the paired-device runtime
(cleared on disconnect or transport switch, never persisted), and publishes it with
`DeviceInfo`. Both the phone's **My desktops** list and the desktop **Remote** paired-phone rows
show `12 ms`-style values colored by shared thresholds in `peno-chat-presentation` (good at or
below 80 ms, fair through 200 ms, poor above), hiding samples older than 15 seconds.

### Session ownership and synchronization

The background `peno-daemon` process owns agent subprocesses, authoritative session state,
persistence, the Link v2 host (outbound relay links, opt-in LAN direct listener, pairing
registry), saved credentials, reconnect loop and push wake requests. The desktop UI connects
over local loopback IPC, subscribes to state snapshots and commands; it no longer needs to be
running for sessions or phone control. Mobile link commands dispatch directly against the daemon
session engine, which checks workspace membership and agent availability, uses the provider-neutral
history and send paths and sends bounded snapshots (sampled every 160 ms). The phone can create
sessions with any agent selectable on the desktop in any open non-bot workspace. A session stays writable in every supported
permission mode; sending does not change its tool approval policy. The phone shows a warning above
the composer when actions may run automatically or the agent has no approval controls, and asks for
confirmation before switching to Full access. Unavailable agents still expose history but cannot
receive prompts. The host advertises stop,
approval and allow-always capabilities; the phone can stop the active turn and answer the
single pending approval request (allowing once or for the session, or denying).
Snapshots now carry structured timeline entries (user, assistant, thinking, tool and notice)
with Markdown rendering on the phone and older-page history loading instead of a fixed
96-item/24 KiB text window. The phone can queue prompts while a turn is running, switch the
session model/effort/permission mode, create sessions with a chosen agent, rename, pin,
archive, delete or search sessions. Raw tool input objects stay on the desktop. The phone
receives the selected action text (such as the command or file path) and tool output. Both
clients use `apps/peno-chat-presentation` for grouping adjacent thinking and tool steps, counting
actions, and formatting localized single-line headers. Expanded cards retain the action's
whitespace and line breaks. Fold choices are local to each client and independent of individual step details.
The phone shows per-thought durations when provided; group elapsed time needs desktop-only
live timestamps.

### Drafts and attachments

The phone's `/` picker requests a bounded `skills` page for the open writable session on demand,
not in streaming snapshots. The desktop merges local commands, provider commands and the shared
workspace's cached skills with the session's reported skills, then formats each invocation token
for the current agent. The phone filters names and descriptions locally and inserts the selected
token into its own draft. Choosing a candidate does not run a turn; sending it uses the ordinary
text or attachment path, and the desktop executes local commands using the same handler as its
composer.

Text drafts persist across app launches. Unsent photos and documents stay in memory per
session, including while switching desktops. The system pickers return only selected files.
The phone prepares photo-library images at up to 2048 pixels on the longest side. Document
picks retain the original bytes. The phone sends [encrypted upload frames](../protocol/frames.md#attachment-uploads)
only for an idle, writable session. The daemon stages the decrypted frames in its session
engine, validates the batch and passes temporary files to its normal provider-neutral send
path. Live uploads return names and sizes. Replayed clipboard photos can carry bounded
JPEG thumbnails in the encrypted conversation or history page. The phone prefers its paired
local image cache over these previews. The phone clears the draft on
a successful command reply, not when the last chunk leaves the phone.

### Offline cache

The phone keeps a disposable offline view of the last directory and the conversations it has opened.
It lives under the app's NSH cache directory in `offline-v1/`, scoped per paired desktop with hashed
paths: `desktops/<scope>/directory.json`, `index.json`, and
`desktops/<scope>/sessions/<hash>.json`. The cache is not stored in NSH `Storage` (which has a 5 MiB
whole-app quota for credentials metadata, drafts and diagnostics) and is not in `data_dir()` so it
does not enter backups; the OS may purge it at any time.

The directory snapshot holds the complete `View::Workspaces` index and the selected workspace/agent
(2 MiB limit, trimming older `last_message` previews if needed). A session snapshot holds only the
loaded transcript window: `messages`, `has_more` and `truncated` (2 MiB and 200-message limit,
keeping the newest contiguous suffix and setting `has_more` when trimmed; base64 thumbnails are
cleared only when still oversized). Approvals, queued commands, controls, skills, uploads and unsent
attachments are never cached. The global session cache is capped at 64 MiB and evicts the
least-recently-used sessions to 90% of the cap; snapshots carry a schema version and corrupt or
mismatched records are deleted and treated as misses.

Reads and writes run on one background worker through `blocking`, never on the engine thread, with
atomic temporary-file renames. Writes are debounced and coalesced (800 ms) and flushed when leaving a
conversation, switching desktops and moving to the background; existing transcript snapshots are
compared and dropped when stale. Each desktop scope and load request carries an epoch/token so late
reads cannot overwrite live data. Unpairing a desktop increments the cache epoch, fences pending
writes and removes that desktop's directory.

At launch, while reconnecting, or after switching desktops, the phone restores the cached directory
before the desktop answers; with a saved pairing and a cached directory, Home stays on the session
list with a reconnect banner and Retry action instead of replacing it with the pairing screen. Opening
a session shows its cached messages read-only with a reconnect banner and disables sending and load
more until a live `View::Conversation` replaces or merges into the cached window. Fresh directory
and conversation views invalidate pending cache reads and schedule writes of the latest snapshot; a
cache miss while offline keeps the normal reconnect/pairing behavior.

### Notifications and diagnostics

Pending approvals can raise a local notification with a badge. Tapping it opens the session
for the active pairing. iOS uses `nsh-extra` to obtain an APNs token. The phone registers it
only when the relay advertises push support. Push stays relay-based: a pairing with relay
credentials keeps relay fallback and wake requests, and the daemon suppresses wakes for pairings
with an active direct session; when a direct session drops, the daemon reconnects the relay for
fallback and wake requests. Direct-only pairings have no push until re-paired with a relay. A
wake triggers synchronization, not approval or automatic prompt submission.
Overlapping wakes share a refresh; the mobile bridge completes system wake handling after refresh
or a 20-second fallback.
Remote control requires `peno-daemon` to be running, but not the desktop app window.

### Voice input (speech-to-text)

Both the desktop composer (`apps/desktop/src/ui/composer/voice.rs`) and the mobile composer
(`apps/mobile/src/chat/voice.rs`) use `nsh-extra`'s `speech` feature (`SFSpeechRecognizer` on
macOS/iOS, WinRT continuous dictation on Windows, `SpeechRecognizer` on Android; unavailable on Linux).
Voice input is purely a client-side text-entry method: transcripts are written into the local
draft (`session.draft` on desktop, `Chat::draft` on mobile) at the caret, and only the final text is
sent through the existing prompt command. No audio or voice protocol frames are sent to the daemon
or the Go relay.

- Recognition locale defaults to `System` (the OS preferred language, mapped to `zh-CN`, `zh-TW`,
  `en-US`, `ja-JP`, `ko-KR`, etc.) and can be overridden in settings: desktop **Settings → General →
  Speech recognition language** or mobile **My desktops → Voice input language**. The choice is
  persisted locally in NSH `Storage` (`voice_recognition_lang_v1`) on each device and applied on the
  next session (changing it while recording stops capture). Interim results are enabled.
- Stop (`finish`) keeps the recognized text; cancel restores the draft snapshot taken before the
  session started. Permission denial (`not-allowed`) also restores the original draft and shows an
  inline localized notice; `no-speech` after non-empty text ends quietly.
- Switching conversations, leaving a conversation or sending stops capture in the old session.
- Permissions are declared through `nsh-extra`'s `[package.metadata.nsh.features.speech]` merged by
  `nsh package` (with localized `infoPlistStrings` in each app's `nsh.json` and the macOS
  `com.apple.security.device.audio-input` entitlement). Both apps declare `nsh-extra` in `nsh.json`
  `dependencies` as well as `Cargo.toml` so NSH links `speech` into the native runner UI sets and
  `Headless` tests can drive it with the `"nsh-extra/speech"` fake (`hear` / `end`).

### Layout on mobile vs desktop

- **Desktop:** a 34×34 microphone button sits beside the model/effort trigger and send button.
  While recording it is `selected`, a compact pill (`Listening… click mic to finish` / `正在聆听…`)
  appears next to it, and Escape cancels.
- **Mobile (space-constrained toolbar):** no extra button is added to the row. When the draft is
  empty (and the agent is not stoppable), the 44×44 slot that would otherwise be a disabled Send
  button becomes the microphone. With non-empty drafts, the same entry also appears in the `+`
  attachment sheet. During recording, settings/attach buttons hide to make room for 44 pt Cancel and 44 pt Done
  buttons on the right while the **editable multiline input stays mounted** (expands up to 140 pt
  then scrolls internally) under a slim status line. Manual edits during dictation commit prior
  speech and only subsequent words append, on both desktop and mobile (`SpeechInsertSession`).

Session diagnostics on the phone show recent reconnect events without exposing the relay URL.
The MVP relay self-test (`probe` module and the **Test connection only** UI) has been removed.

See the [integration tests](../tests/README.md) for local verification and the
[Phase 3 checklist](#phase-3--mobile-app) for remaining platform work.

## Distribution and updates

- `apps/desktop/nsh.json` carries `updater.github = "peno-app/peno"` and the Ed25519 public key;
  `nsh package` bakes them into `Contents/Resources/nsh/assets/nsh-updater.json` together with the
  version and build number.
- The desktop `Release` workflow (`.github/workflows/release.yml`) builds the Windows x64 and
  Linux x64 apps on a `vX.Y.Z` tag and uploads `Peno-<version>-windows-x86_64.zip` and
  `Peno-<version>-linux-x86_64.tar.gz` to a draft Release. macOS arm64 and x64 are built, signed
  with a Developer ID Application identity, notarized and stapled locally through `asc`
  (`scripts/release-macos-local`), which uploads `Peno-<version>-macos-aarch64.zip` and
  `Peno-<version>-macos-x86_64.zip` (the same clean, notarized zip is both the download and the
  updater archive). Once every platform asset is on the draft, dispatching the
  workflow on the tag with `publish_only=true` runs `scripts/publish-release` to sign the desktop
  `latest.json` with `NSH_UPDATE_KEY` (`latest.json.sig`), write `SHA256SUMS`, publish the Release
  and verify all assets.
- Android releases independently in `.github/workflows/android-release.yml` from an
  `android-vX.Y.Z` tag, with its own version line, draft/publish jobs and mobile update manifest.
  It builds the release-keystore-signed APK, publishes `peno-mobile-<version>-android.apk` with
  its own `latest.json` / `latest.json.sig` / `SHA256SUMS`, and refreshes the rolling
  `android-latest` prerelease that serves the signed mobile manifest. The pinned Android signer
  fingerprint lives in `scripts/apk-release-cert.sha256`.
- `apps/desktop/src/update.rs` discovers the packaged config, checks the latest GitHub Release
  manifest, verifies its Ed25519 signature against the public key and compares versions. Packaged
  builds check quietly on launch and on demand from Settings → About. Installing
  downloads the archive, verifies its SHA-256 and size, replaces the app installation through
  `nsh_updater`, stops the local daemon and restarts the desktop process.
- Dev builds and tests have no packaged updater config, so the Updates card reports that checks are
  available only in packaged builds. Updates are refused while sessions are running, and the app
  must live in a writable directory.
- Desktop self-updates target macOS arm64, macOS x86_64, Windows x86_64 and Linux x86_64.
  Linux packages are GTK 4 (`libgtk-4-1` / `gtk4` >= 4.14) and glibc based; the updater replaces
  the unpacked app directory. Packaged Android APKs use NSH's Android
  updater: `apps/mobile/nsh.json` points `updater.url` at the signed mobile manifest on the
  `android-latest` feed, checks quietly on launch, and exposes Check for updates in Devices →
  About. Installing verifies the APK against the signed manifest, prompts for the Android
  "install unknown apps" permission when needed and hands the staged APK to the system package
  installer. iOS updates stay with the App Store.

## NSH usage boundaries

- NSH owns UI only: session list, message stream, diffs, approval dialogs, composer. It subscribes
  to the daemon event stream over local IPC and applies fine-grained events to signals; streaming
  deltas update only the corresponding nodes.
- UI plugins (sandboxed `.nshpkg`) cover only the UI plugin layer; agent-capability plugins
  (MCP/skills) and harness adapters live in the daemon. No plugins in the MVP.
- How agents develop with NSH: read docs indexed by `nsh.dev/llms.txt` (every page has a `.md`
  version), rely on generated types plus `nsh check` / `nsh test` / `nsh trace` for
  self-verification. The project `AGENTS.md` should state: read the docs first, signals are not
  hooks, run `nsh check` before delivering.

### NSH kill-criteria tests (run before investing further in the desktop UI)

1. Virtual scrolling frame rate with 10,000 messages.
2. CPU usage and scroll-anchor stability at 100 tokens/s streaming.
3. Chinese IME composition without dropped characters.
4. Cross-line selection and copy in long code blocks.

If any fails: NSH is limited to mobile-only, or desktop switches to pure Swift. The daemon,
protocol and relay are unaffected.

## Testing and verification

- Unit tests live with code. Existing `tests/e2e.rs` + fake CLIs move to
  `apps/desktop/tests/` in Phase 0 and are adapted to go through the daemon in Phase 1;
  provider fixtures and golden JSONL become harness contract tests shared by the daemon.
- `protocol/fixtures/` golden frames are tested by every implementation (Rust, Go, TS) to catch
  hand-sync drift.
- Root `tests/` holds cross-process suites: daemon + client, Link v2 relay pairing/splice/
  backpressure/limit/revocation, direct LAN session and offline pairing, E2EE/SAS flow and
  self-host Docker Compose smoke.
- `nsh check` / `nsh test` / `cargo test` stay the default gates; benchmark the NSH kill criteria
  when touching chat rendering or streaming.

## Open decisions

- Push payload policy (content-free wake vs encrypted preview) and whether/when to add an official
  push gateway for self-hosted relays.
- Mobile runtime: NSH mobile validation outcome vs native client.
- Daemon long-term event-log store format/schema (currently compact `state.json` + in-memory timelines), event-log retention and long-term attachment retention. Link v2 upload limits are defined in [the wire spec](../protocol/frames.md#attachment-uploads).
- Whether remote clients may resolve "allow for session/always" approvals (default: remote may
  allow once/deny only, configurable policy).
- Whether local IPC later migrates from token-authenticated loopback TCP JSONL to UDS + peer-uid credentials (the TSX migration keeps this transport behind the Rust native module); see [UI migration to TSX](ui-tsx-migration.md).
- Relay scale-out beyond a single SQLite instance if the hosted service grows.
