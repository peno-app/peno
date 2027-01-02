# iOS native UI audit: NSH 0.11 TSX vs Peno mobile

Scope: `apps/mobile` on branch `refactor/tsx-ui`, NSH `0.11.0` (`.nsh_version`, `nsh 0.11.0`),
verified against the official docs at `https://nsh.dev` (`.md` versions), the bundled
`.agents/skills/nsh/references/` and `nsh-design-guides`, generated
`apps/mobile/.nsh/types/nsh/{types,base,mobile,index}.d.ts`, and the local crate sources
`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/nsh-platform-ios-0.11.0/` and
`nsh-base-0.11.0/`.

## 1. What NSH 0.11 actually supports on iOS

### Native navigation stack and navigation bar

`createNavStack` / `NavStack` / `NavPage` from `nsh/base` map to `UINavigationController` on iOS:
native header, large titles, system back button, interactive swipe-back, push/pop transitions, and
pages that stay mounted while in the stack. ([docs/navigation.md](https://nsh.dev/docs/navigation.md),
[elements/nav-stack.md](https://nsh.dev/elements/nav-stack.md),
`.nsh/types/nsh/base.d.ts:7141-7202`, `nsh-platform-ios-0.11.0/src/navigation.rs:1383-1425`)

`NavPage` props (complete list in `.nsh/types/nsh/types.d.ts:1411-1478` and
`nsh/base.d.ts:7228-7260`):

| Area | Props |
|---|---|
| System bar | `title`, `headerVisible`, `headerTransparent`, `headerShadowVisible`, `headerBackgroundOnScroll`, `headerLargeTitle`, `headerTitleAlign` (Android-only; iOS always centers), `headerStyle` (`backgroundColor`, `color`, `tintColor`), `headerClass` (`bg-*`, `text-*`, `tint-*`) |
| Slots | `header` (desktop/web only), `headerLeft`, `headerRight`, `headerTitle`, `headerBackTitle`, `headerBackVisible` |
| Native iOS bar buttons | `ios={{ headerLeftItems, headerRightItems, headerLeftSystemItem, headerRightSystemItem, headerLeftSymbol, headerRightSymbol }}`. `HeaderItem` supports `systemItem`, `symbol`, `label`, `title`, `badge`, `key`, `disabled`, `onPress`, `menu` (`MenuItem` with `submenu`, `destructive`, `symbol`, `onSelect`), `sharesBackground`. On iOS 26+ adjacent buttons share one **glass capsule**; `sharesBackground: false` gives a button its own capsule. |
| Behavior | `popOnSwipe` (default `true`, interactive iOS swipe-back following the finger), `popOnBack` (default `true`), `onBackPress`, `onDismiss`, `animation` (`default`, `slide`, `fade`, `shared`, `none`), `ios={{ zoomTransition }}` (iOS 18+ `preferredTransition = .zoom`), `statusBar`, `hidesBottomBarWhenPushed`, `ios={{ supportedOrientations }}` |

`NavStack` also provides `onChange` and `createNavStack` provides `routes()` / `push` / `pop` /
`popToRoot` / `replace` / `setRoutes` / `remove`; native back (button, swipe, browser back) removes
the route from `routes()` automatically. `onTransitionStart` / `onTransitionEnd` / `onGestureCancel`
report push/pop and cancelled back gestures.

There is no separate `UINavigationBar` or `UIToolbar` element in NSH 0.11. The system navigation bar
is owned by `NavPage`; `nsh/base`'s `Toolbar`/`ToolbarGroup` is an app-styled keyboard-focus
container, not a UIKit `UIToolbar`. `nsh/mobile` exposes `TabBar` (native `UITabBar`, Liquid Glass on
iOS 26), `InputAccessoryView` (iOS `inputAccessoryView`), `Haptics`, `AppSettings`, `BackHandler`
(Android only). ([modules/nsh-mobile.md](https://nsh.dev/modules/nsh-mobile.md),
[elements/toolbar.md](https://nsh.dev/elements/toolbar.md))

### Liquid Glass / glass / material effects — **supported in 0.11**

NSH 0.11 does expose Apple's Liquid Glass:

- Style keys `glassEffect` (`"none" | "regular" | "clear" | "regular interactive" | "clear interactive"`)
  and `glassTintColor` (`ColorValue | null`); Tailwind classes `glass`, `glass-clear`, `glass-none`.
  On iOS 26+/macOS 26+ this uses `UIGlassEffect`; Android 13+ gets a matching glass shader; older
  systems use `backdropFilter`. ([docs/styling.md](https://nsh.dev/docs/styling.md),
  `.nsh/types/nsh/types.d.ts:368-370`, `.agents/skills/nsh/references/tsx.md:356-367`,
  `nsh-platform-ios-0.11.0/src/visual.rs:219-311, 480, 966-1019`)
- `nsh-platform-ios-0.11.0/src/visual.rs:228-249` dynamically resolves `UIGlassEffect`, calls
  `effectWithStyle:` (`.regular` / `.clear`), `setInteractive:` for `"... interactive"`, applies
  `tintColor`, and shapes corners via iOS 26 `UICornerConfiguration`. It returns `None` before
  iOS 26, where `UIBlurEffect` / `backdropFilter` remains the fallback.
- `ios={{ backdropMaterial: "ultraThin" | "thin" | "regular" | "thick" | "chrome" }}` with a positive
  `backdropFilter: "blur(30px)"` selects UIKit's system blur materials on older iOS
  (`.nsh/types/nsh/types.d.ts:1126`, `visual.rs:204-215`).
- **The native `UINavigationBar` gets Liquid Glass for free** when the page does not override its
  appearance: `nsh-platform-ios-0.11.0/src/navigation.rs:3387-3400` (`header_appearances`) returns
  `None` (UIKit's own appearance) when `background_color`, `title_color`, `header_transparent` and
  `header_shadow_visible` are at their defaults; otherwise `configureWithOpaqueBackground()` /
  `configureWithDefaultBackground()` is applied (`navigation.rs:3413-3445`). Leaving `headerStyle` /
  `headerClass` unset therefore preserves iOS 26's glass bar and hairless look; setting an opaque
  `backgroundColor` defeats it. `headerRightItems` / `headerLeftItems` use native
  `UIBarButtonItem` + `sharesBackground`, giving iOS 26 glass capsules (`navigation.rs:2196, 2310-2371`).
  `UITabBar` via `nsh/mobile` is Liquid Glass on iOS 26 ([modules/nsh-mobile.md](https://nsh.dev/modules/nsh-mobile.md)).
- Design guide rule: on iOS 26+ floating glass views must use `backgroundColor: "transparent"`,
  `borderWidth: 0`, `boxShadow: "none"` plus `glassEffect: "regular"`, because NSH draws the view's
  background *over* the glass material; never stack `glassEffect` inside `glassEffect`
  (`.agents/skills/nsh-design-guides/references/design-guides.md:1618-1703, 1749-1753`).

### Sheets, dialogs, detents, status bar, safe areas, keyboard

- `Sheet` (`nsh/base`) is an app-styled panel at an edge with `side`, `detents`
  (`"medium" | "large" | { height } | { fraction }`), `detent`, `defaultDetent`, `grabber`,
  `footer`, `closeOnSwipe`, `backdropClass`, `popupClass`, `onOpenChange`, `onDetentChange`.
  It is a modal dialog on all platforms and lifts natively with the software keyboard; inside a
  lifted sheet `env(keyboard-inset-height)` reads 0. ([elements/sheet.md](https://nsh.dev/elements/sheet.md),
  `.nsh/types/nsh/base.d.ts:5401-5463`)
- `Dialog` (`nsh/base`) presents in its own native window layer. On iOS `presentation` selects
  `"fullScreen" | "pageSheet" | "formSheet"`; `pageSheet`/`formSheet` are **system** sheets with native
  swipe-down dismissal, `detents`, `detent`, `defaultDetent`, `grabber`,
  `largestUndimmedDetent`, `statusBar`, `onDetentChange`, `onOpenChange`. A `NavStack` inside a
  `pageSheet` gets the native header, back button and swipe-back.
  ([elements/dialog.md](https://nsh.dev/elements/dialog.md), `.nsh/types/nsh/types.d.ts:1481-1520`)
- `AlertDialog.show` provides the system `UIAlertController` alert / action sheet.
  ([elements/alert-dialog.md](https://nsh.dev/elements/alert-dialog.md))
- `statusBar` on `NavPage` and `Dialog` (`{ foreground?: "auto" | "light" | "dark", hidden?, animated? }`)
  and `nsh.json`'s `"statusBar"` control `preferredStatusBarStyle` / `prefersStatusBarHidden` like
  UIKit view controllers; the most recently shown page or dialog wins field by field. If `nsh.json`
  declares `capabilities`, `"statusBar": true` is required.
  ([modules/nsh-base.md#status-bar](https://nsh.dev/modules/nsh-base.md#status-bar),
  `navigation.rs:535-550`)
- `env(safe-area-inset-*)`, `safeArea`, `safeAreaInsets()` and `env(keyboard-inset-height)` /
  `keyboardFrame()` give native safe-area and keyboard avoidance. Inside a `NavPage` with a visible
  opaque header the top inset is 0; inside a `Dialog` insets are the dialog's own.
  ([elements/safe-area.md](https://nsh.dev/elements/safe-area.md),
  [elements/keyboard.md](https://nsh.dev/elements/keyboard.md), `.nsh/types/nsh/index.d.ts:588-600`)

### How it should be done in TSX for iOS 26

1. Root `NavStack` with `createNavStack`; return `<NavPage>` per route. Use `title` and native
   `headerLeft`/`headerRight`/`headerTitle` slots; leave `headerStyle`/`headerClass` unset on iOS so
   UIKit's Liquid Glass bar is preserved (only set `headerShadowVisible={false}` if the hairline is
   unwanted). Use `header` only for desktop/web fallback.
2. For iOS trailing actions prefer `ios={{ headerRightItems: [...] }}` with `symbol: "ellipsis.circle"`
   + `menu` (native `UIBarButtonItem` + `UIMenu` + glass capsule) over a hand-drawn trigger `View`.
3. Use `Dialog presentation="pageSheet"` + `detents` + `grabber` for native iOS sheets, with a
   `NavStack` inside when the sheet has subpages; use `Sheet` for app-styled bottom sheets on all
   platforms. Keep glass surfaces transparent with `glassEffect: "regular"` and a `backdropFilter`
   fallback.
4. Set `statusBar={{ foreground: "light" }}` on any dark full-screen page/dialog; pad root views
   with `env(safe-area-inset-*)` and chat composers with `env(keyboard-inset-height)` or reactive
   `keyboardFrame()` + `safeAreaInsets()` (avoid double-counting the home indicator).

## 2. Peno's current implementation

| File | Current usage |
|---|---|
| `apps/mobile/app/shell/AppShell.tsx:16-89` | `createNavStack<string>(["home"])`; Rust `MobileShell.state().routes` mirrored into `nav.setRoutes()` in a `queueMicrotask`; `onDismiss` calls `MobileShell.dismissRoute(route)`. `<Window id="peno-mobile">` wraps `NavStack` + `<Shell />` + `<ScanSheet />`. Home `NavPage` has `headerVisible={false}`, `headerShadowVisible={false}`, `headerBackTitle="Sessions"`. Devices/conversation `NavPage` use `headerClass="bg-background text-foreground tint-foreground"`; conversation adds `headerTitleAlign="center"`, `headerTitle={<ConversationHeaderTitle />}`, `headerRight={<ConversationHeaderRight />}`. |
| `apps/mobile/app/features/conversation/ConversationHeader.tsx` | Native `headerTitle`: two-line title + status dot. Native `headerRight`: custom `<Menu presentation="sheet" grabber>` with a custom SVG "more" trigger and custom sheet rows, driven by Rust `Header` bridge. No `ios={{ headerRightItems }}`. |
| `apps/mobile/app/features/conversation/ConversationScreen.tsx:17` | `pl/pr-[env(safe-area-inset-left/right)]`, `pb-[calc(env(keyboard-inset-height)+10px)]`; no bottom safe-area padding when keyboard is hidden (fixed — see §4). |
| `apps/mobile/app/features/home/HomeScreen.tsx:633`, `pairing/PairingScreen.tsx:74` | Headerless home root uses `pt-[env(safe-area-inset-top)]`, left/right insets and keyboard insets; custom branded toolbar. Matches DESIGN.md ("The offline page owns its branded top row"). |
| `apps/mobile/app/shell/ScanSheet.tsx:55-65` | `Dialog presentation="fullScreen"` with custom header row, `bg-viewer`, safe-area padding; `statusBar` was missing (fixed — see §4). |
| `apps/mobile/app/features/devices/AddDesktopSheet.tsx:123-190` | `Dialog presentation={platform.select({ ios: "pageSheet", default: "fullScreen" })}` with custom header row and `bg-background`; no `NavStack`/`NavPage` inside. |
| `apps/mobile/app/features/conversation/PreviewScreen.tsx:18-25`, `AttachmentSheet.tsx`, `OptionsSheet.tsx`, `UsageScreen.tsx`, `VoiceLanguageSheet.tsx`, `WorkspaceSettingsSheet.tsx` | `Dialog` (image preview, `statusBar={{ foreground: "light" }}`) and `Sheet` (app-styled bottom sheets with `popupClass`, `backdropClass`, `closeOnSwipe`, safe-area bottom padding, `maxHeight` scroll constraints). |
| `apps/mobile/nsh.json`, `apps/mobile/DESIGN.md` | No `"statusBar"` key, no `"capabilities"`, no glass tokens. DESIGN.md specifies native nav stack, system back gesture, safe areas, keyboard insets, native sheets/dialogs, "Use the system ellipsis on iOS", and "Keep the editor above the keyboard without applying the bottom safe area twice". |
| Previous Rust implementation (`apps/mobile/src/lib.rs:125-141`, `src/chat/mod.rs:653-739`, `src/chat/pairing.rs:907-955`, `src/scan.rs:187-232`, `src/ui/sheet.rs`) | Same `nav_stack()` + `nav_page()` structure; `header_visible(false)` on home, `header_style_with(|s| s.bg(PAPER).text_color(INK).tint_color(INK))` on conversation/devices, `header_title_align(Center)`, custom `header_title`/`header_right` More sheet. `conversation_content` used `.pb_keyboard()` + `composer_bottom_padding` (home-indicator inset when keyboard hidden). `add_desktop_sheet` had a `NavStack`/`NavPage` with native Close `header_right_system_item`. `scan.rs` dialog and nav page set `.status_bar(StatusBarStyle::Light)`. |

No `glassEffect`, `glassTintColor`, `backdropFilter`, or `ios={{ backdropMaterial }}` appears anywhere
in `apps/mobile/app` or `apps/mobile/src` (grep confirmed).

## 3. Confirmed issues vs acceptable custom design

### Confirmed issues / regressions

| # | Severity | Finding | Evidence |
|---|---|---|---|
| 1 | High | **Conversation composer loses home-indicator padding when the keyboard is hidden.** Outer `ConversationScreen` View only padded `env(keyboard-inset-height)+10px`; with keyboard down this is 10 pt, so the composer sits over the home indicator. Rust had `pb_keyboard()` + `composer_bottom_padding` (`safe_area().bottom + 10`), and DESIGN.md explicitly requires avoiding double safe-area + keyboard padding. | `ConversationScreen.tsx:17` vs `src/chat/mod.rs:828-857`, `DESIGN.md:194` |
| 2 | High | **Scanner full-screen dialog lost light status-bar foreground.** `ScanSheet` draws `bg-viewer` (`#201F1D`) over the whole screen but omitted `statusBar={{ foreground: "light" }}`; with `"auto"` status bar content, time/battery icons become dark-on-dark in light appearance. The Rust dialog and nav page both set `.status_bar(StatusBarStyle::Light)`, and `PreviewScreen` still sets it on its dark `Dialog`. | `ScanSheet.tsx:55-65` vs `src/scan.rs:210, 221`, `PreviewScreen.tsx:21`, `modules/nsh-base.md#status-bar` |
| 3 | Medium | **iOS 26 Liquid Glass navigation bar is explicitly disabled.** `headerClass="bg-background text-foreground tint-foreground"` on devices and conversation forces `configureWithOpaqueBackground()` (`navigation.rs:3413-3426`), replacing UIKit's Liquid Glass bar; `headerShadowVisible={false}` is not set on those pages either. This was inherited from Rust `header_style_with`, so it is a migration carry-over / missed 0.11 capability rather than a new regression. | `AppShell.tsx:62, 74`, `src/chat/mod.rs:734`, `navigation.rs:3387-3400`, `docs/styling.md` |
| 4 | Medium | **Add-desktop iOS page sheet lost its native navigation bar.** Rust presented `Dialog presentation="pageSheet"` containing a `NavStack`/`NavPage` with system title and `header_right_system_item(Close)`. TSX replaced it with a `Dialog` + custom title row and `bg-background`, losing native bar buttons, native sheet header, and covering the sheet's glass material. | `AddDesktopSheet.tsx:123-148` vs `src/chat/pairing.rs:907-955` |
| 5 | Medium | **Conversation trailing action uses a custom SVG More icon + custom sheet instead of native iOS system item.** DESIGN.md says "Use the system ellipsis on iOS". NSH 0.11 offers `ios={{ headerRightItems: [{ symbol: "ellipsis.circle", label, menu: [...] }] }}` (native `UIBarButtonItem` + `UIMenu` + iOS 26 glass capsule). Rust also used a custom icon, so this is an unmet design goal, not a TSX regression. | `ConversationHeader.tsx:18-21, 94-167`, `DESIGN.md:49-50`, `elements/nav-stack.md` |
| 6 | Low | **Stale/inert props and unnecessary desktop wrapper.** `headerTitleAlign="center"` is ignored on iOS; `<Window id="peno-mobile">` is not needed on mobile (off-desktop `<Window>` just renders content in the one surface; docs say a mobile app does not need one). NavPage `header` slot is not provided, so desktop/web would show no header (mobile-only target). | `AppShell.tsx:36, 73`, `modules/nsh-desktop.md`, `elements/nav-stack.md` |
| 7 | Low | **No glass material adoption anywhere.** NSH 0.11 supports `glassEffect` + `backdropFilter` + `glassTintColor`, but all sheets/dialogs use opaque `bg-card`/`bg-background` fills, so even native `pageSheet` glass is veiled on iOS 26+. This is a deliberate high-contrast theme choice (`docs/architecture.md:548` for desktop), not a bug, but worth an explicit decision for iOS. | `apps/mobile/app/**`, `docs/styling.md`, `design-guides.md:1653-1655` |

### Acceptable custom design (no change needed)

- **Headerless root with custom branded top row** (`home` route): matches Rust and DESIGN.md;
  `headerBackTitle="Sessions"` still supplies the native back label on pushed pages; top/left/right
  safe-area padding is applied in `HomeScreen` and `PairingScreen`.
- **Native `NavStack` route mirroring from Rust**: `createNavStack` + `setRoutes` + `onDismiss` ->
  `dismissRoute` keeps Rust as the single route owner and preserves native swipe-back. The
  `queueMicrotask` deferral avoids writing a signal inside an effect (commit `0fa50c4`).
- **`Sheet` for app-styled bottom sheets** (options, attachments, usage, voice language, workspace
  settings, file details): valid NSH API with native modal semantics, swipe dismissal, detents
  support if needed, and keyboard lifting.
- **Custom two-line `headerTitle`** (title + status dot/text): documented `NavPage` slot, reactive,
  matching the previous Rust header and DESIGN.md's stable two-line title requirement.
- **Custom `Menu presentation="sheet"` + `grabber`** for session actions: valid documented API;
  using the native `headerRightItems` menu is an improvement rather than a correctness fix.

## 4. Fixes applied and verification

Committed separately on `refactor/tsx-ui` (path-scoped commits; unrelated dirty files from the
simulator QA session were left untouched):

- `3d2fe77 fix(mobile): restore scanner status bar foreground and conversation safe-area padding`
  — `ScanSheet.tsx` adds `statusBar={{ foreground: "light" }}`; `ConversationScreen.tsx` uses
  reactive `keyboardFrame()` + `safeAreaInsets()` so the composer keeps the home-indicator inset
  with the keyboard down and avoids double padding with the keyboard up.
- Native iOS chrome pass:
  - `AppShell.tsx`: `headerClass` is `undefined` on iOS so UIKit's Liquid Glass bar applies
    (themed header retained on other platforms); removed `headerTitleAlign="center"` and the
    inert `<Window>` wrapper. `headerShadowVisible` is left at its default — setting it to
    `false` would make `header_appearances` return a custom `UINavigationBarAppearance` and
    defeat UIKit's glass bar (`navigation.rs:3387-3400`).
  - `ConversationHeader.tsx` / `AppShell.tsx`: `conversationHeaderItems()` supplies
    `ios={{ headerRightItems }}` with `symbol: "ellipsis.circle"`, `key: "chat-more"` and a
    native `UIMenu` of the Rust-driven session actions (SF symbols `pencil`, `pin`,
    `archivebox`, `trash`, separator + destructive delete). `AppShell.tsx` omits the
    `headerRight` slot on iOS (`platform.select({ ios: undefined, default: ... })`) because
    `navigation.rs:3249-3262` gives `headerRightItems` precedence; the custom sheet stays as
    the non-iOS / headless fallback so testIDs and sheet-based tests stay intact.
  - `AddDesktopSheet.tsx`: `Dialog presentation="pageSheet"` now wraps its content in
    `NavStack` + `NavPage` with `title`, `headerBackVisible={false}` and a native
    `systemItem: "close"` trailing button (`key: "add-desktop-cancel"`); the custom header row
    is now the `headerRight` fallback. This matches the earlier Rust `add_desktop_page`.
  - `app/lib/glass.ts`: `floatingGlass()` applies bare iOS 26+ `glassEffect: "regular"`
    (`"regular interactive"` on the composer unless reduced motion) with `backgroundColor:
    "transparent"`, `borderWidth: 0`, `boxShadow: "none"`, plus a `backdropFilter: "blur(20px)"`
    and ~0.92 tinted fill fallback on iOS < 26. Applied to the composer pill and the
    `OptionsSheet`, `AttachmentSheet`, `UsageScreen` and `VoiceLanguageSheet` popups.
    Full-screen pages and content rows stay opaque so message text keeps full contrast.
    Decision documented in `apps/mobile/DESIGN.md`.

Verification:
- `cd apps/mobile && nsh check` — passed (0 type errors; 18 pre-existing warnings).
- `cd apps/mobile && cargo test --test pairing_ui_flows --test home_ui_flows --test timeline_ui_flows --test contrast_audit` — 21 passed, 0 failed (each test binary builds `App.tsx` via `nsh build`).
- `cd apps/mobile && nsh test` — 150 passed, 0 failed, 1 skipped (`tsx_timeline_10k_messages_stays_virtualized`), including `App.test.tsx` and all four integration suites.
- iOS simulator visual QA (iPhone 18 Pro Max, iOS 27.2, light and dark appearance):
  - Conversation and Devices pages show UIKit's native navigation bar with glass back capsule,
    centered two-line/custom title and readable foreground in both appearances; no opaque
    `headerClass` tint mismatch.
  - Add desktop `pageSheet` shows the native centered "Add desktop" title and native Close `X`
    glass capsule from `ios.headerRightItems` (`systemItem: "close"`), confirming the native
    bar-button path on iOS 27.2.
  - Bottom `Sheet` popups (e.g. Voice language) render bare Liquid Glass with no double border
    or veiling fill, and legible text in light and dark.
  - The conversation More ellipsis is gated on `menuVisible` (`capabilities.manage` and online
    phase), so it could not be displayed on a cached offline/reconnecting simulator; its
    `HeaderItem` implementation is identical to the verified native Close bar item.

## 5. Prioritized recommendations / open questions

1. **iOS 26 Liquid Glass nav bar (implemented):** `headerClass` is now unset on iOS so the
   system bar supplies its own tint and glass. The system tint may differ slightly from
   `#FFFEFC` / `#232220`; visual QA in light and dark appearance should confirm readability
   before release rather than reintroducing an opaque `headerClass`.
2. **Native conversation More (implemented):** `ios.headerRightItems` + `ellipsis.circle` +
   `UIMenu` is active on iOS; the custom `Menu presentation="sheet"` remains as the
   non-iOS / headless fallback. Native `UIMenu` actions have no `testID` (UIKit `UIAction`
   identifiers are intentionally unset in `navigation.rs:1880-1892`), so UI automation on a
   real device selects menu actions by localized label.
3. **Add desktop native header (implemented):** `NavStack`/`NavPage` inside the `pageSheet`
   provides the native title and Close button; `add-desktop-cancel` is preserved both as the
   iOS bar button's `accessibilityIdentifier` (`key`) and as the fallback view's `testID`.
4. **Glass material (implemented):** floating chrome only (composer pill + bottom `Sheet`
   popups), bare glass on iOS 26+ and a near-opaque blur fallback on older iOS; documented in
   `DESIGN.md`. If on-device legibility over busy conversation backgrounds is insufficient,
   prefer adjusting the content/theme wash rather than putting an opaque fill over the glass.
5. **Remaining cleanup:** consider a `statusBar` default in `nsh.json`, and keep setting
   `statusBar` explicitly on any future dark full-screen dialog.
6. **Home header and primary icon tone (fixed):** `HomeScreen.tsx` restored the pre-migration
   `items-start` toolbar alignment (18 pt leading inset, search transition intact) and moved
   every icon on `bg-primary` from `INK_TONE` to `BUTTON_TONE` (`primary-foreground`), covering
   the Home new-session circle, empty-state action, composer send/stop, pairing progress buttons,
   Add desktop confirm and usage refresh. Covered by `home_ui_flows.rs` layout assertions in
   light/dark and `app/lib/icons.test.ts`.
