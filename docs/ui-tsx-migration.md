# Peno UI Migration to NSH TSX — Architecture and Technical Plan

> Status: proposed RFC / technical design, 2027-01-01; revised for a one-shot full migration
> (pre-release, no online users) and reconciled with the implemented phase-1 mixed-mode baseline on
> `refactor/tsx-ui` (PR #24).
> Scope: `apps/desktop` and `apps/mobile`. Target NSH: **0.11.0** (the version pinned in `.nsh_version`
> and installed as `nsh 0.11.0 (02c8f4f)`).
> Related documents: [architecture.md](architecture.md), [development.md](development.md),
> `apps/desktop/DESIGN.md`, `apps/mobile/DESIGN.md`, `AGENTS.md`, `.agents/skills/nsh/`,
> `.agents/skills/nsh-design-guides/`.

## 1. Decision summary

1. **Adopt NSH mixed mode for both apps**: TSX UI in `App.tsx` + `src/`, with app-owned Rust nshm crates in
   `ext/` for the parts TSX should not or cannot own. Neither app can move to pure TSX under NSH 0.11 without
   throwing away important capabilities (see §3).
2. **Desktop target**: TSX owns presentation, interaction, navigation, overlays and screen-local view state.
   A Rust nshm (`ext/peno-native`, module specifier `peno/native`) keeps the daemon IPC client, endpoint/token
   handling, daemon spawn/build-id checks, snapshot mirror/store, RPC commands, agent installation, updater
   integration and macOS window workarounds. The existing `peno-chat-presentation` and
   `peno-provider-icons` Rust crates stay shared and are exported to TSX through the nshm.
3. **Mobile target**: TSX owns the three-route UI, navigation stack, sheets, conversation timeline, composer,
   pairing/scan UI, desktop management and settings. A Rust nshm (`ext/peno-mobile-native`, specifier
   `peno-mobile/native`) keeps the Link v2 client (`peno-link`), Noise/E2EE, relay/LAN/mDNS transports,
   identity and iOS Keychain storage, push wake completion, offline cache worker, QR decoding and the
   existing device-identity/native helpers.
4. **Shared UI package**: evolve the existing per-app controls (`apps/desktop/app/ui/`, `apps/mobile/app/`)
   into a shared `apps/peno-ui/` package (TSX components, tokens, motion, icons, tests) used by both apps
   through relative imports. Keep domain rules and binary-localized chat labels in
   `apps/peno-chat-presentation`; expose them to TSX through the bridge/nshm instead of reimplementing them in JS.
5. **Architecture cleanup while migrating**: continue the PR #24 seam (`src/bridge/` modules returning
   `state()` memos and commands, consumed by TSX through `app/lib/live.ts`) and extract a small
   `peno-daemon-api` contract crate (snapshot DTOs and local IPC frame types) so app native crates do not
   depend on the whole `peno_daemon` crate; make the design system a single token source; keep one owner per
   piece of state (daemon, Rust store/bridge, or TSX screen-local view state).
6. **One-shot full migration (big-bang cutover)**: Peno has no online users yet and is pre-release, so there is
   no production dual-stack beyond the existing phase-1 bootstrap. Continue from PR #24's mixed-mode start
   (TSX entry in `App.tsx`, TSX settings window, Rust `Shell` mounting screens not yet ported), de-risk the
   remaining hard capabilities with spikes, build the shared UI package, rewrite desktop and mobile screens
   completely in TSX on the migration branch, port all existing Rust tests into TSX/headless tests plus a
   parity checklist, and cut over once in a single release that deletes the legacy Rust UI. Keep old Rust
   screens working only while they are being replaced; no feature flags, runtime per-screen dual-run, or
   long-lived coexistence after cutover. The daemon, Link v2 protocol, relay and persisted state schemas do
   not change.

**Why this is the right trade at 0.11**: TSX is NSH's default UI model, gives ~120 ms hot updates and lets
desktop and mobile share styled components; NSH's own guidance is "TSX first, Rust in `ext/` for what TSX
should not do; whole-app Rust only when the core is heavy computation or system work". Peno's UI is large
(25.7k LOC Rust UI on desktop, 19.8k LOC chat/client UI on mobile) and its native/system surface is also
real, so mixed mode is the only mode that keeps today's capabilities while unlocking the UI iteration and
reuse benefits.

**Tradeoff of the one-shot strategy**: a big-bang cutover removes the cost of a transitional coexistence
harness (registered legacy components, feature flags, dual-run test rigs, runtime per-screen parity gates)
and produces the cleanest final code with the fewest dead paths. The cost is late-integration risk: UX,
performance, packaging and interface gaps surface near the end rather than one screen at a time. That risk
is mitigated by time-boxed capability spikes at the start, a complete parity checklist derived from the
existing Rust UI and all current Rust tests (265 desktop + 139 mobile = 404 as of PR #24), continuous
branch-level checks during the rewrite, and real-platform packaging verification before the single cutover
release — not by keeping a production dual stack.

---

## 2. Current state and what the migration touches

### 2.1 Repository baseline (checked 2027-01-01, updated 2027-01-02 on `refactor/tsx-ui`)

PR #24 moved both apps into NSH 0.11 mixed mode: `App.tsx` is the shipped entry, `nsh.json` has
`"rust": "."` and no `"root"`, and the Rust crate at each app root exposes `#[native_module]`
state and commands. Both desktop and mobile shells are now fully TSX; no Rust UI components remain
registered in either `src/lib.rs`, only thin native surfaces (scanner camera, vector artwork).

| Item | Current state on `refactor/tsx-ui` |
|---|---|
| `apps/desktop/nsh.json` | `"rust": "."`, no `"root"`, `"theme": "../peno-ui/theme.json"`, no `capabilities` key, updater `github` config, `nsh-extra` `speech` dependency |
| `apps/mobile/nsh.json` | `"rust": "."`, no `"root"`, `"theme": "../peno-ui/theme.json"`, `schemes: ["peno"]`, Android updater `url`, `nsh-scanner 0.3.0`, `nsh-extra` `push` + `speech` |
| Desktop TSX baseline | `App.tsx` → `app/shell/MainWindow.tsx` hosts `<Window>` with `app/shell/MainLayout.tsx` plus `<SettingsWindow/>`. `app/shell/WorkspaceDropZone.tsx` and `app/shell/SnapshotAnchor.tsx` own desktop drop zones and the snapshot anchor over `src/bridge/{shell,overlays}.rs`; native menu/window hooks install in `src/bridge/mod.rs::store()`. The TSX layout places the chat timeline (`app/features/chat/` over `src/bridge/chat.rs`), composer shell (`app/features/composer/` over `src/bridge/{composer,composer_status,session_picker}.rs`) and shared agent/model picker (`app/features/picker/`); The composer input card, attachments, inline trigger suggestions, drag/drop/paste handling, permission/approval bar, read-only card, queued follow-up panel, add menu (`ComposerAddMenu.tsx` using TSX `keymap.bind`), voice controls/notice and input area (`ComposerInput.tsx`) are TSX over `src/bridge/composer.rs` with TSX input focus/selection bridging through `composer_focus_request`; the status strip with workspace/branch/context/speed tooltips and branch picker (`ComposerStatus.tsx` over `src/bridge/composer_status.rs`) is TSX; no Rust composer UI widgets remain. `src/bridge/shell.rs` selects the page. All settings tabs (including the default-configuration picker) are TSX. Shared controls live in `app/ui/` (`Button`, `Card`, `Icon`, `IconButton`, `Markdown`, `ProgressBar`, `Segmented`, `Select`, `Switch`, `TextField`, `icons`, `typography`); `app/lib/live.ts` mirrors Rust `state()` memos, and `locales/{en,zh-CN}.json` + `nsh/i18n` `t()` provide typed reactive strings |
| Desktop Rust baseline | Crate at `apps/desktop/src/` (`#[native_module("peno/native")]`): `bridge/` exposes one `state()` `Memo` plus commands per feature over a single `global::<Option<Store>>()`; `src/ui` now holds helpers/models/formatting, native menu/theme and test-only layout helpers, with no Rust UI components registered in `src/lib.rs`. Rust owns the composer draft model, suggestion ranking, voice session state, branch-switch RPCs and draft title sync/flush hooks; the input card, attachments, trigger suggestions, drag/drop/paste, permission bar, read-only card, queue panel, add menu, voice controls/notice and status strip/branch picker are TSX over `bridge/{composer,composer_status}.rs`; the chat timeline is TSX with per-row bridge memos (`src/bridge/chat.rs`); the Remote page is TSX (`app/features/remote/` over `src/bridge/remote.rs`, pairing logic in `src/remote/`); the automations page is TSX (`app/features/automations/` over `src/bridge/automations.rs`) and opens the TSX automation dialog; the usage page is TSX (`app/features/usage/` over `src/bridge/usage.rs`); `theme.rs` mirrors `theme.json` for Rust `theme()` reads; 74 Rust files, 82 `#[test]` attributes (2027-01-02) |
| Mobile TSX baseline | `App.tsx` → `app/shell/AppShell.tsx` owns `<Window>` plus TSX `<NavStack>` / `<NavPage>` for the three routes and the TSX `ScanSheet.tsx` chrome around native `ScanCamera`; `app/lib/live.ts` mirrors `MobileShell.state()` from `src/chat/bridge.rs`, which owns the single `Chat` handle. All screens and sheets are TSX over thin Rust bridges; only four thin native slots remain (`HomeEmptyIllustration`, `PairingArt`, `PairingGuide`, `ScanCamera`), with Link v2/E2EE/Keychain/push/offline cache in Rust. The shared `apps/peno-ui/theme.json` carries both apps' roles (including mobile aliases such as `side`/`soft`/`brand`/`hero-dark`/`viewer`/`code-surface`); `src/lib.rs` mirrors tokens through `theme_tokens` |
| Mobile Rust baseline | 58 files, 127 `#[test]` attributes (2027-01-02); `peno-link` Link v2: Noise `KKpsk0`, relay WSS, LAN direct WebSocket listener, mDNS discovery, pairing/invite validation, identity/keychain, chunked E2EE attachments |
| Tests baseline | Desktop 82 `#[test]` attributes + `App.test.tsx` TSX smoke test; mobile 127 `#[test]` attributes + `App.test.tsx` TSX smoke test; Rust e2e helpers build and mount the TSX entry through `tests/common/tsx_app.rs`; daemon fixtures/golden JSONL unchanged |
| Persistence and IPC | `Store` in `src/state/client/` mirrors daemon snapshots into NSH signals; `IpcWorker` is a dedicated FIFO thread with a persistent non-subscribed loopback socket; daemon listens on `127.0.0.1` with OS-assigned port + token in `endpoint.json`, JSONL frames, 16 MiB line limit (`daemon/src/local/mod.rs`) |
| Theme/i18n baseline | One shared `apps/peno-ui/theme.json` merges desktop roles (`sidebar*`/`rail-*`) and mobile roles (`side`/`soft`/`brand`/`hero-dark`/`viewer`/`code-surface` as aliases where names differ); both `nsh.json` `"theme"` entries point at it, and Rust `ui/theme.rs` / `theme_tokens` read the same file through `include_str!`. TSX strings use `nsh/i18n` `t()` with `apps/{desktop,mobile}/locales/{en,zh-CN}.json`; Rust `src/i18n.rs` keeps `tr` for bridge strings and shared domain labels; unit tests assert catalog parity |
| Native crate layout | Both crates still sit at app root (`"rust": "."`); there is no `ext/` crate yet; shared TSX controls live in `apps/peno-ui`; `peno-daemon-api` is extracted in `daemon-api/` and desktop production builds depend only on it (full daemon behind `in-process-daemon` for tests) |
| NSH 0.11 declarations | `.nsh/types/**` generated for desktop and mobile (`nsh`, `nsh/base`, `nsh/desktop`, `nsh/mobile`, `nsh/i18n`, `nsh/updater`, `nsh/test`, standard modules, `nsh-extra`, `peno/native`, `peno-mobile/native`) |

### 2.2 Implemented bridge and TSX conventions to reuse

| Convention | Implemented baseline | How the migration evolves it |
|---|---|---|
| Bridge modules | `src/bridge/<feature>.rs` registers a `#[module] struct <Feature>` with `pub fn state(_cx: &mut ModuleCx) -> Memo<State>` plus command methods that mutate the shared `Store`; `bridge::store()` creates one root-owned store shared by TSX and remaining Rust components | Add one bridge module per migrated feature/domain; keep `state()` values narrow and `JsObject`-serializable; move toward per-entity accessors for streaming timelines; extract shared DTOs into `peno-daemon-api` where they represent daemon contract |
| TSX mirror | `app/lib/live.ts` `live<T>(() => Module.state())` subscribes once at module level and exposes an `Accessor<T | undefined>`; TSX never keeps a second copy of authoritative state | Reuse for every feature; add typed helper modules under `app/native/` or `app/state/` as modules grow; keep state reads in bindings and mutations through commands |
| TSX controls | `app/ui/` wraps `nsh/base` with token classes; settings tabs compose these controls and use `theme.json` roles | Extract/merge the common desktop/mobile controls into `apps/peno-ui/`, keep app-specific patterns above it, add missing `nsh/base` wrappers (Dialog, Sheet, ListRow, Menu, OptionRow, Toast, etc.) |
| i18n | `apps/mobile/locales/{en,zh-CN}.json` + `t()` from `nsh/i18n` for TSX-owned chrome fallbacks; Rust `tr` remains the single source for bridge DTO strings | Keep shared `peno-chat-presentation`/Rust labels single-sourced through the bridge; extend the catalogs as more TSX chrome is added |
| Theme | Both `nsh.json` files point `"theme"` at the shared `apps/peno-ui/theme.json`; Rust mirrors the same JSON in `tokens_from`/`theme_tokens`; `ui/theme.rs` still carries the desktop token registry | Keep desktop/mobile roles and aliases in the single shared `apps/peno-ui/theme.json`; keep Rust token readers aligned |
| Tests | `App.test.tsx` smoke tests mount the TSX entry; Rust e2e tests build the TSX bundle via `tests/common/tsx_app.rs` and drive the mounted TSX app | Replace each ported Rust screen's flow tests with TSX/headless tests; keep Rust unit tests for store/bridge/daemon logic; track all 404 existing Rust tests in the parity checklist |
| Settings window | `MainWindow.tsx` always renders `<SettingsWindow/>`; `Settings.state()` drives open/tab/theme/language/proxy fields; `AgentsTab` is still Rust | Finish Agents tab in TSX and continue the same pattern for every remaining panel |

### 2.3 What changes and what does not

**Does not change**: `daemon/` ownership of agents/sessions, `protocol/`, `relay/`, Link v2 wire format,
E2EE, pairing/SAS, persistence (`state.json`, `automations.json`, `bots.json`, `links.json`), updater manifest
format/signing, release artifact names, existing NSH `Storage` preference keys.

**Changes**: continue moving UI implementation from Rust components in `src/` to TSX under `app/` (shared
controls extracted to `apps/peno-ui/`); add bridge modules under `src/bridge/` and eventually move the native
crate(s) into `ext/` with `nsh.json` `dependencies` by path; converge per-app `theme.json` into one shared
token source; move i18n toward `locales/`; delete the legacy Rust UI and UI-only Rust tests in the cutover
release while keeping daemon/protocol/relay and state schemas unchanged.

---

## 3. Verified NSH 0.11 facts that constrain the design

These were checked against the 0.11 generated `.nsh/types` (the authority for TSX), the installed NSH skill
references, `nsh.dev` docs, NSH crate sources (`nsh-extra-0.11.0`, `nsh-scanner-0.3.0`), and a throwaway
`nsh check`/`nsh build` probe using NSH 0.11.

### 3.1 Runtime model

- TSX runs in QuickJS (browser JS engine on web). There is no DOM, no Node, no npm UI assumption. Imports
  are `nsh`, `nsh/base`, `nsh/base/plot`, `nsh/mobile`, `nsh/desktop`, `nsh/i18n`, `nsh/updater`, `nsh/test`,
  relative app modules, crate specifiers, and exactly these standard modules: `buffer`, `console`, `crypto`,
  `fs/promises`, `net`, `os`, `path`, `process`, `url`, `websocket`, `zlib`.
- Components run once. Only bindings that read a changed signal rerun. Props are getters when passed a
  changing expression; destructuring in the component body or parameter takes a snapshot. `split(props, keys)`
  keeps pass-through props live.
- Rust functions with `cx` or `async` returning `Signal<T>` become `Promise<Accessor<T>>`; the accessor is
  tracked by TSX's reactive graph but has no setter. A Rust change reaches TSX one JS turn later. Synchronous
  Rust calls run outside the reactive runtime (cannot create/return signals or call `theme()`).
- TSX is hardened in release/package builds: no `eval`/`Function`, frozen shared prototypes. Embedded hosts
  enforce limits (256 MB heap, 2 s call budget, 200k nodes, etc.); standalone apps use device resources but
  still should avoid long synchronous JS turns.

### 3.2 Standard-module and capability limits relevant to Peno

| Area | NSH 0.11 TSX capability | Limit / caveat | Peno impact |
|---|---|---|---|
| Raw TCP (`net`) | `connect({host, port})`, string writes, reads up to 1 MiB | **Only exact `host:port` pairs granted in `capabilities.network.sockets`**, even when the app has no `capabilities` key. No Unix domain sockets, no Windows named pipes, no TLS. 32 sockets/VM, 1 MiB per read, 1 MiB per write, 4 MiB pending writes, string writes only. | Cannot own the desktop daemon IPC safely: the daemon port is ephemeral and token-gated; a static socket grant is impossible. Keep IPC in Rust; future UDS/named-pipe hardening also stays Rust. |
| HTTP/WebSocket | `fetch` (streaming, FormData, AbortSignal), global `WebSocket`, `websocket.connect` | `network.hosts` / `network.http` rules; native handshake rejects redirects for `websocket.connect`; 32 WebSockets/VM; 8 MiB messages; handshake/timeouts 30 s | Not used for local IPC. Mobile Link transport is Rust; TSX does not open relay/LAN sockets. |
| Files (`fs/promises`) | `readFile`, `writeFile`, `readdir`, `exists`, `mkdir`, `rename`, `unlink`, `rmdir`, `stat`, `lstat`, `readlink` | Paths must be inside `capabilities.fs.read`/`write` roots (`${dataDir}`, `${cacheDir}`, `${pluginDir}`, `${homeDir}`, app-relative roots); no symlink escape. Generated types say `readFile` ≤ 64 MiB, `writeFile` ≤ 8 MiB; docs page says 64 MiB — validate before relying on large writes. 1024 ops / 64 MiB in flight. | Do not grant `${homeDir}` broadly. Keep daemon endpoint/token files, offline cache, updater staging and agent-install filesystem work in Rust nshm. |
| Processes (`process`) | `run`, `spawn` (lines/pipe/stdin), `exit`, `platform`, `arch` | Desktops only (macOS/Windows/Linux), no shell, exact executable grants or shipped `asset:/` programs, 32 children/VM, 8 MiB capture/output in flight, env allowlist | Insufficient for agent installers (npm/archive extraction/Windows job objects) and unnecessary because install/upgrade stay Rust. |
| Crypto | LLRT `createHash`, `createHmac`, random, `webcrypto` subset | No Noise handshake implementation or tokio/mDNS transports; `peno-link` already owns the audited E2EE stack. | Link v2 identity/Noise/transports remain Rust (`peno-link`). |
| OS/process metadata | `process.platform`/`os.platform` returns Rust names (`macos`, `windows`, `linux`, `ios`, `android`) | `os.homedir()` needs `homeDir`; env is allowlisted | TSX uses `platform` from `nsh` for UI branching, Rust for path/process facts. |
| Speech | `nsh-extra` 0.11 exports TSX `Speech` (`available`, `start`, events, capability `speech` when capabilities are declared) | One session per process; platform permissions via `nsh.json` metadata | Can migrate dictation UI/controller to TSX; shared `SpeechInsertSession` stays Rust or is ported with tests. |
| Camera/scanner | `nsh-scanner` 0.3 is an nshm with TSX `Scanner` module and `ScannerView` component + Rust decoder | iOS/Android camera; headless fake camera; photo decode uses Rust `image`/decoder | Can wrap `ScannerView` in TSX and call a native Rust helper for `Invite::parse`/offline image decode. |
| Notifications | TSX `Notifications` (`permission`, `requestPermission`, `show`, `on`) | Needs `notifications` capability only if the app declares `capabilities` | Local approval notifications can move to TSX; push wake completion stays Rust. |
| Updater | `nsh/updater` TSX (`checkForUpdate`, `downloadUpdate`, `installAndRestart`, `installOnQuit`, `promptForUpdate`) | Peno updater adds SHA-256/size checks, translocated/read-only detection, "refuse while sessions running", daemon shutdown, custom phases | Keep the Rust updater module in the nshm unless the early capability spike proves `nsh/updater` covers Peno's checks; decide before the rewrite. |
| i18n | `nsh/i18n`: `t`, `setLocale`, `availableLocales`, `addTranslations`; `locales/` directory | Keys generated from `locales/`; reactive locale changes | UI chrome moves to `locales/`; shared domain labels stay in `peno-chat-presentation`. |
| Native modules | `#[native_module]` registers components, modules, classes; generated `.nsh/types/<specifier>.d.ts`; `nsh.json` `dependencies` by path for `ext/` | Rust edits restart app; TSX edits hot-update; Rust signatures regenerate types | Core of the mixed architecture. |

### 3.3 `nsh.json` and project structure facts

- Mixed apps may use an `App.tsx` entry with the Rust crate at `"rust": "."` and no `"root"`, as both Peno
  apps do after PR #24; the standard `nsh init --template mixed` layout lists app-owned `ext/<crate>` crates
  under `"dependencies"` (`{ "path": "ext/<crate>" }`). Peno's target moves the thin native crate into
  `ext/` while keeping the existing `peno/native` / `peno-mobile/native` specifiers.
- A Rust app keeping `"root"` can still run/package an explicit TSX entry (`nsh run App.tsx`,
  `nsh package App.tsx --target ...`), because NSH sees the named TSX entry; this was useful for the early
  spike but is no longer the baseline. The current mixed-mode `App.tsx` entry is the single production
  entry; no second Rust-root entry or runtime switch is planned.
- `"theme"` in `nsh.json` can point to a JSON file relative to `nsh.json`; a shared path such as
  `"../peno-ui/theme.json"` was verified working with `nsh check` and generated token types, including custom
  roles such as `rail-bg`.
- Relative TSX imports can point outside the app directory (e.g. `../peno-ui/src/Button.tsx`) and are
  bundled by `nsh build`; `tsconfig.json` must include the shared source in its `include` for `nsh check`.
  `resolve.alias` exists but needs a matching ambient `.d.ts`/TypeScript path setup; relative imports via a
  local barrel are simpler and were verified end-to-end on 0.11.
- Packaging/home metadata from crates is merged: `nsh-extra` features declare microphone/speech/notification
  metadata; `nsh-scanner` declares camera permissions and the Android `.aar`; keep `nsh.json`'s existing
  `infoPlistStrings`, entitlements, schemes and updater config intact.

---

## 4. Target mode decision per app

### 4.1 Decision matrix

| App | Pure TSX | Pure Rust (pre-PR #24 baseline) | Mixed TSX + Rust nshm (chosen; already started in PR #24) |
|---|---|---|---|
| Desktop | **No.** Daemon IPC is an ephemeral loopback TCP port with token auth; TSX `net.connect` needs a static exact `host:port` grant even without a `capabilities` key, cannot use UDS/named pipes, and writes only strings. Also loses shared Rust protocol/daemon DTOs, updater/installer process/file handling, macOS window workarounds. | Worked before PR #24, but left ~25k LOC UI in slow-to-iterate Rust; no component reuse with mobile; every UI experiment rebuilt/restarted the app; official guidance prefers TSX for screens. | **Yes.** TSX UI + `peno-native` Rust crate bridge/nshm. Keeps IPC/native/domain in Rust; settings tabs are already TSX, remaining screens move one by one until Rust `Shell` is deleted. |
| Mobile | **No.** Link v2 needs Noise `KKpsk0`, X25519/ChaChaPoly, tokio relay/direct/LAN/mDNS transports; TSX crypto has no Noise stack, and Keychain/offline cache/push background completion/QR decoding are native. | Worked before PR #24, but 19.8k LOC of chat UI repeats desktop work; no shared design-system reuse; Rust UI rebuild cycle on iOS/Android is slow. | **Yes.** TSX UI + `peno-mobile-native` Rust crate bridge/nshm. Link/E2EE/native state stay Rust; the TSX entry is in place and mobile screens move to TSX next. |

### 4.2 Boundary rule

Use NSH's mixed-mode rule: **one owner per piece of state and per piece of logic, not split by screen.**

| Belongs in Rust nshm | Belongs in TSX |
|---|---|
| Protocol types, serialization, IPC, Link/E2EE, cryptographic identity, pairing, keychain | Screen composition, routing, layout, visual states, copy/styling |
| Daemon snapshot reducer and normalized store; mobile connection/device/offline-cache state | Screen-local transient state (open dialog/sheet, filter/search, folds, hover, selection, active tab) |
| Anything touching files, sockets, OS processes, platform APIs (installer, updater, scanner decode, window drag) | Active edit buffers (composer text/caret/composition, form fields), optimistic view mirrors kept in sync via methods |
| State that must survive TSX hot update or full reload, or stay consistent across screens | Components that change frequently and benefit from TSX hot update |
| Reusable domain rules and localized labels (`peno-chat-presentation`, `peno-provider-icons`) | The design system and shared component library built on `nsh/base` |

**Desktop concrete split**

- Baseline already implements `src/bridge/{settings,about}.rs` with `Settings`/`About` modules over the shared
  `Store` and `app/features/settings/*` TSX screens; the remaining bridge modules and Rust `Shell` follow the
  same pattern until ported. The target crate (`ext/peno-native`) owns: `daemon::client` (endpoint read, token hello, daemon spawn, build-id mismatch
  handling, subscription/reconnect/backoff, RPC FIFO worker, env overrides), `daemon::store` (snapshot →
  per-entity signals/derived values and command methods), `update` (current Rust updater, with any
  `nsh/updater` convergence decided by the early spike), `install` (agent npm/native vendor installs,
  process trees, Windows job objects, hash checks),
  `presentation` (thin wrappers over `peno-chat-presentation` / `peno-provider-icons`), `macos_window` (drag
  workaround), `platform` helpers (QR SVG generation from `qrcode` if kept native, local invite
  validation/classification, folder-drop classification if kept shared).
- TSX owns: `App.tsx` shell, window chrome/settings window, sidebar/rail, chat timeline, composer, pickers,
  approvals, settings, automations, bots, usage, remote pairing UI, rename/workspace dialogs, image preview.

**Mobile concrete split**

- Baseline still has one Rust `Shell` at `apps/mobile/src/lib.rs` and TSX `app/shell/AppShell.tsx`. The target
  crate (`ext/peno-mobile-native`) owns: `link` (identity/devices/keychain, `peno-link::Phone`, connect/drive/serve,
  reconnect/backoff, relay/direct/mDNS, pairing/SAS, latency probes, attachment send), `push` (token/wake
  bridge and background completion), `cache` (offline directory/conversation cache, atomic writes, LRU),
  `scan` (camera view adapter if not directly using TSX `ScannerView`, photo decode), `device` (device
  name/model), `presentation` wrappers, `app_settings`/deep-link parsing calls to OS.
- TSX owns: `NavStack` routes Home/Conversation/Devices/Scan; pairing form and validation messages;
  directory/folders/session search; conversation timeline/process groups/markdown/attachments/composer/voice
  UI; usage chip strip and sheets; devices/about/update UI; scan sheet presentation around scanner view.

---

## 5. Target architecture

### 5.1 System view

```mermaid
flowchart LR
  subgraph Desktop["apps/desktop (mixed)"]
    DTSX["App.tsx + app/features\nTSX screens, view state"]
    DUI["apps/peno-ui (target) / app/ui (now)\ntokens, motion, icons, styled controls"]
    DN["ext/peno-native (target) / src+bridge (now)\nIPC client, daemon store, updater, installer,\nplatform helpers, presentation wrappers"]
    DTSX --> DUI
    DTSX -->|accessors + commands| DN
  end

  subgraph Mobile["apps/mobile (mixed)"]
    MTSX["App.tsx + app/features (target)\nTSX pages, sheets, chat UI"]
    MUI["apps/peno-ui (target) / app/ui (now)\nshared controls + mobile variants"]
    MN["ext/peno-mobile-native (target) / src (now)\nLink v2, keychain, push bridge, cache,\nscanner decode, presentation"]
    MTSX --> MUI
    MTSX -->|accessors + commands| MN
  end

  subgraph SharedRust["Shared Rust crates"]
    API["peno-daemon-api (new)\nsnapshot DTOs + local IPC frames"]
    PRES["peno-chat-presentation\nrules + en/zh labels"]
    ICONS["peno-provider-icons\nembedded SVG marks"]
    LINK["peno-link\nLink v2 identity/E2EE/transports"]
    PROTO["protocol/rust + protocol/ts"]
  end

  DN --> API
  DN --> PRES
  DN --> ICONS
  MN --> LINK
  MN --> PRES
  MN --> ICONS

  DAEMON["peno-daemon\nRust engine + local IPC + Link host"] --> API
  DAEMON --> LINK
  DAEMON --> PROTO
  RELAY["relay (Go)\nblind forwarder"] --- LINK
```

### 5.2 Layers and dependency direction

| Layer | Desktop | Mobile | Rules |
|---|---|---|---|
| 1. Contract | `peno-daemon-api` (new) + `protocol/rust`; bridge modules re-export narrow `JsObject` view models | `peno-link` + `protocol/rust`; bridge modules re-export view models | One serialization/type definition on the Rust side; TSX never invents wire fields. `protocol/ts` stays the TS contract for Link app frames / tests. Baseline bridge types live next to modules in `src/bridge/` until extracted. |
| 2. Client / transport | Rust store/bridge daemon client: loopback TCP JSONL currently; UDS/named pipes later; reconnect, token, spawn, env override stamps | Rust `peno-link`: Noise session, relay/direct/LAN/mDNS, pairing, keychain, offline cache worker, push bridge | Native/OS work stays here. TSX never opens raw sockets or touches keychain/daemon files. |
| 3. Store / domain | Rust `Store` + `src/bridge/`: `state()` memos per feature (`Settings`, `About`, next: sidebar/chat/composer/...), derived values, command methods; `app/lib/live.ts` mirrors them | Rust `Chat` state + future `src/bridge/` modules: connection state, paired desktops, directory, current conversation, pending uploads, cache state | Single writer per value. Reads are tracked accessors/memos; writes go through named functions/methods; TSX `live()` is a view subscription, not a copy. |
| 4. Design system | `apps/peno-ui` target (currently `apps/desktop/app/ui`), tokens from `theme.json`, styled controls over `nsh/base` | Same package, mobile variants via `platform.desktop`/`ios:`/`android:` and 44pt targets | No domain imports, no daemon imports, no raw colors/radii; components take `variant`, `size`, states, slots and layout `class` from caller. |
| 5. Features | `app/features/{shell,chat,composer,sidebar,settings,automations,bots,usage,remote,workspace}` | `app/features/{pairing,home,chat,devices,scan,usage,settings}` | Features compose `ui` + bridge/`live()`; page-local signals; no cross-page direct writes. Baseline settings tabs are already here. |
| 6. App shell | `App.tsx` → `app/shell/MainWindow.tsx`: `<Window>`, `<Shell>`, `<SettingsWindow>` | `App.tsx` → `app/shell/AppShell.tsx`: `<Window>`, `<NavStack>`, URL scheme/lifecycle listeners | Shell has no page logic beyond routing/global providers; Rust `Shell` shrinks as screens move out. |

### 5.3 Daemon IPC and Link boundaries (explicit)

- **Desktop local IPC**: today daemon listens on `127.0.0.1:<ephemeral>` with token in `endpoint.json`;
  frames are JSONL with `Hello`/`Subscribe`/`Call`/`State`/`CallResult` etc. The nshm owns:
  endpoint discovery and migration of legacy state files, spawning `peno-daemon` when allowed, build-id
  `welcome` mismatch handling (debug restart / release banner), token auth, persistent RPC connection and
  subscription connection, latest-wins snapshot handling, env override diffing, reconnect backoff.
- **Future IPC hardening** (UDS + peer credentials on Unix, named pipe with DACL on Windows) is a daemon +
  nshm change only. TSX `net` cannot express UDS/named pipes, which is another reason the socket stays
  behind the native module.
- **Mobile Link**: `peno-mobile-native` owns the `Phone` state machine and all `peno-link` calls; TSX sends
  commands like `pairWithInvitation(text)`, `connectDesktop(id)`, `sendPrompt(...)`, `answerPermission(...)`,
  `loadOlder(...)` and reads `connectionPhase()`, `devices()`, `conversation()` accessors. Background wake
  completion (`BackgroundCompletion`, 20 s fallback) must remain in Rust because it is tied to OS push
  handlers and process lifetime.
- **Payload size**: do not expose full daemon `StateSnapshot` as one TSX accessor. Expose narrow per-entity
  values and per-item accessors so 16–50 ms snapshot ticks and streaming deltas update only affected
  bindings. For the timeline, cell-level accessors (`item(index)` / `length()` / `revision()`) or an
  item-signal store avoid cloning the whole transcript into QuickJS on every tick.

### 5.4 State ownership matrix

| State | Owner | Notes |
|---|---|---|
| Workspaces, sessions, timelines, approvals, model catalogs, quotas, automations, bots, settings | **Daemon** (existing) | Mirrored into Rust nshm; never persisted in UI. |
| Daemon connection, endpoint, token, subscription seq, reconnect state | **Rust nshm** | Expose `connected()`, `daemonError()`, `revision()` accessors. |
| Desktop normalized session/workspace UI models, drafts persisted to daemon (debounced sync gate), agent install jobs, update phase | **Rust nshm** | Commands update store; TSX reads accessors and calls methods. Draft text during active typing is a TSX edit buffer (below). |
| Desktop active composer draft text/caret/composition, open dialogs/sheets, settings tab, search queries, folds, hover/expanded process groups, image preview state | **Rust `Store` + bridge (current); TSX screen-local view state** | PR #24 convention: Rust owns every value, TSX never keeps a copy (`Settings.state()` drives the settings tabs). Composer draft stays in `Store` until its bridge is ported; TSX may hold only transient input/caret buffers if needed for IME, syncing by command. Per-item fold/expand state keyed by item id in a map, never in a recycled List cell signal. |
| Desktop UI preferences (theme, language, sidebar width, voice language) | **Rust `Store` + bridge using existing `Storage` keys (current)** | Keep the existing NSH `Storage` keys (`theme`, `language`, `sidebar_width`, `voice_recognition_lang_v1`) so an upgrade from the Rust UI keeps settings; `Settings.state()` exposes them and `Settings.set_*` writes them. Moving simple prefs to TSX `Storage` is optional later, but no duplicate owner. |
| Mobile paired devices, identity, relay tokens, keychain | **Rust nshm** | Keychain (`link_v2` account/service) stays native; TSX reads `devices()` and calls pairing/forget/alias methods. |
| Mobile connection state, conversation/directory snapshot, pending requests, attachment upload state, offline cache metadata | **Rust nshm** | TSX binds accessors; cache files/worker stay native. |
| Mobile route stack, sheet/dialog open state, search/folds, active composer draft/attachments selection, upload progress presentation, voice recording UI state | **Rust `Chat` state + future bridge (current); TSX route-local view state after porting** | Current mobile `Chat` owns drafts/uploads/devices; when screens move to TSX, persist drafts/local prefs with existing `Storage` keys (`drafts_*`, `voice_recognition_lang_v1`, `device_name_v1`, etc.) and keep Rust owning link/cache/device state; native cache is not storage. |
| Theme tokens, motion tokens, icon set | **Per-app `theme.json` + `app/ui` (current) → shared `apps/peno-ui`** | Single source per target; Rust receives theme through `nsh.json` `"theme"` (`tokens_from`/`theme_tokens`) and TSX consumes the same tokens. Keep existing role names/aliases when merging desktop/mobile tokens. |

### 5.5 Reactivity contract

- Components run once: never `const { title } = props` or `const value = signal()` at the top for values that
  can change. Read `props.x` in JSX/closures; use `split` for pass-through components.
- Rust accessors are read in bindings (`{workspaces()}` / `{sessions().length}`) or inside `computed`;
  call module methods to mutate. Get accessors once at module/store load, not inside a component body.
- Use `<If>` for structural branches, `<Each>` for small keyed collections, `<List>` for timelines and any
  collection that can grow. Row functions must not create per-row signals; read `row().field`.
- Branch on item kind with `computed(() => item().kind)` inside a `List` row so reused cells rebuild only on
  kind changes; same-kind item changes update in place.
- Use `computed` for expensive derivations and `resource` for async loads; `effect` only for side effects
  and cleanup. Never use an effect to copy one signal into another.
- Rust changes reach JS one turn later; batch multiple commands/writes in one handler (NSH also batches a
  turn into one commit). Avoid per-frame JS updates: use `AnimatedValue`/`createMotion`/native `transition-*`
  and `List` virtualization for scrolling/streaming.
- High-frequency streaming: daemon already batches deltas at 16–50 ms. Keep shell/commit small: update only
  the streaming item's accessor; avoid recomputing whole transcript projections in TSX (keep grouping/
  filtering in Rust store or computed keyed by revision).

---

## 6. UI component encapsulation and reuse plan

### 6.1 Foundations and rules

- **Baseline controls**: PR #24 already created `apps/desktop/app/ui/` with `Button`, `Card`, `Icon`, `IconButton`,
  `Markdown`, `ProgressBar`, `Segmented`, `Select`, `Switch`, `TextField`, icons and typography, plus
  `app/lib/live.ts` and `apps/desktop/locales/`. The migration grows these into the shared package below instead of starting
  over; the settings tabs are the reference composition.
- **Single design system package (target)** `apps/peno-ui/` holds:
  - `theme.json` — canonical shadcn `cssVars` for light/dark, merged from the current per-app
    `apps/desktop/theme.json` and `apps/mobile/theme.json` (aligning duplicate roles such as
    `sidebar`/`side`, `brand`/`brand-accent`, `surface-subtle`/`soft`), all existing Peno roles: base roles
    (`background`, `foreground`, `card`, `popover`, `primary`, `secondary`, `muted`, `accent`,
    `destructive`, `border`, `input`, `ring`, `sidebar*`, `success`, `warning`) plus custom roles from
    desktop `theme.rs` and mobile palette: `success-bg`, `warning-bg`, `accent-ink`, `accent-line`,
    `surface-subtle`, `code-bg`, `code-foreground`, `danger-bg`, `danger-ink`, `brand-accent`,
    `nav-selected-bg`, `settings-nav-bg`, `rail-bg`, `rail-foreground`, `rail-muted`, `rail-surface`,
    `switch-off`, `radius`.
  - `src/motion.ts` — durations/easings from both DESIGN.md (feedback 120 ms, chevron 140 ms, menu 150–180 ms,
    reduced-motion = immediate) as reusable constants/specs; components use `createMotion`/`createAnimatedValue`,
    `transition-*` classes and `motion-reduce:` + `reduceMotion()` for JS-driven motion.
  - `src/icons.tsx` — single `Icon` component over one SVG family (migrate the existing stroke SVGs from
    `controls.rs`, `ui.rs`, mobile process/sessions files); render via `Image` with a `data:image/svg+xml`
    URI and `tintColor` from a token (or `token("...")`), sized 14–24; never text glyphs (`▾ ✕ ›`) for UI
    icons. Provider marks come from `peno-provider-icons` via the nshm (`providerIcon(agentId, displayName)`),
    rendered with `currentColor` tint.
  - `src/ui/*` — core styled controls wrapping `nsh/base` behavior:
    `Button`, `IconButton`, `Field`, `Input` (styled), `Select`, `OptionRow`, `Switch`, `Segmented`
    (ToggleGroup/Tabs), `Checkbox`, `Radio`, `ListRow`, `Tabs`, `Menu`/`MenuItem`/`Submenu`,
    `Dialog`, `AlertDialog` helper, `Sheet`, `Tooltip`, `Popover`, `Toast`, `Badge`, `Avatar`, `Progress`,
    `Spinner`, `Skeleton`, `Empty`, `Separator`, `Surface`, `ScrollArea`/layout helpers.
  - `src/index.ts` barrel; once extracted, each app's `app/ui/index.ts` re-exports from the shared package
    (`apps/desktop/app/ui` currently holds the first controls and gains a shared re-export without breaking
    app imports).
- **No raw colors/radii/paddings in features.** Use token classes (`bg-background`, `text-foreground`,
  `border-border`, `rounded-(--radius)`, `text-destructive`, `bg-rail-bg`, etc.) or `token("...")` when a
  prop needs a string (e.g. `tintColor`). Add missing roles in `theme.json`, not at call sites. Layout
  props/classes (width, flex, gap, margin, alignment) are the caller's; visual policy (color, radius,
  padding, font sizes) belongs to `ui` variants/sizes.
- **Parts must be styled.** `nsh/base` has no look: every wrapper styles its root and its parts
  (`trackClass`/`thumbClass` for `Switch`, `popupClass`/`itemClass` for `Select`/`Menu`, `class` on
  `Dialog`/`Sheet`, etc.). A component with unstyled parts is invisible even when tests pass.
- **Accessibility/keyboard**: wrap semantic `nsh/base` elements for behavior; every icon button has
  `accessibilityLabel`; use `AlertDialog.show` for destructive confirms; desktop dense targets 24–32 pt,
  mobile 44–48 pt; focus returns on dialog/sheet close; test every overlay and control by pressing it.

### 6.2 Shared component boundaries

| Boundary | Contents | Not allowed |
|---|---|---|
| `apps/peno-ui` | Theme/motion/icons, styled controls, layout primitives, platform variants, component gallery, token/lint tests | Imports from `apps/desktop`/`apps/mobile`, daemon/native modules, domain strings |
| App `app/ui/` (now `apps/desktop/app/ui`) | App-specific theme wrapper/assets, re-exports shared ui, app-only patterns (e.g. provider mark tile, composer quiet trigger); evolves into a thin re-export of `apps/peno-ui` | Raw color/radius values duplicated from design system |
| App `app/features/*` | Pages and domain components: chat timeline/process group/message, composer, sidebar, settings panes, pairing, devices, usage table, automations, bots; `app/features/settings` already exists | Direct `nsh/base` control imports where a `ui` equivalent exists; direct raw style overrides of controls |
| Native/bridge `src/bridge/*.rs` + `app/lib/live.ts` (target TS wrappers under `app/native/`) | Typed wrappers around `Peno`/`MobileNative` exports: `state()` memos, command helpers, error mapping, `isAvailable` checks | UI rendering or styling; duplicate state copies |
| Shared Rust crates | `peno-chat-presentation` rules/labels, `peno-provider-icons` SVG, `peno-link` protocol/E2EE | JS copies of those rules/labels |

### 6.3 Current Rust controls/components → TSX inventory and mapping

#### Desktop shared interactive controls (`apps/desktop/src/ui/controls*`, `theme.rs`, `mod.rs`) → `ui` layer

| Current Rust | Current behavior / contract | Target TSX `ui` component | Wraps / notes | Priority |
|---|---|---|---|---|
| `Button` (`controls/button.rs`) tones `Primary, Secondary, Outline, Danger, Ghost`; sizes `Xs(24), Sm(28), Md(32), Lg(36)`; leading icon, disabled, test id | Solid primary/secondary, outline, soft danger, ghost; opacity press feedback; labels via `tr` | `Button` `variant: primary\|secondary\|outline\|danger\|ghost`, `size: xs\|sm\|md\|lg`, `leadingIcon?`, `disabled?`, `loading?`, `children`, `onPress`, `testID?` | `nsh/base Button`; token classes, `active:opacity-*`, `focus-visible:ring-2`, motion feedback | P0 |
| `IconButton` & `control_icon` tones `Default, Sidebar, OnMedia, Primary`; sizes | 34×34/28×28 etc., named accessibility, hover/press wash, selected state | `IconButton` `variant`, `size`, `icon` (name/SVG), `label` (required accessibility), `selected?`, `disabled?`, `onPress` | `nsh/base Button` around `Icon`; tooltip wrapper optional | P0 |
| `Select` / `select_trigger` / `SelectSize Regular\|Compact` / `SelectTriggerTone Outlined\|Quiet` / `quiet_trigger` | Trigger + popup, option rows, check mark, hover/open trigger chrome, width matched to trigger | `Select` `value`, `items`, `onChange`, `trigger`/`label`, `size: regular\|compact`, `tone: outlined\|quiet`, `searchable?`, `cleanable?`, `disabled?`, `testID?`; `OptionRow` for custom lists | `nsh/base Select` (behavior, keyboard, sheet on phones); style trigger/popup/list/item; `OptionRow` wraps row slots | P0 |
| `OptionRow` (`controls/option_row.rs`) | Leading icon/mark, title, description, trailing check/badge, selected/hover/disabled rows | `OptionRow` `leading?`, `title`, `description?`, `trailing?`, `selected?`, `disabled?`, `onPress`, `testID?` | `nsh/base Button` or `View`+press semantics; selected fill accent, check icon from icon set | P0 |
| `switch_control` (`controls/switch.rs`) | 34×20 switch, thumb charcoal/orange, disabled, labels | `Switch` `checked`, `onChange`, `disabled?`, `label?`, `testID?` | `nsh/base Switch` with `trackClass`/`thumbClass` and checked transitions | P0 |
| `segmented_control` (`controls/segmented.rs`) | Segmented choice with sliding indicator 180 ms / reduced motion immediate | `Segmented` `value`, `options: {value,label,icon?}[]`, `onChange`, `disabled?`, `testID?` | `nsh/base ToggleGroup` (or `Tabs`), style selected indicator; keep native animation/reduced motion | P1 |
| `RowButton`/`RowTone` (`controls/row.rs`) | Full-width row, selected/sidebar-accent, hover ink wash 120 ms, disabled | `ListRow` `selected?`, `disabled?`, `leading?`, `title`, `subtitle?`, `trailing?`, `meta?`, `onPress`, `testID?` | `nsh/base Button`/pressable view with row semantics; desktop 28–36 pt, mobile edge-to-edge 48 pt | P0 |
| `modal_dialog` + `modal_header` (`controls.rs`) | Centered dialog, dim/tinted backdrop, fade, Escape/close, title + close button | `Dialog` `open`, `onOpenChange`, `title`, `description?`, `children`, `footer`, `size?`, `closeOnEscape?`, `testID?`; `AlertDialog` via `AlertDialog.show` | `nsh/base Dialog`; desktop transparent backdrop (no dim per design guide), phones dim; focus management native | P0 |
| `menu.rs` (`MenuEntry` model, application menu) | Native app menu on macOS/Windows/Linux, context menus | `ui/Menu` wrappers (`Menu`, `MenuItem`, `MenuSeparator`, `Submenu`) + `nsh/desktop Menu` for app menu; `ContextMenu` for row actions | `nsh/base Menu`/`ContextMenu` behavior; app menu modeled as data + Rust/native desktop menu bridge | P1 |
| Theme tokens (`ui/theme.rs`) + `tokens_source`/`brand_tokens` | Brand palette, dark/light, custom roles, radius 10 | `theme.json` + `tokens.ts` helpers (`token`), `setColorScheme` | Verified `theme.json` custom roles generate `Tokens`; keep same hex values in JSON | P0 |
| Motion constants (`feedback_ms`, `reduce_motion`, motion specs in chat/voice/mobile) | 120/140/150/180 ms, native transitions/reveals | `motion.ts` tokens + `createMotion`/`createAnimatedValue`/CSS transitions; `motion-reduce:` | Preserve DESIGN.md inventories; reduced motion lands at final state | P1 |
| `ui/format.rs`, `labels.rs`, `i18n.rs` | Token/speed format, localized labels, `tr(en, zh)` | `features/presentation` + `locales/` `t(nsh/i18n)`; shared Rust presentation labels exposed via nshm | Do not duplicate `peno-chat-presentation` rules in TS | P1 |

#### Desktop feature components → TSX features

| Area | Current Rust sources | Target TSX components | Notes / reuse |
|---|---|---|---|
| App shell / window chrome | `lib.rs`, `ui/mod.rs` (`shell`, `daemon_error_banner`, `image_viewer`, drop notice), `ui/sidebar/mod.rs` (`Navigation`, `Directory`) | `App.tsx`, `features/shell/AppShell.tsx`, `ShellWindow.tsx`, `SettingsWindow` (`<Window>`), `ErrorBanner`, `ImageViewer`, `DropNotice` | Main window min 880×560, 76 pt rail, resizable directory; settings dialog window 896×732; macOS drag workaround via nshm |
| Sidebar / workspace directory | `ui/sidebar/{rail,workspace,session,bots,menus,management,empty,rename,icons}.rs` | `features/sidebar/{Rail,NavMenu,Directory,WorkspaceFolder,SessionRow,SearchField,ManagementMenu,RenameDialog,EmptyState,WorkspaceIcon}.tsx` | Use `ListRow`, `List`/`Each` for sessions; folds/search local TSX state; rename dialog shared `ui/Dialog` |
| Chat timeline | `ui/chat/{mod,process,thinking,tools,markdown,time,welcome}.rs` | `features/chat/{Timeline,Message,ProcessGroup,ThinkingBlock,ToolCard,MarkdownView,TurnResult,Notice,ModelSwitchDivider,Welcome}.tsx` | `List` with `keyExtractor` item id; `TextView` for Markdown (streaming + code block copy actions); process rules from `peno-chat-presentation` via nshm; copy/actions in `ui` |
| Composer | `ui/composer/{mod,add_menu,attachments,prompts,queue,selectors,suggestions,voice}.rs`, `status/*` | `features/composer/{Composer,AddMenu,Attachments,QueuePanel,Suggestions,AgentModelTrigger,PermissionTrigger,SendButton,VoiceButton,VoiceStatus,BranchPicker,ContextMeter,SpeedMeter,GitStatus}.tsx` | Composer edit buffer TSX; status details below; voice via TSX `Speech` (after spike) or native wrapper; queue actions call native commands |
| Agent/model/effort picker | `ui/pickers.rs` (`agent_model_picker`, `EffortChoice`, `EffortMenuState`, rails, flyouts) | `features/composer/AgentModelPicker.tsx`, `EffortFlyout.tsx` | Reuse `ui/Select`/`OptionRow`/`Popover`/`Menu`; one composite picker component with presentation flags (`session`, `form`, `settingsDefaults`); native catalog accessor |
| Settings | Existing TSX: `app/features/settings/{SettingsWindow,GeneralTab,AppearanceTab,AdvancedTab,AboutTab}.tsx` + `store.ts`; remaining Rust: `ui::DefaultConfigPicker` (`ui/settings/default_config.rs`, over `ui/pickers.rs`) | Done: `AgentsTab.tsx` + `AgentRow.tsx` over `src/bridge/agents.rs`; port the default picker with the composer; keep `SettingsWindow`/tabs pattern | Already ported: General/Appearance/Advanced/About over `src/bridge/{settings,about}.rs` (`Settings`/`About` modules + `live()`). The default configuration picker is the remaining Rust settings component; continue using `app/ui` controls (`TextField`, `Select`, `Segmented`, `Switch`, `ProgressBar`, `Markdown`) |
| Automations | `ui/automations.rs`, `automations/{editor,schedule}.rs`, `state/automations/mod.rs` | `features/automations/{Page,List,EditorDialog,ScheduleField,RunHistory}.tsx` | Page replaces directory/pane like current; form dialogs; keep `AutomationInput`/schedule validation in Rust types via nshm (re-exported daemon model) |
| Bots | `ui/bots.rs`, `ui/bot_avatars.rs`, `state/bots/*` | `features/bots/{Page,BotSettingsDialog,BotAvatar}.tsx` | Reuse conversation pane components; modal settings; avatars shared `ui/Avatar` or custom |
| Usage / quotas | `ui/usage.rs`, `state/client/store/features.rs` quotas | `features/usage/{UsagePage,UsageTable,QuotaCard,QuotaHeader}.tsx` | Responsive table shared `DataTable` or layout rows; provider marks from native module |
| Remote / pairing | `ui/remote.rs`, `ui/remote/qr.rs`, `ui/remote/share/*` | `features/remote/{RemotePage,PairingController,InvitationQr,PairedDevices,RouteEditor,ShareDialog,DeviceActions}.tsx` | QR SVG generated by native (`qrcode`) or validated TS path; pairing controller in shell window survives navigation; device rows shared `ListRow`; reveal/copy actions |
| Workspace settings | `ui/workspace_settings.rs` | `features/workspace/WorkspaceSettingsDialog.tsx` | Dialog from shared `ui`; fields/pickers |
| Labels/menus | `ui/menu.rs`, `ui/labels.rs` | `features/shell/AppMenu.ts` + `nsh/desktop Menu` | Desktop application menu item model; context menus in `ui/Menu` |

#### Mobile components → TSX features

| Current Rust | Current behavior | Target TSX | Notes |
|---|---|---|---|
| `ui.rs`: `action_button`, `row_control`, `icon_control`, `header_icon_control`, `field_clear_button`, `paste_inline_button`, `disclosure_chevron`, `link_progress`, `close_icon_button`, `trust_note`, `skill_row`, `skill_menu` | 44–48 pt controls, contrast roles, press wash, disclosure rotate 140 ms, progress ring, inline field buttons, skill menu | Shared `ui/{Button,IconButton,Field,InlineButton,Disclosure,ProgressRing,Sheet,Menu}` + feature-specific `TrustNote`, `SkillMenu` | Reuse shared controls; mobile sizes via `platform.select` or explicit `size="touch"` variant; no raw colors |
| `ui/loading.rs` | Signal mark spinner, skeleton bubbles/bars, conversation loading, accessible status | `ui/{Spinner,Skeleton,Empty}` + `features/chat/ConversationLoading` | Reduced motion stops spin; live region status |
| `ui/folders.rs` | Desktop switcher card, workspace icon map (built-in SVG ids + labels), workspace groups, disclosure | `features/home/{DesktopSwitcher,WorkspaceIcon,WorkspaceGroup}.tsx` | Icon data shared or moved to `peno-ui/icons`; workspace actions in sheet/context |
| `ui/sessions.rs` | Session row, agent tile, status color, search/hairline, empty states, loading, new-session button | `features/home/{SessionRow,AgentTile,SearchHeader,EmptyState,NewSessionButton}.tsx` | Uses `ListRow`/`Avatar`/`Empty`; provider marks from native; title/preview/subtitle rules shared with presentation crate |
| `ui/sheet.rs` | Native sheet wrapper with sections/rows/actions | `ui/Sheet` + `ui/SheetSection`/`ui/SheetRow` (composition helpers) | Wraps `nsh/base Sheet`; handles safe areas/back/Escape/detents |
| `ui/process.rs` | Process header, indicators, copy button/action, disclosure, branch | `features/chat/{ProcessGroup,ProcessHeader,Indicator,CopyButton}.tsx` | Shared with desktop chat process components where platform differences allow |
| `ui/usage.rs` | Horizontal quota chips, usage detail sheet | `features/usage/{UsageChips,UsageDetailSheet}` | Token colors; provider icons; stale/error states |
| `chat/pairing.rs`, `chat/connection.rs`, `chat/devices/*`, `device_name.rs`, `speech_prefs.rs` | Pairing form, status/reconnect card, device list/profile/alias/rename/unpair, this-phone name, speech language | `features/pairing/{PairingPage,PairingForm,InviteInput,GuideDisclosure,ReconnectCard,VerificationCode}`; `features/devices/{DevicesPage,DesktopList,DesktopRow,AddDesktopSheet,AliasDialog,ThisPhoneSection,DiagnosticsSheet,SpeechLanguageSheet}` | Native façade exposes invite validation, pairing state, retry/forget, device names, locale; UI uses `Field`, `Button`, `Sheet`, `AlertDialog` |
| `scan.rs` | Full-screen scanner, torch/QR framing, photo picker decode, permission/settings handling | `features/pairing/{ScannerSheet,ScannerViewport,PhotoImportFallback,ScanNotice}` | Wrap TSX `nsh-scanner` `ScannerView`/`Scanner` (or native view adapter if needed); offline decode + `Invite::parse` via nshm |
| `chat/index.rs`, `chat/mod.rs`, `chat/draft_session.rs`, `chat/state/*` | Home/directory, new-session draft page, chat state commands/replies/open handling | `features/home/HomePage`; `features/chat/{ChatPage,ChatHeader,DraftPage,ChatOptionsSheet,Composer,Attachments,Queue,ApprovalBar,Notices,Search}` | Nav stack routes; local folds/disclosure; commands to nshm; cache banners |
| `chat/conversation.rs`, `chat/rows.rs`, `chat/preview.rs`, `chat/controls.rs`, `chat/skills.rs`, `chat/attachments.rs`, `chat/voice.rs`, `chat/offline_cache.rs`, `chat/usage.rs` | Conversation page, message rows/process, attachments/preview, controls/skills, voice, offline cache UI/state, usage | `features/chat/{ConversationPage,MessageList,ProcessGroup,MessageActions,Composer,AttachmentsSheet,AttachmentPreview,OptionsSheet,SkillPicker,VoiceStatus}`; native `cache` worker + accessors | Use `List` timeline; `TextView` Markdown; `Speech` TSX or native; uploads/attachment frames stay native |
| `chat/i18n.rs` (1293 LOC), `i18n.rs` | All en/zh strings and error mapping | `locales/en.json`, `locales/zh-CN.json` + `t()`; shared chat/error labels via presentation nshm | Move all strings in the rewrite; add parity tests for both locales |

### 6.4 Prop and variant contracts (examples)

| Component | Props (shape) | Variants / states | Slots / events | Wraps |
|---|---|---|---|---|
| `Button` | `variant?: "primary"\|"secondary"\|"outline"\|"danger"\|"ghost"`, `size?: "xs"\|"sm"\|"md"\|"lg"`, `disabled?`, `loading?`, `leadingIcon?`, `children`, `onPress?`, `testID?`, `class?` (layout only) | hover, pressed, focus-visible, disabled, loading (busy + disabled), selected for toggles | leading icon, label/children | `nsh/base Button` |
| `IconButton` | `variant?: "default"\|"sidebar"\|"onMedia"\|"primary"`, `size?`, `icon`, `label` (a11y, required), `selected?`, `disabled?`, `onPress?`, `tooltip?` | hover wash, active opacity, selected accent, focus ring | icon, optional badge | `nsh/base Button` + `Icon` |
| `Field` | `label`, `value`, `onChange(value)`, `error?`, `help?`, `multiline?`, `masked?`, `keyboardType?`, `returnKeyType?`, `onSubmit?`, `disabled?`, `ref?` | focus, invalid (`accessibilityState.invalid` + described by error), disabled, multiline | label above, input, help/error below | `nsh/base Input` (features never import base input) |
| `Select` | `value: string\|null`, `items: {value,label,icon?,description?,disabled?}[]`, `onChange(value)`, `trigger?`, `label?`, `size?: "regular"\|"compact"`, `tone?: "outlined"\|"quiet"`, `searchable?`, `cleanable?`, `disabled?`, `testID?` | open, selected, focused item, disabled, empty/search-empty | trigger, leading icon, popup rows/check | `nsh/base Select` (not Popover+list) |
| `Switch` | `checked`, `onChange(checked)`, `disabled?`, `label?`, `testID?` | checked/unchecked, hover, active, disabled | track + thumb (+ label) | `nsh/base Switch` with styled parts |
| `ListRow` | `selected?`, `disabled?`, `leading?`, `title`, `subtitle?`, `trailing?`, `meta?`, `onPress?`, `onLongPress?`, `testID?` | selected, hover ink wash, pressed, focus-visible, disabled | leading/trailing slots, subtitle | semantic press target (Button/View with role) |
| `Dialog` | `open`, `onOpenChange(open)`, `title`, `description?`, `children`, `footer?`, `size?: "sm"\|"md"\|"lg"`, `closeOnEscape?`, `closeOnBackdropPress?`, `testID?` | fade/none (reduced motion), focus trap/return, validation inside form | header, content, footer actions | `nsh/base Dialog` (destructive confirms use `AlertDialog.show`) |
| `Sheet` | `open`, `onOpenChange(open)`, `side?`, `detents?`, `title?`, `children`, `footer?`, `testID?` | slide/fade, swipe/backdrop/Escape dismiss, keyboard insets | header/content/footer | `nsh/base Sheet` |
| `Icon` | `name` or `svg`, `size?` (14/16/18/20/24), `tone?: token role`, `decorative?` | tint follows token/appearance | — | `Image` data URI SVG or SVG asset; hidden from a11y when decorative |
| `ProcessGroup` | `group` accessor (from Rust store), `expanded` keyed map, `awaiting`, `live`, `onToggle` | collapsed/expanded/manual, live preview, pending approval forced open, settled | header summary, preview rows, body slots | `Collapsible`/native reveal + `ui` controls; copy action |
| `Timeline` | `items` accessor/list source, `sessionId`, `onLoadOlder`, `onApproval`, `onCopy` | empty/loading equivalence, streaming tail, recycled cells, scroll anchoring | row kinds: user, assistant, thinking, tool, notice, turn result | `List` + `TextView` + `ui` |

### 6.5 Build order (internal rewrite sequencing)

These are internal implementation slices on the migration branch, not a production incremental rollout.

1. **Foundations**: keep growing `apps/desktop/app/ui` controls, merge per-app `theme.json` roles into
   `apps/peno-ui` (theme/tokens/motion/Icon), add missing core controls (Dialog, Sheet, ListRow, Menu,
   OptionRow, Badge/Spinner/Empty/Toast), gallery page, token/motion/contrast tests, and add `theme.json`
   parity checks with Rust `tokens_from`/`theme_tokens`.
2. **Independent screens** (low shared state; fast feedback while building confidence): finish Settings
   Agents tab, then Usage, Automations, Bots, Remote pages, workspace settings dialog; port each with a
   `src/bridge/<feature>.rs` module + `app/lib/live.ts` subscription and TSX tests.
3. **Chat primitives**: MarkdownView (`TextView`), Message, ProcessGroup, ThinkingBlock, ToolCard,
   TurnResult, CopyButton, Timeline (`List`) — validated with trace tests and kill-criteria benchmarks.
4. **Composer**: input + send/stop/queue slot, attachments, agent/model picker, permission selector,
   suggestions/skills, status row, voice.
5. **Chrome**: desktop sidebar/rail/directory/rename, settings window/agents installation, image viewer,
   folder drop; mobile Home/Pairing/Devices/Scan and Chat page shells.
6. **Delete legacy Rust UI**: remove the old Rust UI components/modules and UI-only tests in the cutover
   release, keeping only the nshm exports (facade modules/classes and native helpers) that the TSX app
   actually imports.

---

## 7. Architecture optimizations to do with (or before) the migration

### 7.1 Split daemon contract from daemon implementation

**Stage 1 done (2027-01-01):** `daemon-api/` (`peno-daemon-api`) now owns the local IPC contract:
`Endpoint`, `ENDPOINT_FILE`, `FailureKind`, `DeviceState`, `DevicePhase`, `DeviceInfo`, `HostStatus`,
`DesktopMessage`, `classify_device_phase`, `state_dir`/`endpoint_path`/`read_endpoint`, and re-exports
`Command`/`View`/`AttachmentMeta` from `peno-protocol`. `peno-daemon` re-exports these types so no daemon
path changed; `apps/desktop` imports its DTOs (`DesktopMessage`, `DeviceInfo`, `DevicePhase`, `DeviceState`,
`HostStatus`, `Endpoint`) from `peno-daemon-api`, and CI tests/clippy/format the new crate. Wire-shape
tests cover `Endpoint`, `DesktopMessage` and device-phase escalation.

**Stage 2 done (2027-01-02, through `bd157c1`):** `peno-daemon-api` now owns the full client contract:
`StateSnapshot` and its nested DTO closure (`state/`), local IPC frames and transport (including `BUILD_ID`,
`ServerMessage<S = Value>`, bounded JSONL helpers and endpoint rotation), provider metadata (`provider.rs`
and `agent/`), `quota`, `process_tree`, git branch/exec helpers (`state/git/`), `env_overrides`, `i18n`
core and agent `detect`, alongside the Stage 1 helpers (`host_name`, `private_file`, `proxy`, `windows`).
`peno-daemon` re-exports these modules so daemon paths and wire/serde shapes — including `state.json` —
are unchanged; provider-specific quirks stay inside `peno-daemon`. `apps/desktop` production builds have
zero `peno-daemon` dependency: the full daemon is optional behind the `in-process-daemon` Cargo feature,
enabled only via a dev-dependency for tests.

Two cross-crate invariants to preserve when touching `daemon-api/`:

- `daemon/build.rs` and `daemon-api/build.rs` must hash the **same source set** so both crates compile
  the identical `PENO_DAEMON_BUILD_ID` used by the stale-daemon handshake.
- `env_overrides` and `i18n` are shared contract state; daemon and desktop consume the same definitions
  from `peno-daemon-api` rather than forking override tables or localized labels.

Verified: daemon-api 75 tests; daemon 351 + 21 + 10 + 3 + 3 + 5 tests; desktop 83 unit + 1 `agent_install`
+ 182 e2e tests; clippy, `cargo fmt --check` and `nsh check` clean.

Original plan:

- `Endpoint`, `DesktopMessage`, `ServerMessage`, `StateSnapshot` and nested session/workspace/item DTOs,
  `Command`/`View` re-exports from `peno-protocol`.
- Used by `daemon` (server side), the desktop native crate (`src/bridge/` now, `ext/peno-native` target), tests.
- Keep `peno_daemon` as a dev-dependency/feature of the desktop nshm only if in-process test daemon is
  still needed; production nshm depends only on the contract crate + `peno-chat-presentation` +
  `peno-provider-icons` + updater/install crates it actually uses.
- Benefits: smaller desktop binary and faster `nsh check`/`nsh test` host builds; clear layer boundary
  (protocol/client cannot pull in agent adapters/tokio daemon runtime accidentally); makes future TSX or
  native clients cheaper.
- Cost: one-time extraction of serde types and daemon imports; update lockfiles/tests. Do it during the
  foundation stage before the screen rewrite so the new nshm starts clean.

### 7.2 One token source, one component source

- Merge the existing `apps/desktop/theme.json` and `apps/mobile/theme.json` (desktop `sidebar*`/`rail-*`,
  mobile `side`/`soft`/`brand`/`hero-dark`/`viewer`) into `apps/peno-ui/theme.json` with aliases where role
  names differ, and keep values identical to the Rust constants still used by unported screens
  (`ui/theme.rs` on desktop, `theme_tokens` + constants in mobile `lib.rs`). Both apps point `nsh.json`
  `"theme": "../peno-ui/theme.json"`; TSX classes and Rust `theme()` reads stay in sync through
  `tokens_from`/`theme_tokens`.
- Native Rust helpers can read theme roles through NSH's theme tokens where needed; add a test asserting
  every token used by `ui` exists in `theme.json`, and no raw hex/RGBA/palette classes appear in
  `ui`/features (small grep/AST test in CI).
- Shared icons/illustrations move into one package; provider marks remain in `peno-provider-icons` to keep
  the daemon parity test and SVG source single-sourced.

### 7.3 Performance and virtualization

- **Chat timeline**: use `<List>` with stable `keyExtractor` (item id), `estimatedItemSize`, `initialScrollAtEnd`
  / `autoscrollToBottomThreshold` and `ref.scrollToIndex` for preserved reading position. Row cells are
  recycled: per-item expansion/fold state lives in a `Record<id, boolean>` signal in the page/store; no
  `signal()` inside a row. Branch row kinds with `computed(() => item().kind)` so reused cells rebuild only
  when kind changes.
- **Streaming text**: `TextView` with `markdown` + `options={{ streaming: true }}` and `streamingCaret`
  updates only changed blocks natively; feed it the item's accessor/string, not a full re-parse in JS.
  Keep markdown/grouping rules native or memoized (`computed`), never sort/format whole transcripts per
  token.
- **Rust→TSX data**: expose per-entity and per-item accessors; avoid crossing large snapshots every 16–50 ms.
  Apply daemon deltas in Rust store and update only changed signals. Measure with `nsh test --trace` and
  `nsh test --target macos --headless --trace` for mount items/commit cost; target no full-list remounts
  during append/streaming.
- **Motion**: animate natively (`createMotion`, `createAnimatedValue`, CSS transitions, native reveal/
  `LayoutAnimation`), not per-frame JS writes; honor `reduceMotion()`/`motion-reduce:`.
- **JS call budget**: keep event handlers/computed light; heavy work (QR decode, image resize, markdown
  parsing, presentation grouping, updater download) stays in Rust/nshm or off the interaction path.

**Measured (2027-01-01, headless `nsh test --trace`, debug build, fake CLI at about 20 deltas/s).**
Session tree: streaming text does not rebuild it; a turn rebuilds it 6 to 7 times (0.25 ms in Rust at
200 sessions, 1.9 ms at 2000). The bridge still sends the whole tree, and TSX keeps unchanged rows'
identity (`app/lib/share.ts`), which cut a turn's view ops at 200 sessions from 610 to 13. The tree is
not virtualized: the first render of 2000 sessions took one 473 ms commit.

Typing latency was traced to the composer's synchronous `set_draft` RPC in `sync_draft_title`: at 200
sessions, 27 calls took 1034 ms of 1133 ms total typing time (mean 38 ms/call) because the daemon
publishes a full snapshot reply for every draft change and the client applied it synchronously. Even
discarding the reply still left ~14 ms/call for the daemon's full-snapshot publication, so draft
persistence is now debounced 250 ms off the keystroke path (`DraftSyncGate` in
`src/state/client/transport.rs`, `Store::schedule_draft_sync`), with generation tracking so a send
cancels stale writes, and an immediate flush before every other daemon RPC or composer unmount so
navigation never drops a draft session. Measured 24 characters with `nsh test --trace`,
before → after: 0 sessions 116 ms → 19 ms, 200 sessions 494 ms → 17 ms,
2000 sessions 18.2 s → 79 ms.

Chat timeline (TSX `app/features/chat/` over `src/bridge/chat.rs`): Rust exposes a lightweight row
index (`Chat.rows()`) and one cached `Memo<RowView>` per stable item key (`Chat.row(key)`), so a
streamed delta invalidates only that row's memo; `List` uses `initialScrollAtEnd` and
`maintainVisibleContentPosition` with virtualized cells. With 200 saved sessions and a 20-word slow
reply (about 40 deltas), streaming produced 59 commits, 687 view ops total (max 111 per commit),
median 882 µs / p95 3159 µs / max 6137 µs, with ~2850 mounted nodes throughout — no full-list
remounts. Typing with the TSX timeline after the draft-sync debounce: 19 ms / 17 ms / 79 ms at
0 / 200 / 2000 sessions.

**Measured kill criteria (2027-01-02, debug headless builds):**

- **10k messages (mobile TSX timeline)**: `apps/mobile/tests/timeline_perf.rs`
  (`cargo test --manifest-path apps/mobile/Cargo.toml --locked --test timeline_perf -- --ignored --nocapture`)
  seeds a cached 10,000-message conversation and opens it on a manual clock. Opening took 121 ms
  (4 batches, 1982 mount items, max 1254); scrolling 4000 points across 400 display frames took 50.5 ms
  (891 mount items, max batch 1254). `List` stayed virtualized with no full-list remount.
- **100 tok/s streaming (desktop TSX timeline)**: `tests/fixtures/fake-claude.py` with
  `NSH_FAKE_CLAUDE_SLOW=0.01 NSH_FAKE_CLAUDE_STREAM_CHARS=4 NSH_FAKE_CLAUDE_REPLY_WORDS=800`
  (4 chars per 10 ms ≈ 100 tok/s) against `nsh test --trace`, 200 saved sessions, ~1000 deltas.
  Streaming produced 627 commits, 8456 view ops total (max 139 per commit), 6988 mount items total,
  median 462 µs / p95 651 µs / max 5113 µs, with ~2837 mounted nodes throughout — no full-list
  remounts and the reply completed.
- **10k messages (desktop TSX timeline)**: `nsh test --trace` with a 10,000-line Claude transcript
  (5,000 user + 5,000 assistant items) seeded in a temp daemon `state.json` and `~/.claude/projects`
  (`/tmp/peno-test-env/perf10k-desktop.sh`), 1180×760 window. Opening took 3 commits totaling
  ~110 ms (45.5 / 12.1 / 53.0 ms, 1970 mount items, max batch 1016, 488 mounted nodes); scrolling
  4000 points up and back produced 63 + 64 commits, median 122 / 121 µs, p95 10129 / 3541 µs, max
  12517 / 4228 µs, with max batch 88 / 69 — `List` stayed virtualized with no full-list remount.
- **Gaps still unmeasured**: frame-rate/CPU on physical iOS/Android and desktop hosts, and CJK IME
  composition and cross-line copy/selection under the same loads.
- Full measurement methodology, raw traces and kill-criteria analysis live in
  [UI TSX performance report](ui-tsx-performance.md).

### 7.4 i18n and shared presentation

- Desktop TSX strings now live in `apps/desktop/locales/{en,zh-CN}.json` (444 paired keys) and are read
  through `nsh/i18n` `t()` with typed keys generated into `.nsh/types/nsh/translations.d.ts`; `app/lib/i18n.ts`
  is removed. `LanguagePreference::Auto/English/Chinese` maps to `set_locale(None/"en"/"zh-CN")` in
  `src/i18n.rs::apply_language` and persists the existing `language` Storage key, so both TSX catalogs and
  Rust `tr` follow the same locale. Rust `src/i18n.rs` keeps `tr` for bridge strings and shared domain
  labels; unit tests assert locale catalog parity (same keys, non-empty values, matching `%{...}` placeholders)
  and that every `t("...")` key in `app/` exists in both catalogs. Mobile TSX has its own
  `apps/mobile/locales/{en,zh-CN}.json` catalogs with the same parity test; most user-facing mobile
  strings are localized in `apps/mobile/src/i18n.rs` and delivered through bridge state DTOs.
- Shared domain output: process group titles/summaries, tool action labels, permission/effort labels,
  message previews, speech error text and Link errors stay in `peno-chat-presentation` / `peno-link` /
  daemon, exported through nshm synchronous functions or localized at command time. Avoid two copies of
  the same en/zh strings; add parity tests for both locales and no hardcoded English in shared `ui` (labels
  are props or keys).
- The rewrite replaces the legacy Rust `tr(en, zh)` UI string table with `locales/` catalogs; temporary
  internal comparisons against the old Rust strings during development are not shipped as a dual text
  system at cutover.

### 7.5 Mobile bridge and TSX shell (first slice, done 2027-01-02)

`apps/mobile/src/chat/bridge.rs` is the mobile seam: `chat()` creates one `Chat` in its own reactive root
(shared by TSX modules and the Rust screens still mounted), `MobileShell.state()` publishes routes, scan
sheet state and page titles, and `MobileShell` commands handle native pop cleanup
(`dismiss_route`), scanner close and URL-scheme invitations. `AppShell.tsx` uses `createNavStack` and
`NavPage`, deriving the stack from Rust `MobileShell.state()` and reporting native pops through
`NavPage.onDismiss` → `MobileShell.dismissRoute`. Rust owns the route stack; writing TSX routes back
into Rust via `NavStack.onChange` races with native dismissal and produces a reactive push/pop loop, so
TSX never writes routes back. `ConversationHeader.tsx` renders the header title/status and the
session actions sheet over `src/chat/bridge/header.rs` (`Header.state()`, `setMenuOpen`, `rename`,
`pin`, `archive`, `delete`); Rust owns the status text, tone, action labels, native confirmation
dialogs and command dispatch. `WorkspaceSettingsSheet.tsx` renders the per-workspace name/icon sheet over
`src/chat/bridge/workspace_settings.rs` (`WorkspaceSettings.state()` + commands for name editing,
built-in icons, image upload, repository icon refresh, clear and removal); Rust owns the icon cache,
image pick, native confirmation dialogs and command dispatch, with built-in icon markup/labels shared
from `src/ui/workspace_icons.rs`. `ScanSheet.tsx` renders the QR scanner sheet chrome, guidance and actions over
`src/chat/bridge/scan.rs` (`Scan.state()`, `close`, `pickFromPhotos`, `openSettings`); Rust keeps the
native `ScanCamera` viewfinder (`scanner_view`, QR decoding, torch, photo picker and invite
validation). Artwork/illustration hosts remain thin Rust components. The pre-TSX Rust `nav_stack` (`RustShell`), home directory,
pairing form, usage meters and their shared UI helpers are gated `#[cfg(test)]` for Rust layout
tests. Link v2/E2EE/Keychain/push/offline cache stay in Rust. All 15 `pairing_ui_flows.rs` tests
and the contrast audit run against the TSX entry (`tests/common/tsx_app.rs`) and pass.

The **My desktops / settings** route is now `apps/mobile/app/features/devices/DevicesScreen.tsx` over
`src/chat/bridge/devices.rs` (`Devices.state()` + commands for selection, alias/device-name dialogs,
notifications, speech language, unpair and update checks). The speech-language sheet is now
`apps/mobile/app/features/devices/VoiceLanguageSheet.tsx` over the existing `Devices` bridge
(`voiceLanguageOptions`, `setVoiceLanguage`, `setVoiceLanguageSheetOpen`); superseded Rust
list/row/sheet UI is `#[cfg(test)]` for the existing Rust layout tests. Keyed `Each` desktop cards take `Accessor<DesktopCardView>` props so host-name and
status updates re-render instead of freezing the recycled row.

The **Home sessions directory** is now `apps/mobile/app/features/home/HomeScreen.tsx` over
`src/chat/bridge/home.rs` (`Home.state()` + commands for search, disclosure folds, new session,
conversation navigation, workspace settings/removal and session rename/pin/archive/delete). Rust
computes workspace/session presentation, localized labels, relative ages and search filtering; the
usage carousel, usage-detail sheet and empty-state illustrations stay thin native slots while the
workspace settings sheet is rendered by `WorkspaceSettingsSheet.tsx`. Keyed `Each` rows pass `Accessor` props so folded groups and updated rows stay
reactive. Desktop Link v2 e2e tests pair against the built mobile TSX bundle
(`apps/desktop/tests/common/mobile_tsx_app.rs`) instead of the now-blank Rust `Shell` root.

The **offline pairing / reconnect** route is now `apps/mobile/app/features/pairing/PairingScreen.tsx` over
`src/chat/bridge/pairing.rs` (`Pairing.state()` + commands for invitation editing, clipboard paste,
connect, scan, device navigation and guide disclosure). Rust keeps invite validation, clipboard/
scanner tasks and the Link v2 connection; `PairingArt` and `PairingGuide` are thin native slots
while the connecting/SAS/reconnect states are rendered by `ProgressScreen.tsx`. The superseded Rust
pairing header/form is deleted. TSX bridge-driven class changes use
`classList` (not precomputed `class` strings) so reactive state transitions keep foreground/background
colors in sync; the WCAG contrast audit covers both light and dark appearances.

The **conversation page** is now `apps/mobile/app/features/conversation/ConversationScreen.tsx` over
`src/chat/bridge/conversation.rs` (`Conversation.state()` for the truncation/offline banners and
composer availability). TSX owns the page layout, safe-area/keyboard padding and banners, while Rust
The pre-TSX Rust
`conversation()` view is retained under `#[cfg(test)]` for Rust layout tests. Desktop Link v2 e2e
settings tests and the cached-offline conversation flow exercise the TSX page.

The **composer** is now `apps/mobile/app/features/conversation/ComposerScreen.tsx` over
`src/chat/bridge/composer.rs`. Rust owns the draft, voice dictation, slash-command completion and
send/stop state; focus, blur and caret requests are published as generation signals instead of
`ElementRef` so TSX can own the `<Input>` while Rust layout tests keep working. Inline trigger
suggestions and the model/effort pill stay thin native slots.
`skills::Picker` is created in the `chat()` reactive root so its signals outlive memo recomputes.

The **conversation timeline** is now `apps/mobile/app/features/conversation/TimelineScreen.tsx` over
`src/chat/bridge/timeline.rs`. Rust keeps the message projection, disclosure state, process labels,
attachment preview selection and pagination; `Timeline.state()` publishes a lightweight row index
(unchanged by streaming text) and `Timeline.row(key)` caches one `Memo<TimelineRowView>` per stable
row id so a streamed delta only pushes the affected cell into TSX. TSX owns the virtualized `List`,
agent headings, user bubbles, Markdown `TextView` streaming with code panels/`DiffView`, process
and step disclosures, notices, model-switch dividers, copy actions and empty/loading states.
Superseded Rust timeline rendering is gated `#[cfg(test)]` for the retained Rust layout tests.

The **conversation notices** are now `apps/mobile/app/features/conversation/NoticesScreen.tsx` over
`src/chat/bridge/notices.rs`: approval decisions, queued prompts and queue actions, permission
notices, draft attachment strip and upload progress, file status, voice notices, error and
read-only banners. Rust computes the localized DTOs and executes every command; the superseded Rust
notice panels are gated `#[cfg(test)]` for retained Rust layout tests.

The **add-attachment sheet** is now `apps/mobile/app/features/conversation/AttachmentSheet.tsx` over
`src/chat/bridge/sheets.rs` (`AttachmentSheet.state()` + `set_open`, `closed`, `choose`). Rust keeps
the deferred system photo/file picker and voice dictation; TSX owns the sheet surface, header and
action rows. `onClose` runs the deferred picker after the exit animation, matching the native host.
The superseded Rust `attachment_sheet()` / `attachment_sheet_host()` are gated `#[cfg(test)]`.

The **chat options sheet** is now `apps/mobile/app/features/conversation/OptionsSheet.tsx` over
`src/chat/bridge/sheets.rs` (`OptionsSheet.state()` + `set_open`, `back`, `done`, `set_query`,
`select`). Rust computes all six subpages (home, workspace, agent, model, effort, permissions),
including workspace search and provider SVG marks, and dispatches every control command through
`select`; TSX renders the sheet surface, header, summary rows and `Radio` groups. Superseded Rust
options UI is gated `#[cfg(test)]` for retained Rust layout tests.

The **attachment preview overlay** is now
`apps/mobile/app/features/conversation/PreviewScreen.tsx` over `Preview.state()`,
`Preview.close()` and `Preview.copy_name()` in `src/chat/bridge/sheets.rs`. Rust keeps the
cached attachment data, sent-image replay and clipboard command; TSX renders the fullscreen
image `Dialog` (zoom, metadata, close) and the file-details `Sheet`. Superseded Rust
`Previews::overlay()` is gated `#[cfg(test)]`.

The composer's **voice recording status and actions** are now TSX in `ComposerScreen.tsx` over
`Composer.state()` (`voiceActive`, `voiceListening`, `voiceStatus`, cancel/done labels) and
`Composer.cancelVoice()` / `Composer.finishVoice()`; the waveform uses native `createMotion` and
obeys `reduceMotion()`. Superseded Rust `recording_status()` / `recording_actions()` and the
`ComposerRecordingStatus` / `ComposerRecordingActions` slots are deleted (`#[cfg(test)]` on the
Rust layout helpers).

The **Add desktop sheet** is now `apps/mobile/app/features/devices/AddDesktopSheet.tsx` over
`src/chat/bridge/add_desktop.rs` (`AddDesktop.state()` + commands for invitation editing, paste,
scan, connect, SAS confirmation, cancel and close). The offline invitation form is shared with
`PairingScreen.tsx` through `app/features/pairing/InvitationForm.tsx`; TSX renders the modal
`Dialog`, header and SAS progress view, with `PairingArt` kept as a thin native slot. Superseded
Rust `add_desktop_sheet()` / `add_desktop_page()` and the `AddDesktopSheet` slot are gated
`#[cfg(test)]`.

The **Home usage carousel and detail sheet** are now `apps/mobile/app/features/home/UsageScreen.tsx`
over `src/chat/bridge/usage.rs` (`Usage.state()` + `refresh_all`, `refresh_provider`, `open_detail`,
`close_detail`). Rust computes chip readings, quota windows, reset/relative labels and provider SVG
marks, and caches a clock signal so relative labels stay fresh; TSX renders the horizontal chip
strip, `Progress` meters and the detail `Sheet`. The `HomeUsageCarousel` / `HomeUsageDetailSheet`
native slots are removed; a bridge unit test covers the chip/window/detail DTO projection.

The **connecting, SAS verification and reconnecting states** are now
`apps/mobile/app/features/pairing/ProgressScreen.tsx` over `src/chat/bridge/progress.rs`
(`Progress.state()` + `confirm`, `cancel`, `retry_now`, `toggle_log`, `copy_diag`,
`confirm_forget`). Rust owns the phase, SAS code, localized status/reconnect text and diagnostic
entries (`approval_code` is retained across the `Waiting` phase); TSX renders the spinner, SAS
confirmation, reconnect reason/detail, recent activity and action buttons with native `createMotion`
honoring `reduceMotion()`. The `PairingProgress` native slot is removed.

---

## 8. Testing and verification strategy

| Layer | Gate / tool | What it covers |
|---|---|---|
| Rust domain & native facade | `cargo test` in `ext/<crate>` (run by `nsh test`) | Reducer/store, IPC framing, protocol conversion, pairing/link logic, cache, presentation rules, installer/updater helpers, serialization |
| TSX behavior | `nsh test` (`*.test.tsx`, headless, hardened) | Component behavior, routing, dialogs/sheets/menus/selects/switches, state updates, accessibility names/roles, reduced motion paths; stub native exports with `open(entry, { modules: { "peno/native": {...} } })` for isolated UI or use real crate for integration. Note: stubs cannot replace `Accessor` exports; stub commands/data methods or test through real nshm state. |
| Cross-boundary integration | `nsh test` linked with nshm, temp daemon dir / fake CLI fixtures, network stubs | TSX UI ↔ real Rust store ↔ fake daemon or in-process test daemon; ensures accessors update and commands work; existing daemon e2e suite stays unchanged. |
| Platform input/controls | `nsh test --target macos/ios/android --headless` or device test (`scripts/mobile-test`) | Native sheets/dialogs/menus, keyboard, IME, scanner camera fake/device, real window chrome, safe areas. Headless does not draw pixels, so use screenshots via `app.screenshot` for visual review on macOS and simulators. |
| Performance | `nsh test --trace`, `nsh run --trace`, `--fps`; kill-criteria benchmarks | Append/stream mount item counts, list recycling, 10k-message scroll frame rate, 100 tok/s streaming CPU/anchor, CJK IME composition, cross-line copy selection |
| Type & bundle checks | `nsh check` + `nsh build` | `nsh check` is the only type check; `nsh build` reports unknown classes, text-in-View, missing assets, props taken apart, capability typos. Treat build warnings as findings. |
| Visual/design QA | Design Guides finishing checklist, light/dark screenshots, reduced motion, mobile 44pt/desktop density | Radius, typography, spacing, states, hover/pressed/focus, motion inventory; component gallery review |
| Release/package smoke | `nsh package --target ...`, `scripts/verify-release`, Android release workflow, iOS TestFlight flow | Crate metadata merge (speech/push/camera permissions/entitlements), updater config/signature, binary size/startup measurements |

Testing rules during migration:

- **Port all existing Rust tests (265 desktop + 139 mobile = 404 as of PR #24)**: every test is mapped in a
  tracking checklist to a TSX/headless test or, where the behavior now lives in the Rust crates/bridge, to a
  retained Rust unit test. UI/flow/layout tests become `*.test.tsx` headless tests (selectors `id:`, `role:`,
  `label:`, `text:`); pure native/domain tests stay `cargo test` and remain linked into `nsh test`. The
  existing Rust e2e helpers already mount the TSX entry via `tests/common/tsx_app.rs`, so ported flows can
  keep using fake daemon/CLI fixtures without real agent CLIs. Maintain a parity checklist per screen:
  desktop/mobile, light/dark, en/zh, keyboard and screen reader names, reduced motion,
  empty/loading/error/offline states.
- Use `testID` sparingly for structural hooks (matching existing `test-id`s where tests depend on them);
  prefer role/label queries for user-visible controls.
- Keep the `peno-daemon` e2e suite (fake CLIs, golden JSONL, Link fixtures) unchanged as the invariant
  behind the UI rewrite.

---

### 8.1 Known flakiness

`default_thinking_and_permission_for_new_sessions_persist` failed intermittently with the thinking-level
label not updating. The original failure was never reproduced directly. The cause is inferred: a model
catalog update rebuilt the open flyout's rows, so a press could land on a replaced row.
`thinking_level_flyout_survives_a_model_catalog_update` reproduces that mechanism deterministically.
Restart tests that edit `state.json` must stop the daemon with the e2e `stop_daemon` helper:
`shutdown_blocking` returns before the daemon's final save, which could overwrite the edit
(`model_effort_levels_are_remembered_per_model_across_restarts` failed about 1 run in 25 for this reason).

Background model probes also share the fake CLI logs, so assertions on launch lines must select the
session's directory.

## 9. One-shot full migration plan and milestones

### 9.1 Strategy: one release-level switch, no production dual-stack

Peno is pre-release with no online users. The migration therefore does **not** keep a long-lived Rust+TSX
coexistence layer, runtime feature flags, production per-screen dual-run, or rollback to the old Rust UI.
Instead:

- **Single cutover**: both apps are rewritten fully in TSX and switch once in the cutover release. The
  legacy Rust UI is deleted in the same release; the daemon, Link v2 protocol, relay, persistence and
  update manifest format stay unchanged.
- **One source of truth while rewriting**: the existing Rust UI implementation and its 404 tests (265
  desktop + 139 mobile) are the behavioral specification. Rewrites continue on the `refactor/tsx-ui` branch
  from PR #24's TSX entry; the TSX entry is already the single production entry, while Rust `Shell` keeps
  rendering unported screens until each is replaced. Old Rust screens stay working only until their TSX
  replacement lands, then the Rust screen/UI code and UI-only tests are deleted; no runtime switch or second
  entry is introduced.
- **Internal sequencing is vertical-sliced and continuously checked**: engine developers can still order
  work screen by screen (shell → shared UI → desktop panels → chat/composer → mobile screens) and merge to
  the migration branch behind `nsh check`, `nsh build`, `nsh test`, traces and platform smoke tests every
  day. That is engineering sequencing inside one migration, not a shipped feature flag or a second UI
  stack.
- **De-risk first, then build**: time-boxed capability spikes run before the large UI rewrite. If a spike
  finds a hard blocker (IPC, performance, updater/packaging, push/keychain/scanner), stop and re-plan
  before spending the rewrite budget.
- **Rollback is pre-release and cheap**: because there are no production users and no daemon/protocol/state
  schema changes, rollback is simply reverting to the previous app build/branch (or not shipping the
  cutover yet). Keep existing `Storage` preference keys and state formats compatible so a reverted build
  still reads local settings; no user-data migration is required. No runtime toggle or legacy-UI fallback
  is kept in the shipped TSX app.

### 9.2 Milestones

Estimates assume two UI engineers (one desktop-leaning, one mobile-leaning) plus shared review; calendar can
compress with parallelism. They are planning estimates and time-boxes, not commitments.

| Stage | Time-box | Scope | Deliverables | Exit criteria |
|---|---|---|---|---|
| **S0 — Early capability spikes (de-risk)** | 2–3 weeks | Prove the hard boundaries before moving the remaining ~60k LOC of UI. PR #24 already proved the mixed TSX entry, bridge `state()`/commands, shared `live()` mirror, TSX settings window, theme JSON and TSX-in-Rust-e2e; S0 covers the remaining risks. Run spikes in parallel where possible; each has a go/no-go report. | **1. IPC/store bridge at scale (desktop)**: extend `src/bridge/` from Settings/About to a real high-churn feature (session/workspace list + commands, streaming timeline accessors) against a temp daemon; confirm endpoint/token, subscribe/latest-wins, RPC, spawn/build-id and future UDS/named-pipe transport stay inside the Rust crate; compare current full-snapshot memos vs per-entity accessors. **2. QuickJS streaming/long-list perf (both targets)**: prototype `List` timeline + `TextView` streaming at 10k messages / 100 tok/s, CJK IME, selection/copy, `nsh test --trace` / `--target --headless` measurements vs Rust baseline; record mount items/CPU/memory/startup. **3. Platform capability/package spikes**: speech (`nsh-extra` TSX vs Rust wrapper), push wake completion on real iOS/Android, scanner camera/photo on device, iOS Keychain, desktop updater (signature/SHA/size/translocation/daemon stop vs `nsh/updater`), and `nsh package` metadata merge (Info.plist/entitlements/Android manifest/updater config) on real platforms. **4. Shared UI/theme probe + metrics**: merge per-app `theme.json` roles, extract shared `apps/peno-ui` controls from `app/ui`, relative shared TSX import, baseline package size/startup/memory. | Go/no-go decision signed off: no architectural blocker; perf/package budgets agreed; updater/speech/push/scanner/keychain choices fixed; `nsh check/build/test/package` works on the target matrix; if a spike fails, stop before the full rewrite and scope a bounded fallback. |
| **S1 — Foundations** | 2–3 weeks | Build the final shared foundations and complete the bridge/native facades; reuse PR #24's `app/ui`, `src/bridge/` and settings screens. | `apps/peno-ui` complete core (`theme.json`, tokens, motion, `Icon` set, `ui` controls extracted from `app/ui`, gallery); `peno-daemon-api` extraction (or approved alternative); desktop `ext/peno-native` completed from current `src/` crate (daemon store/command/updater/install/presentation/platform facade, `src/bridge/` modules for workspaces/sessions/chat/composer/sidebar/usage/remote/etc.); mobile `ext/peno-mobile-native` completed from current `src/` crate (link/keychain/push/cache/scan/presentation facade + bridge modules); `theme.json` merged; `.nsh/types` verified; CI commands understood. | Component gallery passes design checklist (light/dark, reduced motion, keyboard/a11y, contrast); bridge/facade tests pass in Rust and TSX; accessor granularity avoids full-snapshot crossings; `nsh check/build/test` clean on both apps. |
| **S2 — Desktop full rewrite** | 5–6 weeks | Rewrite the remaining desktop UI in TSX against the existing Rust UI as the reference; internal vertical slices (finish settings Agents tab → sidebar/directory → chat/timeline/approvals → composer/queue/pickers/attachments/voice → bots/automations/usage/remote → dialogs/drop/rename; `MainWindow` already mounts TSX shell). | All desktop screens/components in `apps/desktop/app/features` on `apps/peno-ui` + `src/bridge/`/`peno-native`; Rust `Shell` shrinks and is deleted when empty; port desktop's 265 tests into TSX/headless tests or retained Rust bridge/domain tests; parity checklist filled in; trace benchmarks run. | Desktop feature parity checklist complete; TSX/headless tests cover 265-test mappings; 10k/100 tok/s/IME/selection-copy kill criteria pass on `nsh test --trace`; no full-list remounts; `nsh check/build/test` green. |
| **S3 — Mobile full rewrite** | 4–5 weeks (can overlap S2 after S1) | Rewrite all mobile screens in TSX from the current `AppShell` + Rust `Shell`: pairing/scan, Home directory and new-session draft, conversation/timeline/process/markdown/attachments/composer/voice/options sheet, usage, devices/My desktops/About/diagnostics/speech settings. | All mobile features in `apps/mobile/app/features` on `apps/peno-ui` + mobile bridge/`peno-mobile-native`; port mobile's 139 tests into TSX/headless tests or retained Rust bridge/domain tests; parity checklist filled in; simulator/device verification. | Mobile remote-control flow parity; iOS/Android simulator/device checks for pairing, resume, switching, scan/photo import, push wake, keychain, offline cache, large text; `nsh check/build/test` green. |
| **S4 — Integration, parity, and release gate** | 2 weeks | Integrate both apps on the migration branch; complete the 404-test mapping, real-platform QA and packaging verification; update scripts/CI/docs. | Complete parity checklist (every screen/state/locale/theme/platform/a11y/motion item); all 404 old tests mapped; packaged smoke builds on macOS arm64/x64, Windows, Linux, iOS simulator/device, Android with metadata/permissions/entitlements/updater config verified; release scripts/workflows ready for mixed layout; architecture docs updated. | No open parity gaps; typed checks/build warnings resolved; full test suite and release verification pass; performance/size/startup within budgets; rollback note (revert build/branch) recorded. |
| **S5 — Single cutover release** | 1 week | One release-level switch and cleanup. | Both apps ship `App.tsx` entries; target mixed `nsh.json` finalized (`ext/peno-native` / `ext/peno-mobile-native` crates under `dependencies` with existing `peno/native` / `peno-mobile/native` specifiers, or the documented `"rust": "."` layout if moving is deferred); legacy Rust UI modules (`ui::Shell`, Rust `Chat` screens, old controls) and UI-only Rust tests deleted in the same release; dead code/dependencies removed; package/sign/publish via updated workflows; version bump. | Shipped builds contain only TSX UI + thin Rust bridge/native crates; no runtime feature flag or legacy UI path; all platform artifacts pass verification; daemon/protocol/relay unchanged; rollback is reverting this release. |

### 9.3 Why big-bang here

- **No users at risk**: pre-release means there is no population to migrate gradually, no compatibility tail,
  and no need to keep an old UI running in production.
- **No transitional harness cost**: skipping legacy component wrappers, feature flags, dual-run test rigs and
  runtime per-screen parity saves weeks of code that would be deleted at the end, and avoids designing the
  new architecture around temporary coexistence seams.
- **Cleanest final code**: one UI stack, one state ownership model, one test suite; no dead Rust UI or
  per-screen flags left behind.
- **Late-integration risk is the trade**: screen-by-screen production dual-run would catch each gap early;
  a one-shot rewrite catches integration, performance and packaging gaps near the end. Mitigations are the
  S0 capability spikes (fail fast on IPC/perf/packaging/native), the complete parity checklist built from
  the existing Rust UI and all 404 tests, continuous branch checks/traces during S2–S3, vertical internal
  slicing for reviewability, and the S4 release gate before the final cutover cleanup.

### 9.4 Cutover parity and definition of done

- **Screens and states**: every user action and state from DESIGN.md and architecture behavior exists:
  empty/loading/error/offline/streaming/approval/queue/permissions, desktop and mobile as applicable.
- **Tests**: all 404 existing Rust tests mapped (TSX/headless replacement or retained Rust bridge/domain
  unit test);
  every interactive control/overlay has a press/choose/wait test, not just initial render; `nsh check`,
  `nsh build` (warnings treated as findings) and `nsh test` pass.
- **Localization/themes/input**: en and zh, light and dark, reduced motion, keyboard focus order,
  screen-reader labels, CJK IME, minimum desktop window sizes and mobile large text verified.
- **Performance**: trace shows expected mount items for streaming/append/recycling; kill-criteria benchmarks
  (10k messages, 100 tok/s, CJK IME, cross-line copy/selection) pass on desktop; mobile list/sheet/scan
  interactions stay responsive.
- **Packaging**: `nsh package` on all supported targets preserves app id/name/icon, schemes, Info.plist
  strings, microphone/speech/camera/notification permissions/entitlements, updater config/signing and
  release artifact names; installed smoke checks pass.
- **Cleanup**: legacy Rust UI files (`ui::Shell`, Rust `Chat` screen components and old controls), exports,
  tests and dependencies are removed in the cutover commit; `nsh.json` is mixed mode with `App.tsx` and the
  thin native crate(s); docs updated; rollback note is "revert release/branch".

---

## 10. Risk register

| Risk | Likelihood / impact | Mitigation |
|---|---|---|
| TSX `net` capability model cannot grant the ephemeral daemon port; UDS/named pipes unsupported | Certain (already true at 0.11) / High if violated | Keep daemon IPC in Rust nshm; never move sockets to TSX. Future UDS/named-pipe hardening is daemon+nshm only. |
| Native capability gaps (Keychain, Noise/E2EE, push background completion, macOS drag, Windows process jobs, updater translocation) | Medium / High | Keep native code in `ext/`; prove each in S0 capability spikes on real devices/platforms before the rewrite; don't add broad TSX capabilities to work around gaps. |
| QuickJS/UI performance on streaming timelines and long lists | Medium / High | Prove in S0 with a 10k-message/100 tok/s trace spike; granular Rust accessors, no full snapshot clones, `List` virtualization + per-item state keyed by id, `TextView` streaming, `computed` caches; kill-criteria gate in S2/S4 before cutover. |
| Big-bang late-integration risk: interface/UX/perf/package gaps surface near the cutover instead of one screen at a time | Medium / High | S0 capability spikes with go/no-go; complete parity checklist from the existing Rust UI; continuous branch checks/traces during S2–S3; real-device/platform package verification in S0 and S4; pre-release rollback is a simple build/branch revert. |
| Binary size, memory and startup increase from QuickJS/bundle/crates | Medium / Medium | Extract `peno-daemon-api` to shrink native deps; delete dead Rust UI in the cutover release; measure baseline in S0/S1 and gate package/startup budgets; feature-gate unused NSH parts (`features` in `nsh.json`/Cargo). |
| Build complexity/time (`nsh check` runs cargo + tsc; Rust changes restart; per-target Rust toolchains) | High / Medium | Cache Cargo in CI (existing rust-cache), keep nshm API stable and thin, use TSX hot reload for UI work, document `nsh check` vs `nsh build` vs `nsh test`, pin `.nsh_version` 0.11.0. |
| Metadata merge when moving crates to `ext/` (speech/push/camera permissions, entitlements, Info.plist strings, Android manifest) | Medium / High | Keep `nsh.json` `dependencies` features (`speech`, `push`, `nsh-scanner`), localized `infoPlistStrings`, existing release scripts; prove packaged artifacts in S0 and verify again in S4. |
| Test coverage regression during UI rewrite (265 desktop + 139 mobile = 404 Rust tests) | High / Medium | Map and port all 404 tests in one tracking checklist (TSX/headless or retained Rust bridge/domain unit tests), keep daemon/domain tests untouched, write TSX tests alongside each internal slice, use role/label selectors; no cutover with unmapped tests or skipped flows. |
| Accessibility/keyboard/IME/motion regressions | Medium / Medium | Use `nsh/base` semantic controls, design-guide finishing checklist, tests on real platforms for IME/focus, reduced-motion paths, component gallery review. |
| State ownership/drift (drafts, prefs, connection state) | Medium / Medium | State ownership matrix; one writer; commands + accessors; keep existing `Storage` keys; revision guards for optimistic state; review checklist for new state. |
| UI behavior/visual drift from current DESIGN.md | Medium / Medium | Shared tokens from current values; full parity checklist derived from the Rust UI and DESIGN.md; motion inventory per screen; screenshots light/dark; design review checklist; no raw colors/radii; S4 gate before cutover. |
| Updater regression (signature/SHA/size checks, daemon stop, running-session guard, rollback) | Medium / High | Decide Rust updater vs `nsh/updater` in the S0 spike using identical checks; add packaged-only tests with fake manifests/ed25519; preserve `nsh.json` updater config and release verification scripts; verify in S4. |
| Mobile background push/notification/wake behavior changes | Medium / High | Prove push wake/background completion on a real device in S0; keep the Rust push bridge unless TSX `Push` matches the 20 s completion contract; preserve APNs metadata and verify packaged device behavior in S4. |
| Scope/time overrun on 35k+25k LOC full rewrite; late integration gaps | High / Medium | Time-boxed S0 spikes with go/no-go; freeze new Rust UI; shared `peno-ui` and native facades first; vertical internal slices checked continuously on the migration branch; track burndown against all screens and 404 tests; if spikes fail, stop and re-scope before the rewrite. |
| NSH 0.11 bugs/limitations discovered mid-migration | Medium / Medium | Pin 0.11.0; surface them in S0 spikes; follow NSH skill's "when NSH itself is wrong" process (minimal repro, upstream fix/issue, narrow documented workaround); don't fork NSH in app code. |
| Security: accidental broad `capabilities`/fs/home grants or sensitive logic in JS | Low / High | Keep sensitive work in Rust trust domain; avoid adding `capabilities` key unless needed; if added, grant least privilege; no raw keys/tokens in TSX; TSX hardening stays on. |

---

## 11. Directory layout: current baseline and target

**Current baseline on `refactor/tsx-ui` (PR #24):**

```text
apps/
  desktop/
    App.tsx                        # entry: mount(MainWindow)
    app/
      shell/MainWindow.tsx         # <Window> + <Shell/> from peno/native + <SettingsWindow/>
      features/settings/           # TSX: SettingsWindow, GeneralTab, AppearanceTab, AdvancedTab, AboutTab, store.ts
      ui/                          # TSX controls: Button, Card, Icon, IconButton, Markdown, ProgressBar,
                                   #   Segmented, Select, Switch, TextField, icons.ts, typography.tsx
      lib/live.ts                 # live() mirror of Rust state() memos; locales/{en,zh-CN}.json + nsh/i18n t()
    src/                           # Rust crate at "rust": "."; #[native_module("peno/native")]
      lib.rs                       # registry: tokens_from, Shell, ui::AgentsTab, bridge modules
      bridge/{mod,settings,about}.rs  # one global::<Option<Store>>; Settings/About state() memos + commands
      state/, ui/                  # Rust client store and remaining Rust screens/components
    tests/{common/tsx_app.rs,e2e/} # Rust e2e mounts the TSX bundle via nsh build
    App.test.tsx
  mobile/
    App.tsx                        # entry: mount(AppShell)
    app/shell/AppShell.tsx         # <Window><Shell/></Window> from peno-mobile/native
    src/                           # Rust crate at "rust": "."; #[native_module("peno-mobile/native")]
      lib.rs                       # registers Shell, tokens_from(peno-ui/theme.json), push; all screens still Rust
      chat/, ui/, scan.rs, push.rs, device_name.rs, speech_prefs.rs, i18n.rs
    tests/{common/tsx_app.rs}
    App.test.tsx
  peno-chat-presentation/          # shared Rust rules + en/zh chat labels
  peno-provider-icons/             # shared Rust embedded SVG marks
  peno-link/                       # shared Rust Link v2
```

**Target after the migration (one-shot cutover cleanup):**

```text
apps/
  peno-ui/                         # Shared TSX design system (no domain imports), extracted from app/ui
    theme.json                     # canonical tokens merged from desktop/mobile theme.json (aliases kept)
    src/
      tokens.ts  motion.ts  icons.tsx
      ui/                          # Button, IconButton, Field, Select, OptionRow, Switch, Segmented,
                                   #   ListRow, Dialog, Sheet, Menu, Tooltip, Toast, Badge, Avatar,
                                   #   Empty, Spinner, Skeleton, Progress, ...
      index.ts
  desktop/
    nsh.json                       # App.tsx mixed entry; target crate under ext/peno-native (or documented rust ".")
    App.tsx                        # mount(MainWindow)
    app/
      shell/MainWindow.tsx         # <Window> + TSX shell + <SettingsWindow/> (no Rust Shell)
      ui/index.ts                  # re-exports ../peno-ui + desktop-only patterns
      locales/{en,zh-CN}.json      # typed nsh/i18n catalogs
      lib/live.ts                 # live() mirror of Rust state() memos; locales/{en,zh-CN}.json + nsh/i18n t()
      features/{shell,sidebar,chat,composer,settings,automations,bots,usage,remote,workspace}/
    ext/peno-native/               # thin Rust crate/nshm (moved from src/): daemon client/store,
      Cargo.toml                   #   bridge modules, updater, installer, presentation, platform helpers
      src/{lib.rs,bridge/...,state/...,update.rs,install.rs,...}
    locales/{en.json,zh-CN.json}
    tests/*.test.tsx               # TSX/headless flow tests (plus retained Rust bridge/domain tests)
  mobile/
    nsh.json                       # App.tsx mixed entry; target crate under ext/peno-mobile-native
    App.tsx                        # mount(AppShell)
    app/
      shell/AppShell.tsx           # <Window> + <NavStack>
      ui/index.ts                  # re-exports ../peno-ui + mobile-only patterns
      lib/{i18n,live}.ts
      features/{pairing,home,chat,devices,usage,settings}/
    ext/peno-mobile-native/        # thin Rust crate/nshm (moved from src/): link/keychain/push/cache/scan
      Cargo.toml
      src/{lib.rs,bridge/...,link/,push.rs,cache.rs,scan.rs,device.rs,chat/...}
    locales/{en.json,zh-CN.json}
    tests/*.test.tsx
apps/peno-chat-presentation/       # stays shared Rust rules + en/zh chat labels
apps/peno-provider-icons/          # stays shared Rust embedded SVG marks
apps/peno-link/                    # stays shared Rust Link v2
daemon-api/ (or protocol/daemon-api) # contract crate extracted during S1
```

Shared TS import style (verified on 0.11): each app keeps `app/ui/index.ts` re-exporting from
`../../../peno-ui/src`; `tsconfig.json` includes `"../peno-ui/src/**/*.ts"` and `"../peno-ui/src/**/*.tsx"`.
`nsh.json` `"theme": "../peno-ui/theme.json"` is resolved relative to `nsh.json` and generated into
`.nsh/types/nsh/tokens.d.ts`.

---

## 12. Example skeletons (NSH 0.11 APIs)

> The TSX skeletons below follow the 0.11 declarations (`nsh`, `nsh/base`, `nsh/desktop`): the Button,
> window/List/TextView/Markdown/ErrorBoundary pattern was type-checked and bundled with `nsh check` and
> `nsh build` on 0.11.0 in a throwaway app (including shared relative imports and `theme.json`). The Rust
> nshm skeleton follows the compiled patterns in NSH's `mixed.md` and the 0.11 macro/type names; its
> internal store calls are illustrative and should be checked with `nsh check` in the spike.

### 12.1 Desktop `nsh.json` (mixed target) and `ext/peno-native/Cargo.toml`

```json
{
  "name": "Peno",
  "id": "app.peno.desktop",
  "version": "1.2.0",
  "build": 1,
  "icon": "icon.png",
  "theme": "../peno-ui/theme.json",
  "dependencies": {
    "peno-native": { "path": "ext/peno-native" },
    "nsh-extra": { "version": "0.11.0", "features": ["speech"] }
  },
  "updater": {
    "github": "peno-app/peno",
    "publicKey": "NpuR5+QNR7P5ecjehztC1rBlynx4jDUpumRBdzMzL9w="
  },
  "macos": {
    "infoPlist": {
      "NSLocalNetworkUsageDescription": "Peno lets paired phones connect to this computer on the local network when LAN access is enabled.",
      "NSBonjourServices": ["_peno._tcp"],
      "NSMicrophoneUsageDescription": "Peno uses the microphone to transcribe your voice into message drafts.",
      "NSSpeechRecognitionUsageDescription": "Peno turns your speech into text in the message input."
    },
    "infoPlistStrings": {
      "zh-Hans": {
        "NSMicrophoneUsageDescription": "Peno 使用麦克风将您的语音转写为消息草稿。",
        "NSSpeechRecognitionUsageDescription": "Peno 将您的语音转换为消息输入框中的文字。"
      }
    }
  }
}
```

```toml
[package]
name = "peno-native"
version = "0.1.0"
edition = "2024"
publish = false

[workspace]

[dependencies]
nsh-core = "0.11"
nsh-base = "0.11"
peno-daemon-api = { path = "../../../../daemon-api" }
peno-chat-presentation = { path = "../../../peno-chat-presentation" }
peno-provider-icons = { path = "../../../peno-provider-icons" }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

### 12.2 Rust nshm facade: `ext/peno-native/src/lib.rs`

```rust
//! Desktop native facade: daemon client/store, updater, installer and presentation helpers.

use nsh_core::prelude::*;

/// Registered UI set: the facade TSX imports from `peno/native`.
#[native_module("peno/native")]
fn native(registry: &mut Registry) {
    registry.module::<Peno>();
}

/// One workspace row as TSX sees it (generated as a TS interface).
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorkspaceRow {
    /// Stable workspace id.
    pub id: u64,
    /// Display name.
    pub name: String,
    /// Whether this is the selected workspace.
    pub active: bool,
}

/// Desktop application facade. Reads are tracked accessors; writes are methods.
#[module]
pub struct Peno;

#[module]
impl Peno {
    /// Reactive workspace list from the daemon mirror.
    pub async fn workspaces() -> Signal<Vec<WorkspaceRow>> {
        // `global::<Store>()` is the single Rust-owned store; the accessor is
        // created once at module level in TSX, not per render.
        crate::state::workspaces_signal()
    }

    /// Reactive daemon connection error, if any.
    pub async fn daemon_error() -> Signal<Option<String>> {
        crate::state::daemon_error_signal()
    }

    /// Selects a workspace in the UI store.
    pub async fn select_workspace(id: u64) -> Result<(), String> {
        crate::state::select_workspace(id)
    }

    /// Sends a prompt through the daemon RPC worker.
    pub async fn send_prompt(session_id: u64, text: String) -> Result<(), String> {
        crate::state::send_prompt(session_id, text).await
    }
}
```

```tsx
// apps/desktop/app/lib/peno.ts — target typed wrapper; get accessors once at module load, never per render.
import { Peno } from "peno/native";

export const workspaces = await Peno.workspaces(); // Accessor<WorkspaceRow[]>
export const daemonError = await Peno.daemonError();
export const selectWorkspace = (id: number) => Peno.selectWorkspace(id);
export const sendPrompt = (sessionId: number, text: string) => Peno.sendPrompt(sessionId, text);
```

### 12.3 Shared TSX design-system component: `apps/peno-ui/src/ui/Button.tsx`

```tsx
import type { JSX } from "nsh";
import { Text, View } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "../icons";

export type ButtonVariant = "primary" | "secondary" | "outline" | "danger" | "ghost";
export type ButtonSize = "xs" | "sm" | "md" | "lg";

/** Token classes only; never raw colors, radii or font sizes at call sites. */
const toneClass: Record<ButtonVariant, string> = {
  primary: "bg-primary text-primary-foreground hover:bg-primary/90",
  secondary: "bg-secondary text-secondary-foreground hover:bg-secondary/90",
  outline: "border border-border bg-transparent text-foreground hover:bg-muted",
  danger: "bg-danger-bg text-danger-ink hover:bg-danger-bg/80",
  ghost: "bg-transparent text-foreground hover:bg-muted active:bg-muted/70",
};

const sizeClass: Record<ButtonSize, string> = {
  xs: "h-6 gap-1 rounded-(--radius) px-2 text-xs",
  sm: "h-7 gap-1.5 rounded-(--radius) px-2.5 text-xs",
  md: "h-8 gap-1.5 rounded-(--radius) px-3 text-[13px]",
  lg: "h-9 gap-2 rounded-(--radius) px-4 text-sm",
};

export function Button(props: {
  variant?: ButtonVariant;
  size?: ButtonSize;
  disabled?: boolean;
  loading?: boolean;
  leadingIcon?: string;
  children?: JSX.Element;
  onPress?: () => void;
  testID?: string;
  /** Layout only (width/flex/alignment); visual overrides belong in a variant. */
  class?: string;
}) {
  const size = () => props.size ?? "md";
  return (
    <BaseButton
      testID={props.testID}
      disabled={props.disabled || props.loading}
      busy={props.loading}
      onPress={() => props.onPress?.()}
      class={`flex-row items-center justify-center transition-colors duration-120 active:opacity-80 focus-visible:outline-2 focus-visible:outline-ring disabled:opacity-40 ${toneClass[props.variant ?? "secondary"]} ${sizeClass[size()]} ${props.class ?? ""}`}
    >
      <View class="flex-row items-center gap-1.5">
        {props.leadingIcon ? <Icon name={props.leadingIcon} size={14} decorative /> : null}
        {props.children}
      </View>
    </BaseButton>
  );
}

/** Explicit pad form for docs/examples. */
export function Example(props: { label: string; onPress: () => void }) {
  return (
    <Button variant="primary" leadingIcon="check" onPress={props.onPress}>
      <Text class="font-medium text-primary-foreground">{props.label}</Text>
    </Button>
  );
}
```

### 12.4 TSX app shell and list pattern: `apps/desktop/App.tsx` + timeline

```tsx
// apps/desktop/App.tsx (target shape; baseline already mounts app/shell/MainWindow.tsx)
import { ErrorBoundary, mount, Text, View } from "nsh";
import { Window } from "nsh/desktop";
import { AppShell } from "./app/features/shell/AppShell";

function DesktopApp() {
  return (
    <Window id="main" title="Peno" defaultSize={{ width: 1280, height: 840 }} minSize={{ width: 880, height: 560 }}>
      <ErrorBoundary fallback={(error, reset) => (
        <View class="flex-1 items-center justify-center gap-3 bg-background p-6">
          <Text class="text-sm text-destructive">Peno hit an error: {String(error)}</Text>
          <View role="button" onPress={reset}>
            <Text class="text-sm text-accent-ink">Try again</Text>
          </View>
        </View>
      )}>
        <AppShell />
      </ErrorBoundary>
    </Window>
  );
}

mount(DesktopApp);
```

```tsx
// apps/desktop/app/features/chat/Timeline.tsx
import { computed, List, Text, View } from "nsh";
import { MarkdownView } from "./MarkdownView";

type Item =
  | { id: string; kind: "user"; text: string }
  | { id: string; kind: "assistant"; text: string; streaming?: boolean }
  | { id: string; kind: "tool"; title: string; body: string };

export function Timeline(props: {
  items: () => Item[]; // read accessor from native store; or a List source
  onLoadOlder?: () => void;
  onApproval?: (id: string) => void;
}) {
  return (
    <List
      each={props.items()}
      keyExtractor={(item) => item.id}
      estimatedItemSize={56}
      initialScrollAtEnd
      onLoadMoreAtStart={props.onLoadOlder}
      class="flex-1"
      contentClass="gap-3 px-4"
    >
      {(item) => {
        // Cell is recycled: branch on kind with computed, never capture values once.
        const kind = computed(() => item().kind);
        return (
          <View class={kind() === "user" ? "self-end rounded-2xl bg-secondary px-3 py-2" : "gap-1"}>
            {kind() === "user" ? (
              <View selectable>
                <Text class="text-[15px] text-foreground">
                  {(item() as Item & { kind: "user" }).text}
                </Text>
              </View>
            ) : kind() === "assistant" ? (
              <MarkdownView
                markdown={() => (item() as Item & { kind: "assistant" }).text}
                streaming={() => (item() as Item & { kind: "assistant" }).streaming ?? false}
              />
            ) : (
              <View class="gap-1 rounded-(--radius) border border-border p-2">
                <Text class="text-xs font-medium text-foreground">
                  {(item() as Item & { kind: "tool" }).title}
                </Text>
                <Text class="font-mono text-xs text-muted-foreground">
                  {(item() as Item & { kind: "tool" }).body}
                </Text>
              </View>
            )}
          </View>
        );
      }}
    </List>
  );
}
```

### 12.5 Markdown wrapper using `nsh/base TextView`

```tsx
// apps/desktop/app/features/chat/MarkdownView.tsx
import { View } from "nsh";
import { TextView } from "nsh/base";

export function MarkdownView(props: {
  markdown: () => string;
  streaming: () => boolean;
}) {
  return (
    <TextView
      markdown={props.markdown()}
      options={{ streaming: props.streaming() }}
      selectable
      streamingCaret={<View class="h-4 w-0.5 bg-accent-ink" />}
      codeBlockActions={[{ id: "copy" }]}
      links="open"
      class="text-[15px] text-foreground"
    />
  );
}
```

### 12.6 Mobile Rust facade and nav skeleton

```rust
// apps/mobile/ext/peno-mobile-native/src/lib.rs (shape)
use nsh_core::prelude::*;

/// Mobile native facade: Link v2 client, keychain, push, cache and scanner helpers.
#[native_module("peno-mobile/native")]
fn native(registry: &mut Registry) {
    registry.module::<MobileNative>();
}

/// One paired desktop as TSX sees it.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct DesktopRow {
    /// Stable local id.
    pub id: u64,
    /// Display label (alias, host name or fallback).
    pub label: String,
    /// Whether this is the active connection.
    pub active: bool,
    /// Whether the pairing is reachable/online.
    pub connected: bool,
}

/// Mobile application facade.
#[module]
pub struct MobileNative;

#[module]
impl MobileNative {
    /// Reactive list of paired desktops.
    pub async fn devices() -> Signal<Vec<DesktopRow>> {
        crate::devices::rows_signal()
    }

    /// Validates a scanned invitation without exposing link internals to JS.
    pub fn classify_invite(raw: String) -> Result<String, String> {
        crate::scan::classify_invite(&raw).map(str::to_owned)
    }

    /// Starts pairing from a validated invitation string.
    pub async fn pair_invitation(text: String) -> Result<(), String> {
        crate::link::pair_invitation(text).await
    }
}
```

```tsx
// apps/mobile/App.tsx (target shape; baseline already mounts app/shell/AppShell.tsx)
import { ErrorBoundary, mount, Text, View } from "nsh";
import { createNavStack, NavPage, NavStack } from "nsh/base";
import { PairingPage } from "./app/features/pairing/PairingPage";
import { HomePage } from "./app/features/home/HomePage";
import { ConversationPage } from "./app/features/chat/ConversationPage";
import { DevicesPage } from "./app/features/devices/DevicesPage";

type Route =
  | { name: "home" }
  | { name: "conversation"; id: number }
  | { name: "devices" };

const nav = createNavStack<Route>([{ name: "home" }]);

function MobileApp() {
  return (
    <View class="flex-1 bg-background">
      <NavStack state={nav} class="flex-1">
        {(route) => {
          switch (route.name) {
            case "home":
              return (
                <NavPage title="Peno" header={<View class="h-12" />}>
                  <HomePage />
                </NavPage>
              );
            case "conversation":
              return (
                <NavPage title="Conversation">
                  <ConversationPage id={route.id} />
                </NavPage>
              );
            case "devices":
              return (
                <NavPage title="My desktops">
                  <DevicesPage />
                </NavPage>
              );
          }
        }}
      </NavStack>
    </View>
  );
}

mount(MobileApp);
```

```tsx
// Existing smoke tests stay simple: open(".") or open("./App.tsx") with no stubs.
import { expect, open, test } from "nsh/test";

test("workspace shell opens", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:welcome-open-folder");
  expect(app.shows("id:welcome-open-folder")).toBe(true);
});
```

For tests that need real Rust state (recommended for end-to-end flows), use the real Rust state via
`tests/common/tsx_app.rs` or `nsh test` linked with the crate; `open(..., { modules: ... })` stubs are only
for isolated UI tests, and stubs cannot replace exports returning `Promise<Accessor<T>>` — stub
commands/data or use the real store.

---

## 13. Open questions and decisions requested

1. **Continue the mixed-mode baseline** (desktop + mobile, PR #24) to a one-shot full rewrite with shared
   `apps/peno-ui` and thin Rust native crate(s), cut over in a single release. Alternative: pause after the
   spike/foundation work if S0 finds a hard blocker; the existing Rust screens stay working until then.
2. **Approve the native boundary** (§4.2): desktop daemon IPC/store/bridge/updater/installer and mobile
   Link/E2EE/keychain/push/cache stay Rust; all screens become TSX in the single cutover. Confirm no
   requirement to reach pure TSX (would require daemon IPC redesign and new native implementations).
3. **Approve extracting `peno-daemon-api`** during S1 to decouple the desktop native crate from the full
   daemon crate, or defer if lockfile/CI churn is a concern. Also confirm moving both Rust crates from
   `"rust": "."` to `ext/` (`dependencies` path) at S5 (or keeping the documented root layout).
4. **Internal sequencing and staffing**: PR #24 already landed desktop settings TSX; continue desktop
   remaining screens and mobile full rewrite in parallel (two engineers) or sequence mobile then desktop?
   Both land in the same one-shot cutover; recommend parallel tracks if staffing allows, otherwise
   mobile-first internally for smaller surface area while desktop finishes shared shell/chat components.
   Confirm whether desktop and mobile cutover artifacts publish on the same day or back-to-back with no
   dual-stack overlap.
5. **Updater strategy (S0 spike decision)**: keep the current Rust updater in the nshm or converge on
   `nsh/updater` TSX in the rewrite. Decide whether `nsh/updater` can provide Peno's SHA-256/size checks,
   mach-o translocation/read-only access checks, running-session guard, daemon shutdown and custom update
   phases without regressing release verification.
6. **Speech controller (S0 spike decision)**: adopt TSX `Speech` from `nsh-extra` 0.11 (with `speech`
   capability if a `capabilities` key is ever added) or keep the current Rust speech wrapper and export
   signals/events; either way keep `SpeechInsertSession` logic single-sourced.
7. **Active draft ownership**: PR #24 established "Rust owns every value; TSX never keeps a copy" for bridged
   state (settings tabs). Confirm whether future composer draft text stays in the Rust `Store` with TSX-held
   transient IME/caret buffers synced by command, or moves to TSX-owned local edit state with persistence
   commands. Either way keep one owner per value and test session-switch flush/revision behavior.
8. **Shared UI consumption**: relative imports through app `app/ui/index.ts` re-exporting `apps/peno-ui`
   (verified on 0.11) vs `resolve.alias` with ambient declarations/paths. Relative imports are recommended;
   decide whether a follow-up repo tooling package/build step is desired.
9. **Rollback**: pre-release rollback is simply reverting to the previous app build/branch (or not shipping
   the cutover release); no runtime toggle or legacy UI fallback will be kept. Confirm that the team accepts
   this pre-release rollback model and that no data/schema compatibility gate is needed beyond keeping
   existing `Storage` keys/state formats readable.
10. **Future TSX-only opportunities**: signed UI packages/OTA updates, UI plugins, web target. Not part of
    this migration, but TSX makes them possible; confirm they remain out of scope for now (current
    architecture says no plugins in MVP).
11. **NSH upgrade cadence**: pin 0.11.0 for the migration; decide when/who evaluates newer releases
    (especially if upstream fixes affect IPC/socket limits, `nsh/updater`, scanner, or list behavior).

---

## 14. Sources checked

- Repo: `AGENTS.md`, `docs/architecture.md`, `docs/development.md`, `README.md`, `apps/desktop/**`,
  `apps/mobile/**`, `daemon/src/local/mod.rs`, `apps/peno-link/**`, `apps/peno-chat-presentation/**`,
  `apps/peno-provider-icons/**`, `scripts/`, `.github/workflows/ci.yml` and release workflows. Phase-1
  baseline checked on `refactor/tsx-ui` (PR #24, commits `c4a93d3`..`aee912f`): `App.tsx`, `app/`,
  `src/bridge/`, `theme.json`, TSX settings tabs, mobile `AppShell.tsx`, and TSX-mounting e2e helpers.
- NSH skill/reference: `.agents/skills/nsh/{SKILL.md,references/{tsx,mixed,tooling,coding-guides,rust,rust-ui,tsx-recipe,rust-recipe,rust-testing}.md}`,
  `.agents/skills/nsh-design-guides/{SKILL.md,references/design-guides.md}`.
- NSH 0.11 generated declarations: `apps/desktop/.nsh/types/**` (`nsh`, `nsh/base`, `nsh/desktop`,
  `nsh/mobile`, `nsh/i18n`, `nsh/updater`, `nsh/test`, standard modules, `nsh-extra`), and the crate sources
  of `nsh-extra-0.11.0` and `nsh-scanner-0.3.0`.
- Official docs fetched from `https://nsh.dev`: `llms.txt`, `docs/{sandbox-and-capabilities,networking,
  performance,architecture,project-structure,nshm,app-updates,testing-and-trace,compatibility,platform-specific,
  lists,reactivity}.md`, `modules/{standard-modules,nsh,nsh-base,nsh-desktop,nsh-mobile,nsh-i18n}.md`,
  `elements/image.md`.
- Local verification probe: a throwaway NSH 0.11 app confirmed `theme` path outside the app directory,
  custom token generation (`rail-bg`), relative shared TSX import with `tsconfig.json` include, `nsh check`
  and `nsh build` on a Window/List/Button/Field-style skeleton.
