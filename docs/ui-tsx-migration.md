# Peno UI Migration to NSH TSX — Architecture and Technical Plan

> Status: proposed RFC / technical design, 2027-01-01; revised for a one-shot full migration
> (pre-release, no online users).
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
4. **Shared UI package**: add `apps/peno-ui/` (TSX components, tokens, motion, icons, tests) used by both
   apps through relative imports. Keep domain rules and binary-localized chat labels in
   `apps/peno-chat-presentation`; expose them to TSX through the nshm instead of reimplementing them in JS.
5. **Architecture cleanup while migrating**: extract a small `peno-daemon-api` contract crate (snapshot DTOs
   and local IPC frame types) so app nshm crates do not depend on the whole `peno_daemon` crate; make the
   design system a single token source; keep one owner per piece of state (daemon, Rust nshm, or TSX screen).
6. **One-shot full migration (big-bang cutover)**: Peno has no online users yet and is pre-release, so there is
   no production dual-stack. De-risk the hard capabilities with early spikes, build the shared UI package,
   rewrite desktop and mobile screens completely in TSX on the migration branch, port the 403 existing Rust
   tests into TSX/headless tests plus a parity checklist, and cut over once in a single release that deletes
   the legacy Rust UI. No long-lived Rust+TSX UI coexistence, feature flags, or runtime dual-run. The daemon,
   Link v2 protocol, relay and persisted state schemas do not change.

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
existing Rust UI and all 403 tests, continuous branch-level checks during the rewrite, and real-platform
packaging verification before the single cutover release — not by keeping a production dual stack.

---

## 2. Current state and what the migration touches

### 2.1 Repository baseline (checked 2027-01-01, clean tree at `55bb9d9`)

| Item | Current state |
|---|---|
| `apps/desktop/nsh.json` | `"rust": "."`, `"root": "App"`, no `capabilities` key, updater `github` config, `nsh-extra` `speech` dependency |
| `apps/mobile/nsh.json` | `"rust": "."`, `"root": "App"`, `schemes: ["peno"]`, Android updater `url`, `nsh-scanner 0.3.0`, `nsh-extra` `push` + `speech` |
| Existing native module entries | `#[native_module("peno/native")]` in `apps/desktop/src/lib.rs`; `#[native_module("peno-mobile/native")]` in `apps/mobile/src/lib.rs` — the nshm export roots that move into `ext/` crates |
| Desktop Rust | 99 files, ~35.1k LOC total: `src/ui/` ~25.7k LOC, `src/state/` ~7.8k LOC, plus `update.rs`, `macos_window_drag.rs`, `i18n.rs` |
| Mobile Rust | 42 files, ~24.8k LOC total; `src/chat/` ~19.8k LOC, `src/ui`/`src/ui.rs` ~3k LOC, plus scan/push/device/i18n |
| Tests today | Desktop: 265 `#[test]`/`#[tokio::test]` (49 files with tests) plus `App.test.tsx` smoke test; mobile: 138 tests (24 files with tests) |
| Desktop state | `Store` in `src/state/client/` mirrors daemon snapshots into NSH signals; `IpcWorker` is a dedicated FIFO thread with a persistent non-subscribed loopback socket; a separate subscription thread uses latest-wins snapshots |
| Daemon IPC today | Loopback TCP `127.0.0.1` with an OS-assigned port + 32-byte bearer token in private `endpoint.json`, newline-delimited JSON frames, 16 MiB line limit (`daemon/src/local/mod.rs`) |
| Mobile transport today | `peno-link` Link v2: Noise `KKpsk0`, relay WSS, LAN direct WebSocket listener, mDNS discovery, pairing/invite validation, identity/keychain, chunked E2EE attachments |
| Shared crates | `apps/peno-chat-presentation` (process grouping, action summaries, en/zh labels, speech insertion), `apps/peno-provider-icons` (10 embedded SVG marks), `apps/peno-link` (Link v2 primitives/transports) |
| Current Rust UI mode | Both apps are `rust: "."` + `root: "App"`; `npm`/TSX UI is not in production; `App.test.tsx` only asserts the workspace shell renders |
| NSH 0.11 declarations | `.nsh/types/**` generated for desktop (`nsh`, `nsh/base`, `nsh/desktop`, `nsh/mobile`, `nsh/i18n`, `nsh/updater`, `nsh/test`, standard modules, `nsh-extra`, `peno/native`); mobile types are generated on demand by `nsh check` |

### 2.2 What changes and what does not

**Does not change**: `daemon/` ownership of agents/sessions, `protocol/`, `relay/`, Link v2 wire format,
E2EE, pairing/SAS, persistence (`state.json`, `automations.json`, `bots.json`, `links.json`), updater manifest
format/signing, release artifact names, existing NSH `Storage` preference keys.

**Changes**: UI implementation language and module layout for both apps; build/check/test wiring
(`nsh check` now runs `cargo check` for `ext/` crates then `tsc`; `nsh test` runs crate tests then `*.test.tsx`);
theme definition moves to a shared `theme.json`; UI components become shared TSX; the legacy Rust UI is
deleted in the cutover release; `nsh.json` drops `"rust"`/`"root"` and lists `ext/` crates under
`"dependencies"` by path.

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

- Mixed apps use an `App.tsx` entry and `ext/<crate>` Rust nshm crates listed under `"dependencies"`
  (`{ "path": "ext/<crate>" }`). `nsh init --template mixed` layout; reference `examples/rust-exports`.
- A Rust app keeps `"root"` and can still run/package an explicit TSX entry (`nsh run App.tsx`,
  `nsh package App.tsx --target ...`), because NSH sees the named TSX entry. During the migration branch and
  capability spikes this lets developers run the new TSX entry without flipping `nsh.json`; it is a
  development convenience only, not a production dual-stack. The cutover flips `nsh.json` once.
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

| App | Pure TSX | Pure Rust (status quo) | Mixed TSX + Rust nshm (chosen) |
|---|---|---|---|
| Desktop | **No.** Daemon IPC is an ephemeral loopback TCP port with token auth; TSX `net.connect` needs a static exact `host:port` grant even without a `capabilities` key, cannot use UDS/named pipes, and writes only strings. Also loses shared Rust protocol/daemon DTOs, updater/installer process/file handling, macOS window workarounds. | Works today, but leaves 25.7k LOC UI in slow-to-iterate Rust; no component reuse with mobile; every UI experiment rebuilds/restarts the app; official guidance prefers TSX for screens. | **Yes.** TSX UI + `peno-native` Rust nshm. Keeps IPC/native/domain in Rust, moves all rendering/interaction to TSX. |
| Mobile | **No.** Link v2 needs Noise `KKpsk0`, X25519/ChaChaPoly, tokio relay/direct/LAN/mDNS transports; TSX crypto has no Noise stack, and Keychain/offline cache/push background completion/QR decoding are native. | Works, but 19.8k LOC of chat UI repeats desktop work; no shared design-system reuse; Rust UI rebuild cycle on iOS/Android is slow. | **Yes.** TSX UI + `peno-mobile-native` Rust nshm. Link/E2EE/native state stay Rust; UI, navigation, sheets, chat and pairing UI move to TSX. |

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

- `ext/peno-native` owns: `daemon::client` (endpoint read, token hello, daemon spawn, build-id mismatch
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

- `ext/peno-mobile-native` owns: `link` (identity/devices/keychain, `peno-link::Phone`, connect/drive/serve,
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
    DTSX["App.tsx + src/features\nTSX screens, view state"]
    DUI["apps/peno-ui TSX\ntokens, motion, icons, styled controls"]
    DN["ext/peno-native (Rust nshm)\nIPC client, daemon store, updater, installer,\nplatform helpers, presentation wrappers"]
    DTSX --> DUI
    DTSX -->|accessors + commands| DN
  end

  subgraph Mobile["apps/mobile (mixed)"]
    MTSX["App.tsx + src/features\nTSX pages, sheets, chat UI"]
    MUI["apps/peno-ui TSX\nshared controls + mobile variants"]
    MN["ext/peno-mobile-native (Rust nshm)\nLink v2, keychain, push bridge, cache,\nscanner decode, presentation"]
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
| 1. Contract | `peno-daemon-api` (new) + `protocol/rust`; nshm re-exports narrow `JsObject` view models | `peno-link` + `protocol/rust`; nshm re-exports view models | One serialization/type definition on the Rust side; TSX never invents wire fields. `protocol/ts` stays the TS contract for Link app frames / tests. |
| 2. Client / transport | Rust nshm daemon client: loopback TCP JSONL currently; UDS/named pipes later; reconnect, token, spawn, env override stamps | Rust nshm `peno-link`: Noise session, relay/direct/LAN/mDNS, pairing, keychain, offline cache worker, push bridge | Native/OS work stays here. TSX never opens raw sockets or touches keychain/daemon files. |
| 3. Store / domain | Rust nshm store: per-entity signals (`workspaces`, `sessions`, `timeline(session)`, `agents`, `automations`, `bots`, `quotas`, `devices`), derived accessors, command methods | Rust nshm store: connection state, paired desktops, directory, current conversation, pending uploads, cache state; TSX page state for active edit/UI | Single writer per value. Reads are tracked accessors; writes go through named functions/methods; no TSX signal that mirrors a Rust signal without a listener/command path. |
| 4. Design system | `apps/peno-ui` (tokens, motion, icons, `ui/*` styling `nsh/base`) | Same package, mobile variants via `platform.desktop`/`ios:`/`android:` and 44pt targets | No domain imports, no daemon imports, no raw colors/radii; components take `variant`, `size`, states, slots and layout `class` from caller. |
| 5. Features | `src/features/{shell,chat,composer,sidebar,settings,automations,bots,usage,remote,presentation}` | `src/features/{pairing,home,chat,devices,scan,usage,settings}` | Features compose `ui` + native facade; page-local signals; no cross-page direct writes. |
| 6. App shell | `App.tsx`: `mount`, `<Window>`, theme/locale, `ErrorBoundary` | `App.tsx`: `mount`, `NavStack`, URL scheme / lifecycle listeners, `ErrorBoundary` | Shell has no page logic beyond routing/global providers. |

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
| Desktop active composer draft text/caret/composition, open dialogs/sheets, settings tab, search queries, folds, hover/expanded process groups, image preview state | **TSX** | Active draft is owned by the composer page/store and synced by command to nshm/daemon; on session switch flush, then load the synced draft from nshm. Per-item fold/expand state keyed by item id in a map, never in a recycled List cell signal. |
| Desktop UI preferences (theme, language, sidebar width, voice language) | **TSX `Storage`** | Keep the existing NSH `Storage` keys (`theme`, `language`, `sidebar_width`, `voice_recognition_lang_v1`) so an upgrade from the Rust UI keeps settings. Apply theme via `setColorScheme` and language via `nsh/i18n`. |
| Mobile paired devices, identity, relay tokens, keychain | **Rust nshm** | Keychain (`link_v2` account/service) stays native; TSX reads `devices()` and calls pairing/forget/alias methods. |
| Mobile connection state, conversation/directory snapshot, pending requests, attachment upload state, offline cache metadata | **Rust nshm** | TSX binds accessors; cache files/worker stay native. |
| Mobile route stack, sheet/dialog open state, search/folds, active composer draft/attachments selection, upload progress presentation, voice recording UI state | **TSX** | Persist drafts/local prefs using TSX `Storage` with existing keys (`drafts_*`, `voice_recognition_lang_v1`, `device_name_v1`, etc.); native cache is not storage. |
| Theme tokens, motion tokens, icon set | **`apps/peno-ui` JSON/TS** | Single source; Rust receives theme through `nsh.json` `"theme"` and can read tokens from nsh theme APIs if needed. |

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

- **Single design system package** `apps/peno-ui/` holds:
  - `theme.json` — canonical shadcn `cssVars` for light/dark, all existing Peno roles: base roles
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
  - `src/index.ts` barrel; feature imports this package through each app's `src/ui/index.ts` re-export.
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
| App `src/ui/index.ts` | App-specific theme wrapper/assets, re-exports shared ui, app-only patterns (e.g. provider mark tile, composer quiet trigger) | Raw color/radius values duplicated from design system |
| App `src/features/*` | Pages and domain components: chat timeline/process group/message, composer, sidebar, settings panes, pairing, devices, usage table, automations, bots | Direct `nsh/base` control imports where a `ui` equivalent exists; direct raw style overrides of controls |
| Native facade `src/native/*.ts` | Typed wrappers around `Peno`/`MobileNative` exports: accessor subscriptions, command helpers, error mapping, `isAvailable` checks | UI rendering or styling |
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
| Settings | `ui/settings.rs`, `settings/{general,appearance,agents,agents/install,advanced,about}.rs` | `features/settings/{SettingsPanel,SettingsNav,GeneralPane,AppearancePane,AgentsPane,AgentEditor,InstallAction,AdvancedPane,AboutPane}.tsx` | Separate `<Window id="settings" kind="dialog" parent="main">`; forms use `ui/Field`, `Select`, `Segmented`, `Switch`; install state from native accessor; update phase cards |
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

1. **Foundations**: `theme.json` + `tokens.ts`, `motion.ts`, `Icon` + icon set, core `ui` (Button, IconButton,
   Field, Select/OptionRow, Switch, Segmented, ListRow, Dialog, Sheet, Badge/Spinner/Empty), gallery page,
   token/motion/contrast tests.
2. **Independent screens** (low shared state; fast feedback while building confidence): settings
   About/Appearance/General/Advanced, Usage, Automations, Bots, Remote pages, workspace settings dialog.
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

Today `apps/desktop/Cargo.toml` depends on `peno-daemon = { path = "../../daemon" }` (for IPC types,
snapshots, env overrides, provider metadata, in-process test daemon). Move shared DTO/frame definitions to
a small crate, e.g. `daemon-api/` or inside `protocol/rust` as a `peno-daemon-api` crate:

- `Endpoint`, `DesktopMessage`, `ServerMessage`, `StateSnapshot` and nested session/workspace/item DTOs,
  `Command`/`View` re-exports from `peno-protocol`.
- Used by `daemon` (server side), `apps/desktop/ext/peno-native` (client side), tests.
- Keep `peno_daemon` as a dev-dependency/feature of the desktop nshm only if in-process test daemon is
  still needed; production nshm depends only on the contract crate + `peno-chat-presentation` +
  `peno-provider-icons` + updater/install crates it actually uses.
- Benefits: smaller desktop binary and faster `nsh check`/`nsh test` host builds; clear layer boundary
  (protocol/client cannot pull in agent adapters/tokio daemon runtime accidentally); makes future TSX or
  native clients cheaper.
- Cost: one-time extraction of serde types and daemon imports; update lockfiles/tests. Do it during the
  foundation stage before the screen rewrite so the new nshm starts clean.

### 7.2 One token source, one component source

- Merge desktop `theme.rs` and mobile `lib.rs` color constants into `apps/peno-ui/theme.json` (same values;
  add both desktop and mobile roles; keep backwards-compatible token names). Both apps point `nsh.json`
  `"theme": "../peno-ui/theme.json"`.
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

### 7.4 i18n and shared presentation

- UI chrome: add `locales/en.json` and `locales/zh-CN.json` per app (or shared fragments copied into both)
  using `nsh/i18n` `t()` with typed keys; map `LanguagePreference::Auto/English/Chinese` to
  `setLocale(null/"en"/"zh-CN")` and persist the existing `language` Storage key.
- Shared domain output: process group titles/summaries, tool action labels, permission/effort labels,
  message previews, speech error text and Link errors stay in `peno-chat-presentation` / `peno-link` /
  daemon, exported through nshm synchronous functions or localized at command time. Avoid two copies of
  the same en/zh strings; add parity tests for both locales and no hardcoded English in shared `ui` (labels
  are props or keys).
- The rewrite replaces the legacy Rust `tr(en, zh)` UI string table with `locales/` catalogs; temporary
  internal comparisons against the old Rust strings during development are not shipped as a dual text
  system at cutover.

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

- **Port the 403 existing Rust tests** (265 desktop + 138 mobile): every test is mapped in a tracking
  checklist to a TSX/headless test or, where the behavior now lives in the nshm, to a retained Rust unit
  test. UI/flow/layout tests become `*.test.tsx` headless tests (selectors `id:`, `role:`, `label:`, `text:`);
  pure native/domain tests stay `cargo test` in `ext/` and remain linked into `nsh test`. Maintain a parity
  checklist per screen: desktop/mobile, light/dark, en/zh, keyboard and screen reader names, reduced motion,
  empty/loading/error/offline states.
- Use `testID` sparingly for structural hooks (matching existing `test-id`s where tests depend on them);
  prefer role/label queries for user-visible controls.
- Keep the `peno-daemon` e2e suite (fake CLIs, golden JSONL, Link fixtures) unchanged as the invariant
  behind the UI rewrite.

---

## 9. One-shot full migration plan and milestones

### 9.1 Strategy: one release-level switch, no production dual-stack

Peno is pre-release with no online users. The migration therefore does **not** keep a long-lived Rust+TSX
coexistence layer, runtime feature flags, production per-screen dual-run, or rollback to the old Rust UI.
Instead:

- **Single cutover**: both apps are rewritten fully in TSX and switch once in the cutover release. The
  legacy Rust UI is deleted in the same release; the daemon, Link v2 protocol, relay, persistence and
  update manifest format stay unchanged.
- **One source of truth while rewriting**: the existing Rust UI implementation and its 403 tests are the
  behavioral specification. Rewrites happen on a migration branch/working tree against that reference; the
  production Rust root remains the only shipped UI until cutover, and the TSX entry is run explicitly with
  `nsh run App.tsx` / `nsh package App.tsx` during development and spikes.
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
| **S0 — Early capability spikes (de-risk)** | 2–3 weeks | Prove the hard boundaries before touching 60k LOC of UI. Run spikes in parallel where possible; each has a go/no-go report. | **1. IPC via nshm (desktop)**: `ext/peno-native` skeleton connecting to/decoding a temp daemon (endpoint/token, subscribe/latest-wins, RPC, spawn/build-id, accessors + commands), including a check that future UDS/named-pipe transport stays internal. **2. QuickJS streaming/long-list perf (both targets)**: prototype `List` timeline + `TextView` streaming at 10k messages / 100 tok/s, CJK IME, selection/copy, `nsh test --trace` / `--target --headless` measurements vs Rust baseline; record mount items/CPU/memory/startup. **3. Platform capability/package spikes**: speech (`nsh-extra` TSX vs Rust wrapper), push wake completion on real iOS/Android, scanner camera/photo on device, iOS Keychain, desktop updater (signature/SHA/size/translocation/daemon stop vs `nsh/updater`), and `nsh package` metadata merge (Info.plist/entitlements/Android manifest/updater config) on real platforms. **4. Shared packaging probe + metrics**: shared `theme.json` path, relative shared TSX import, baseline package size/startup/memory. | Go/no-go decision signed off: no architectural blocker; perf/package budgets agreed; updater/speech/push/scanner/keychain choices fixed; `nsh check/build/test/package` works on the target matrix; if a spike fails, stop before the full rewrite and scope a bounded fallback. |
| **S1 — Foundations** | 2–3 weeks | Build the final shared foundations and native facades; no production UI switch yet. | `apps/peno-ui` complete core (`theme.json`, motion, `Icon` set, `ui` controls, gallery); `peno-daemon-api` extraction (or approved alternative); desktop `ext/peno-native` full daemon store/command/updater/install/presentation/platform facade; mobile `ext/peno-mobile-native` full link/keychain/push/cache/scan/presentation facade; generated `.nsh/types` verified; CI commands understood. | Component gallery passes design checklist (light/dark, reduced motion, keyboard/a11y, contrast); facade tests pass in Rust and TSX; accessor granularity avoids full-snapshot crossings; `nsh check/build/test` clean on both apps. |
| **S2 — Desktop full rewrite** | 5–6 weeks | Rewrite the entire desktop UI in TSX against the existing Rust UI as the reference; internal vertical slices (shell/window chrome → sidebar/directory → settings/automations/bots/usage/remote → chat/timeline/approvals → composer/queue/pickers/attachments/voice → dialogs/drop/rename). | All desktop screens/components in `apps/desktop/src/features` on `apps/peno-ui` + `peno-native`; port desktop's 265 tests into TSX/headless tests or retained nshm Rust tests; parity checklist filled in; trace benchmarks run. | Desktop feature parity checklist complete; TSX/headless tests cover 265-test mappings; 10k/100 tok/s/IME/selection-copy kill criteria pass on `nsh test --trace`; no full-list remounts; `nsh check/build/test` green. |
| **S3 — Mobile full rewrite** | 4–5 weeks (can overlap S2 after S1) | Rewrite all mobile screens in TSX: pairing/scan, Home directory and new-session draft, conversation/timeline/process/markdown/attachments/composer/voice/options sheet, usage, devices/My desktops/About/diagnostics/speech settings. | All mobile features on `apps/peno-ui` + `peno-mobile-native`; port mobile's 138 tests into TSX/headless tests or retained nshm Rust tests; parity checklist filled in; simulator/device verification. | Mobile remote-control flow parity; iOS/Android simulator/device checks for pairing, resume, switching, scan/photo import, push wake, keychain, offline cache, large text; `nsh check/build/test` green. |
| **S4 — Integration, parity, and release gate** | 2 weeks | Integrate both apps on the migration branch; complete the 403-test mapping, real-platform QA and packaging verification; update scripts/CI/docs. | Complete parity checklist (every screen/state/locale/theme/platform/a11y/motion item); all 403 old tests mapped; packaged smoke builds on macOS arm64/x64, Windows, Linux, iOS simulator/device, Android with metadata/permissions/entitlements/updater config verified; release scripts/workflows ready for mixed layout; architecture docs updated. | No open parity gaps; typed checks/build warnings resolved; full test suite and release verification pass; performance/size/startup within budgets; rollback note (revert build/branch) recorded. |
| **S5 — Single cutover release** | 1 week | One release-level switch and cleanup. | Both apps point at mixed `nsh.json` (no `"rust"`/`"root"`, `ext/` crates under `dependencies`, `App.tsx` entries); legacy Rust UI modules and UI-only Rust tests deleted in the same release; dead code/dependencies removed; package/sign/publish via updated workflows; version bump. | Shipped builds contain only TSX UI + nshm/native crates; no runtime feature flag or legacy UI path; all platform artifacts pass verification; daemon/protocol/relay unchanged; rollback is reverting this release. |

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
  the existing Rust UI and all 403 tests, continuous branch checks/traces during S2–S3, vertical internal
  slicing for reviewability, and the S4 release gate before flipping the single switch.

### 9.4 Cutover parity and definition of done

- **Screens and states**: every user action and state from DESIGN.md and architecture behavior exists:
  empty/loading/error/offline/streaming/approval/queue/permissions, desktop and mobile as applicable.
- **Tests**: all 403 existing Rust tests mapped (TSX/headless replacement or retained nshm unit test);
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
- **Cleanup**: legacy Rust UI files, exports, tests and dependencies are removed in the cutover commit;
  `nsh.json` is mixed mode with no `root`; docs updated; rollback note is "revert release/branch".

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
| Test coverage regression during UI rewrite (265 desktop + 138 mobile = 403 Rust tests) | High / Medium | Map and port all 403 tests in one tracking checklist (TSX/headless or retained nshm unit tests), keep daemon/domain tests untouched, write TSX tests alongside each internal slice, use role/label selectors; no cutover with unmapped tests or skipped flows. |
| Accessibility/keyboard/IME/motion regressions | Medium / Medium | Use `nsh/base` semantic controls, design-guide finishing checklist, tests on real platforms for IME/focus, reduced-motion paths, component gallery review. |
| State ownership/drift (drafts, prefs, connection state) | Medium / Medium | State ownership matrix; one writer; commands + accessors; keep existing `Storage` keys; revision guards for optimistic state; review checklist for new state. |
| UI behavior/visual drift from current DESIGN.md | Medium / Medium | Shared tokens from current values; full parity checklist derived from the Rust UI and DESIGN.md; motion inventory per screen; screenshots light/dark; design review checklist; no raw colors/radii; S4 gate before cutover. |
| Updater regression (signature/SHA/size checks, daemon stop, running-session guard, rollback) | Medium / High | Decide Rust updater vs `nsh/updater` in the S0 spike using identical checks; add packaged-only tests with fake manifests/ed25519; preserve `nsh.json` updater config and release verification scripts; verify in S4. |
| Mobile background push/notification/wake behavior changes | Medium / High | Prove push wake/background completion on a real device in S0; keep the Rust push bridge unless TSX `Push` matches the 20 s completion contract; preserve APNs metadata and verify packaged device behavior in S4. |
| Scope/time overrun on 35k+25k LOC full rewrite; late integration gaps | High / Medium | Time-boxed S0 spikes with go/no-go; freeze new Rust UI; shared `peno-ui` and native facades first; vertical internal slices checked continuously on the migration branch; track burndown against all screens and 403 tests; if spikes fail, stop and re-scope before the rewrite. |
| NSH 0.11 bugs/limitations discovered mid-migration | Medium / Medium | Pin 0.11.0; surface them in S0 spikes; follow NSH skill's "when NSH itself is wrong" process (minimal repro, upstream fix/issue, narrow documented workaround); don't fork NSH in app code. |
| Security: accidental broad `capabilities`/fs/home grants or sensitive logic in JS | Low / High | Keep sensitive work in Rust trust domain; avoid adding `capabilities` key unless needed; if added, grant least privilege; no raw keys/tokens in TSX; TSX hardening stays on. |

---

## 11. Target directory layout

```text
apps/
  peno-ui/                         # Shared TSX design system (no domain imports)
    theme.json                     # canonical tokens (light/dark, desktop+mobile roles)
    src/
      tokens.ts                    # token() helpers, token names
      motion.ts                    # durations/easings/reduced-motion helpers
      icons.tsx                    # Icon + one SVG family
      ui/
        Button.tsx  IconButton.tsx  Field.tsx  Select.tsx  OptionRow.tsx
        Switch.tsx  Segmented.tsx  ListRow.tsx  Menu.tsx  Dialog.tsx
        Sheet.tsx   Tooltip.tsx    Toast.tsx   Badge.tsx  Avatar.tsx
        Empty.tsx   Spinner.tsx    Skeleton.tsx Progress.tsx ...
      index.ts
  desktop/
    nsh.json                       # mixed: dependencies path ext/peno-native, theme ../peno-ui/theme.json
    App.tsx                        # entry: mount(DesktopApp)
    tsconfig.json                  # includes ../peno-ui/src
    ext/
      peno-native/
        Cargo.toml                 # [workspace], nsh-core/base 0.11, contract/presentation crates
        src/
          lib.rs                   # #[native_module("peno/native")]
          daemon/{mod,ipc,client,store,commands}.rs
          update.rs
          install.rs
          presentation.rs
          platform/{macos_window,invite,qr,drop}.rs
    src/
      shell/AppShell.tsx           # shell component; App.tsx mounts it
      ui/index.ts                  # re-exports peno-ui + desktop-only patterns
      native/{daemon,update,install,presentation}.ts
      store/ui.ts                  # screen-local/shared TSX view state
      features/
        shell/ sidebar/ chat/ composer/ settings/ automations/ bots/ usage/ remote/ workspace/
      i18n.ts
    locales/{en.json,zh-CN.json}
    tests/*.test.tsx               # TSX flow tests
  mobile/
    nsh.json                       # mixed: dependencies path ext/peno-mobile-native + nsh-extra + nsh-scanner
    App.tsx
    ext/
      peno-mobile-native/
        Cargo.toml
        src/
          lib.rs                   # #[native_module("peno-mobile/native")]
          link/{mod,connection,pairing,devices,identity}.rs
          push.rs  cache.rs  scan.rs  device.rs  presentation.rs
    src/
      ui/index.ts
      native/{link,push,cache,scan}.ts
      features/{pairing,home,chat,devices,usage,settings}/
      i18n.ts
    locales/{en.json,zh-CN.json}
    tests/*.test.tsx
apps/peno-chat-presentation/       # stays shared Rust rules + en/zh chat labels
apps/peno-provider-icons/          # stays shared Rust embedded SVG marks
apps/peno-link/                    # stays shared Rust Link v2
daemon-api/ (or protocol/daemon-api) # new contract crate extracted in S1
```

Shared TS import style (verified on 0.11): each app keeps `src/ui/index.ts` re-exporting from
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
// apps/desktop/src/native/peno.ts — get accessors once at module load; never per component render.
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
// apps/desktop/App.tsx
import { ErrorBoundary, mount, Text, View } from "nsh";
import { Window } from "nsh/desktop";
import { AppShell } from "./src/features/shell/AppShell";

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
// apps/desktop/src/features/chat/Timeline.tsx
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
// apps/desktop/src/features/chat/MarkdownView.tsx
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
// apps/mobile/App.tsx
import { ErrorBoundary, mount, Text, View } from "nsh";
import { createNavStack, NavPage, NavStack } from "nsh/base";
import { PairingPage } from "./src/features/pairing/PairingPage";
import { HomePage } from "./src/features/home/HomePage";
import { ConversationPage } from "./src/features/chat/ConversationPage";
import { DevicesPage } from "./src/features/devices/DevicesPage";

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
// apps/desktop/App.test.tsx / apps/mobile/App.test.tsx pattern
import { expect, open, test } from "nsh/test";

test("workspace shell opens", async () => {
  const app = await open("./App.tsx", {
    modules: { "peno/native": { selectWorkspace: async () => {} } },
  });
  await app.waitFor("id:welcome-open-folder");
  expect(app.shows("id:welcome-open-folder")).toBe(true);
});
```

For tests that need real Rust state (recommended for end-to-end flows), omit `modules` stubs and drive the
real nshm against a temp daemon dir / fake CLI fixtures; remember stubs cannot replace exports returning
`Promise<Accessor<T>>` — stub commands/data or use the real store.

---

## 13. Open questions and decisions requested

1. **Approve mixed mode for both apps** (desktop + mobile) with `ext/` Rust nshm crates and the shared
   `apps/peno-ui` design system, delivered as a one-shot full rewrite and single cutover release. Alternative:
   stay on Rust UI if S0 capability spikes fail.
2. **Approve the native boundary** (§4.2): desktop daemon IPC/store/updater/installer and mobile
   Link/E2EE/keychain/push/cache stay Rust; all screens become TSX in the single cutover. Confirm no
   requirement to reach pure TSX (would require daemon IPC redesign and new native implementations).
3. **Approve extracting `peno-daemon-api`** during S1 to decouple the desktop nshm from the full daemon
   crate, or defer if lockfile/CI churn is a concern.
4. **Internal sequencing and staffing**: after S1, run desktop and mobile full rewrites in parallel (two
   engineers) or sequence mobile then desktop? Both land in the same one-shot cutover; recommend parallel
   tracks if staffing allows, otherwise mobile-first internally for smaller surface area while desktop
   starts with shared shell/chat components. Confirm whether desktop and mobile cutover artifacts publish
   on the same day or back-to-back with no dual-stack overlap.
5. **Updater strategy (S0 spike decision)**: keep the current Rust updater in the nshm or converge on
   `nsh/updater` TSX in the rewrite. Decide whether `nsh/updater` can provide Peno's SHA-256/size checks,
   mach-o translocation/read-only access checks, running-session guard, daemon shutdown and custom update
   phases without regressing release verification.
6. **Speech controller (S0 spike decision)**: adopt TSX `Speech` from `nsh-extra` 0.11 (with `speech`
   capability if a `capabilities` key is ever added) or keep the current Rust speech wrapper and export
   signals/events; either way keep `SpeechInsertSession` logic single-sourced.
7. **Active draft ownership**: confirm TSX owns the live composer edit buffer (with debounced sync to
   daemon/native persistence) versus Rust owning every keystroke. TSX is recommended for IME/undo/caret
   responsiveness; needs careful session-switch flush and revision tests.
8. **Shared UI consumption**: relative imports through `src/ui/index.ts` (verified on 0.11) vs
   `resolve.alias` with ambient declarations/paths. Relative imports are recommended; decide whether a
   follow-up repo tooling package/build step is desired.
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
  `apps/peno-provider-icons/**`, `scripts/`, `.github/workflows/ci.yml` and release workflows.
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
