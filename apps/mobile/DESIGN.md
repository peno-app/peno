# Mobile design notes

## Logo brand palette (Option A: charcoal primary buttons, orange accents)

The mobile theme maps the Peno logo (charcoal `#312F2C`, ivory `#FFF9EF`, warm orange `#FF8001`) onto semantic tokens in `src/lib.rs`:

| Token | Light | Dark | Role |
|---|---|---|---|
| `PAPER` | `#FAF9F6` (warm paper) | `#23211E` | Page canvas |
| `PANEL` | `#FFFFFF` | `#312F2C` | Elevated cards |
| `INK` | `#312F2C` (logo charcoal) | `#FFF9EF` (logo ivory) | Primary text and navigation icons |
| `MUTED` | `#6F685F` | `#BDB6AC` | Secondary text |
| `BLUE` (accent text) | `#984909` (deep amber) | `#FF9A3D` | Text links, icon foregrounds, focus rings (≥4.5:1 on cards) |
| `BLUE_BUTTON` (action fill) | `#312F2C` (charcoal) | `#FFF9EF` (ivory) | Solid primary button fill (Option A) |
| `BUTTON_TEXT` | `#FFF9EF` (ivory) | `#312F2C` (charcoal) | Text drawn on `BLUE_BUTTON` (12.7:1 contrast) |
| `BRAND_ORANGE` | `#FF8001` | `#FF8001` | Non-text accents only: status dots, active markers, progress bars, scanner corners and scan line |
| `ACCENT_TINT` | `#FFEBD5` | `#514033` | Soft orange-tint badge/tile background (user bubble, agent monogram tile, plan badge) |
| `HERO_DARK` / `VIEWER` | `#312F2C` / `#23211E` | same | Fixed dark surfaces for the QR scanner viewfinder frame and camera contrast |

Rules:
- Never place semi-transparent `BRAND_ORANGE` under text (it turns muddy brown on charcoal). Disabled buttons on dark surfaces use `IVORY.opacity(0.13)` with `IVORY.opacity(0.85)` text (5.2:1); on light surfaces use `MUTED.opacity(0.16)` with `MUTED` text.
- The pairing screen keeps a quiet light-surface layout on `PAPER` (no duplicate logo/title block below the system `连接桌面` header) so the full-width **扫码连接 / Scan to connect** button is the single focal point. The Add-desktop sheet uses the same pairing form (`in_sheet = true`) over `PAPER`.
- Solid primary buttons may include a 7 pt `BRAND_ORANGE` dot marker next to `BUTTON_TEXT` labels.

## Secondary screens in the unified card language

All secondary screens reuse the Home visual system: `PAPER` background, white rounded `PANEL` cards (16–20 pt radii)
with a hairline `MUTED.opacity(0.12)` border, 38×38 pt `BLUE.opacity(0.10)` rounded icon tiles, compact status pills,
one primary blue action per surface and secondary tinted actions. All colors come from theme tokens and all icons
are SVG through `ui::icon`. Existing `test_id`s (`chat-send`, `chat-stop`, `chat-input`, `chat-controls`, `chat-attach`,
`chat-deny`, `chat-allow-once`, `chat-allow-always`, `chat-process`, `chat-tool`, `chat-thinking`, `desktop-*`,
`scan-*`, `usage-*`, `chat-controls-done` / `chat-sheet-done`, `chat-pick-*`) are preserved for behavior and tests.

- **Conversation page:** page background `PAPER` with a white (`PANEL`) system header bar. User bubbles become solid
  `BLUE_BUTTON` with white text (asymmetric 20 pt radii, 82% max width); assistant replies sit inside a white rounded
  20 pt card with a compact agent header row (`chat-assistant-agent`, monogram tile + agent name when known) above
  selectable `TextView` Markdown. Process groups (`chat-process`) render as a rounded 16 pt white card with a 26 pt
  tinted status tile, title + detail, trailing status text/pill and chevron; single thoughts/tools keep the compact
  disclosure row inside a soft surface (`process::disclosure` gets a subtle card style so expanded tool outputs sit
  cleanly on `PAPER`). The approval panel (`approval_panel`) uses a 1.5 pt `RED.opacity(0.26)` border, a red
  `Approval required` pill, monospace command summary in a `PAPER` code box, and a **two-tier button layout**: primary
  `允许一次` (`BLUE_BUTTON`) + outline/tinted `拒绝` (`RED.opacity(0.10)` background, `RED` label) on row 1, and a
  shorter neutral `始终允许` (`chat-allow-always`, 40 pt) full-width row 2 when supported. The composer keeps its
  floating 26 pt `PANEL` pill with circular 40–44 pt controls; the Send button keeps `BLUE_BUTTON` when enabled and
  softens with `MUTED.opacity(0.18)` when disabled.
- **My desktops page:** computer rows use a square 38×38 monitor tile (blue for online/current, `MUTED` tint for offline),
  a green `当前使用` pill when active, and a `别名` tinted pill action (`desktop-alias-*` unchanged). Notification card
  gets a status pill on the right (`已开启` green when granted, muted otherwise), an explicit `系统通知设置` row
  (plus existing open-settings action when denied), and a bottom-pinned tinted red unpair button (`chat-disconnect`
  test id and its accessibility label `Unpair current desktop` / `解除配对` kept consistent with tests).
- **Scan QR page:** keeps `ScanSheet` native modal and `scanner_view`, wrapped in a dark `VIEWER` rounded 28 pt frame
  with four white corner brackets, a blue scan line (`motion().play` linear ease-in-out, `reduce_motion` guard already
  in place) and a translucent bottom-right torch button. The guide card below uses a 36 pt blue camera icon tile and
  a full-width `BLUE.opacity(0.09)` `从相册选择二维码…` secondary button (`scan-photos` unchanged).
- **Usage detail sheet & secondary sheets:** `usage_detail_content` keeps `sheet()` with `PAPER` background and adds
  a grabber bar, header row (provider monogram/icon tile + provider title + plan/subtitle + `chat-usage-close` close
  circle or `usage-close` test id), each quota window inside its own white rounded 16 pt card with a progress bar and
  reset caption, and a full-width `BLUE_BUTTON` `刷新用量` button (`usage-refresh-detail` / keeps `usage-refresh-<id>`
  test id). `session_sheet` (controls panel) and `attachment_sheet` adopt matching white rounded cards and blue
  primary styling on `PAPER`.

### Motion inventory

| Change | Motion | Reduced motion |
|---|---|---|
| Message stream updates / tool group expand | Existing virtual `List` in-place updates (`follow_end(px(96.))`); process `Collapsible` keeps 140 ms chevron rotation and native reveal spring. | 0 ms chevron rotation, immediate content swap. |
| Approval panel appear / decision submit | In place mount above composer (`PANEL` card with red border); button press uses 120 ms opacity wash; decision sends immediately and removes panel via existing interaction signal. | Immediate mount/remove, same 120 ms opacity wash. |
| Composer send enable ↔ disable | `transition_colors()` 120 ms ease-out on `chat-send` background (`MUTED.opacity(0.18)` ↔ `BLUE_BUTTON`). | Same 120 ms non-spatial color swap. |
| Assistant card mount during streaming | Appended cell mounts with native list transition; `TextView` updates text in place without re-creating the card. | Same in-place update. |
| Desktop switch / alias saved | Row highlight (`当前使用` pill + blue monitor tile) and chevron swap in place; native `NavStack` back on Home return. | Immediate in-place swap. |
| Scanner scan line loop / torch toggle | Existing 2400 ms `TranslateY` loop continues; torch background color cross-fades 120 ms between `WHITE.opacity(0.18)` and `BLUE`. | Scan line motion disabled; torch color still changes immediately. |
| Usage sheet open/close and refresh | Native bottom `sheet()` slide-up and swipe-to-dismiss; refresh button shows loading state and `busy` without layout jump. | Native sheet transition honors reduced motion. |

## Home redesign: Connect desktop, online status card, and rich empty states

**Primary tasks:** (1) pair with a desktop by scanning a QR code or pasting a `peno://pair?` invitation;
(2) find and open a session on the connected desktop, see the live connection status, or start the first session.
Owners: `Chat` owns pairing phase, invitation draft and error, connected desktop metadata (`devices`, `transport`)
and directory snapshots; pages own only local disclosure/query signals. Touch, keyboard and screen-reader paths
share the same `button()` / `input()` controls (`chat-invite`, `chat-paste`, `chat-scan-qr`, `chat-connect`,
`chat-devices`, `chat-open-*`, `workspace-*`, `chat-new`, `chat-new-empty`). All colors come from the existing
semantic tokens (`PAPER`, `PANEL`, `INK`, `MUTED`, `BLUE`, `BLUE_BUTTON`, `GREEN`, `RED`, `WHITE`); icons are SVG via `ui::icon`.

- **Connect desktop (Offline, scan-primary hierarchy):**
  1. Full-width 56 pt `BLUE_BUTTON` **扫码连接 / Scan to connect** primary action (`chat-scan-qr` on Home,
     `add-scan-qr` in the Add-desktop sheet, icon + 17 pt `BUTTON_TEXT` label, `rounded(16)`). QR scanning from the
     desktop screen is the shortest, lowest-error path so it leads the screen.
  2. A quiet `MUTED` hairline divider labeled `或粘贴邀请链接 / or paste an invitation` separates primary and fallback paths.
  3. One clean 20 pt `PANEL` invitation card (`MUTED.opacity(0.13)` border, 16 pt horizontal padding, 14 pt bottom):
     a 44 pt header row with `会话邀请` on the left, the live green validity label (`链接有效 / Link valid`, 13 pt `GREEN`
     icon + text with `LiveRegion::Polite`) and the inline `粘贴 / Paste` text button (`chat-paste` / `add-paste`, `BLUE`
     icon + label on a transparent background, 44 pt height) on the right. The 52 pt input sits directly on the card's
     14 pt `PAPER` inset field (concentric with 20 pt outer radius), showing only the input and the 44 pt clear button
     (`chat-clear` / `add-clear`). Below it a single 12 pt helper line shows `在电脑「设置 → 手机联测」中点击「生成会话邀请」`
     when empty and `已识别加密邀请，点击连接后核对两端验证码` once `peno://pair` parses. The card border turns `RED.opacity(0.55)` on error.
  4. Full-width 52 pt `chat-connect` (`add-connect` in the sheet): softens to `MUTED.opacity(0.10)` fill with `MUTED`
     text (4.58:1 light / 6.55:1 dark contrast) while no valid link is present, and fills with `BLUE_BUTTON` + `BUTTON_TEXT`
     once valid. It stays pressable when empty so `connect()` / `connect_add()` inline validation still fires.
  5. Below Connect: a compact 56 pt single-row My desktops entry (`chat-devices`: 32 pt monitor tile + `我的电脑` + `已保存 N 台` + chevron),
     only when saved desktops exist; a collapsed-by-default `Collapsible` guide disclosure (`chat-guide-toggle`) with
     the three numbered steps for first-time users who need detail; and the centered `ui::trust_note`
     (`Noise 端到端加密 · 首次连接需核对验证码`). The 3-step card is no longer shown permanently, and the logo/title block is removed.
  6. **Pairing progress / `Phase::Verify`:** a single 20 pt `PANEL` card with a 20 pt centered title (`核对验证码`),
     14 pt `MUTED` instruction, an inset 16 pt `PAPER` code box (`chat-code`, 32 pt monospace bold, `LiveRegion`-free stable text)
     with a short `仅在两端验证码完全一致时确认` caption, a full-width 52 pt `BLUE_BUTTON` confirm button
     (`chat-confirm`, label `验证码一致，连接`, accessibility label `验证码一致，确认连接`) and a bottom inline link
     (`chat-cancel`, label `验证码不一致` during `Verify`, `取消` otherwise).
- **Online status card & full workspace cards:** at the top of the shared scroll view, a white rounded 16 pt status
  card (`chat-online-status`) shows a 38 pt blue-tinted monitor tile, the active computer's label, a green dot +
  `在线 · 官方` / `在线 · 自定义` / `在线 · 局域网直连` (from the active pairing's invitation relay URL), and a blue `切换 ›` trailing cue
  that opens My desktops. Keeping it in the shared scroll container leaves `chat-sessions` viewport bounds identical
  in browse and search modes. A `工作区` section header with `N 个项目 · M 个会话` leads the list. Each workspace is a
  **full rounded 20 pt `PANEL` card** on the `PAPER` page background (14 pt horizontal inset shared with search,
  14 pt bottom gap, 0.12 `MUTED` hairline border): a 34 pt blue folder-tile header (`34pt` folder block, 15 pt semibold
  name, count, rotating chevron) on top, a hairline divider, and its session rows directly inside the card.
  Each session row has a **34×34 pt rounded 10 leading agent icon tile** (or a blue monogram tile when no agent SVG is
  provided), a status dot + 15 pt title + 12 pt right-aligned age on line 1, and line 2 with compact status pills
  (agent unavailable, running, approval, loading, and blue pinned) followed by the truncated preview. Accessibility labels keep
  the full spoken status (`session_access`). `chat-new` uses a tinted `BLUE.opacity(0.10)` circular button.
- **Empty states:** (a) connected but no workspaces yet: a centered card with a folder/connection illustration,
  `还没有工作区 / No workspaces yet`, guidance to open a folder on the desktop, and `Open my computers` switch link;
  (b) a workspace has no sessions: the empty block inside the group shows an illustration, `还没有会话`, a primary
  `新建会话` button (`chat-new-empty`, mirrors header `chat-new` including multi-agent menu and pending/disabled state,
  only when not searching) and a short capability tip. Search with no matches keeps the compact text-only empty block.
  The compact text-only variant is also used for collapsed small-group fallbacks.

### Motion inventory

| Change | Motion | Reduced motion |
|---|---|---|
| Pairing scan button / paste form / guide appear on Offline entry | Native page state; no custom entry choreography. Existing `NavStack` transition only. | Same immediate appearance. |
| Input focus (`chat-invite`) | Input row border color transitions to `BLUE` over 120 ms ease-out via `transition_colors()` + `focus_within`; invalid input border uses `RED.opacity(0.65)`. | Same 120 ms color swap. |
| Pairing guide disclosure (`chat-guide-toggle`) | `Collapsible` native reveal (`reveal(true)`) toggled by pressing the 44 pt row; chevron swaps right/down in place; `expanded` state exposed to screen readers. | Native reduced-motion reveal. |
| Pairing Verify card (`Phase::Verify`) | In place mount on `PAPER`; pressing `chat-confirm` sets `Phase::Waiting` and swaps card content in place without entry bounce. | Same immediate in-place swap. |
| Invitation validity hint / clear badge toggle | Mounted/unmounted in place via `when` (`LiveRegion::Polite` on the validity label so VoiceOver announces validity); no layout bounce on surrounding fields. | Same immediate swap. |
| Primary Connect press / state change | 120 ms color/opacity feedback (`active: opacity 0.82`); fill cross-fades between softened and full `BLUE_BUTTON` over 120 ms. | Same 120 ms non-spatial swap. |
| Online status card appear (Offline → Online) | In place mount on `PAPER` background; green status dot and subtitle update in place via signals without row reflow. | Immediate update. |
| Workspace card header press | 120 ms ease-out `BLUE.opacity(0.08)` hover / `0.14` active wash; chevron rotates 0° → 90° over 140 ms ease-out; `Collapsible` native reveal. | 0 ms rotation and instant reveal. |
| Session row press | 120 ms ease-out `BLUE.opacity(0.06)` hover / `0.14` active wash; status badge text updates in place (color + text, never color alone). | Same 120 ms wash, instant text update. |
| Empty-state `新建会话` press / agent menu | 120 ms press wash; multi-agent choice uses the existing `MenuPresentation::Sheet` native slide-up. | Native sheet transition honors reduced motion. |

## QR code pairing (in-app scan and URL scheme)

**Primary task:** scan the desktop's **session invitation QR code** (Settings → Mobile test) into a pairing flow — by pointing the phone's camera at it inside Peno, or by scanning from a QR screenshot in Photos. Label copy: EN `Scan session invitation QR code`, ZH `扫描会话邀请二维码` (never says "添加电脑"). The desktop QR payload stays `peno://pair?v=2&…`; no new URL format or QR payload is introduced.

- **Two ways to scan:**
  - **In-app scanner** (`ScanSheet` in `src/scan.rs`): launched by the full-width **扫码连接 / Scan to connect** primary button (`chat-scan-qr` on Home, `add-scan-qr` in the Add-desktop sheet) above the paste divider. Its accessible label is `扫码连接电脑 / Scan QR code to connect`. The invitation card itself keeps only the 52 pt input, the 44 pt clear badge (`chat-clear` / `add-clear`) when non-empty, and the 44 pt inline Paste button (`chat-paste` / `add-paste`) in the card's label row. The input's `max_length` is 2048 so full invitations with direct endpoints never truncate. Uses `nsh-scanner` (`ScannerView` / `ScanArea`; AVFoundation on iOS, Camera2 on Android; QR-only decoding, tap-to-focus, torch). NSH core and `nsh-extra` have no barcode scanner component (`nsh-extra/camera` is only a photo-capture `UIImagePickerController` / `ACTION_IMAGE_CAPTURE` flow), so `nsh-scanner` is the live camera provider.
  - **External scanners** (iOS Camera, Android Camera, WeChat, etc.): `nsh.json` keeps `"schemes": ["peno"]` so the QR encodes `peno://pair?v=2…` directly and the OS opens Peno via `CFBundleURLTypes` on iOS / `ACTION_VIEW` intent filter on Android. `Model::listen` (`lib.rs`) receives `next_url_scheme_open()`, ignores non-invite links, closes any open scan sheet and Add sheet, and runs `Chat::accept_invitation`. If another desktop is already connected, `offer_pairing` asks for confirmation first; otherwise pairing goes straight into connection and SAS verification.
- **Simulator and photo-library fallback:** the simulator has no camera (`ERR_FEATURE_UNAVAILABLE_ON_PLATFORM`). The viewfinder stays framed on the `VIEWER` token background and the guide card explains that a QR screenshot can be imported with **从相册选择二维码…** (`Import QR from Photos…`). Photo import uses `pick_images` (1800 px cap, high JPEG quality) and decodes offline with `nsh_scanner::Decoder` (`Effort::Thorough`) on a blocking worker.
- **Validation and accessibility:** scanned or picked strings are parsed by `peno_link::Invite::parse`. Only valid `peno://pair` URLs start pairing. Invalid `peno://` URLs and non-Peno QR codes never connect — the guide card shows a localized message for 3 s, `announce_for_accessibility` speaks it immediately to VoiceOver/TalkBack, and a per-string cooldown prevents repeated hits from a QR held in view. Camera permission denial offers **打开系统设置** (`open_app_settings`) alongside the Photos import button.
- **State ownership:** `ScanSheet` owns UI state (`open`, `target`, camera `status`, `torch`, `has_torch`, `picking`, `notice`, cooldown). `Chat` owns pairing; success calls `accept_invitation` (Home) or `connect_scanned_add` (fills `add_invitation` and runs `connect_add` in the Add-desktop modal). The scanner dialog is mounted once at `App` root (`chat.scan_overlay()`), above both Home and the Add-desktop modal.

### Motion inventory

| Change | Motion | Reduced motion |
|---|---|---|
| Scanner sheet open / close | Native `dialog()` `FullScreen` slide (`ModalAnimation::Slide`), swipe-to-dismiss, system `HeaderSystemItem::Close` bar button (`header_left_system_item`, UIKit's native close item with no custom background fill, backed by a borderless `close_icon_button` target for `id:scan-cancel` and other platforms) or Escape (`close_on_escape`); internal `NavStack` keeps system header/back layout. | `ModalAnimation::None`, immediate open/dismiss. |
| Inline Paste button (`paste_inline_button`) / primary Scan button (`chat-scan-qr`) | Paste: transparent `rounded(10)` 44 pt button with `BLUE` 14 pt semibold label + 15 pt clipboard icon, 120 ms `BLUE.opacity(0.08)` hover / `0.14` press wash and `BLUE` focus ring. Primary Scan: 56 pt `BLUE_BUTTON` `rounded(16)` with `BUTTON_TEXT` QR icon + label and 120 ms `active: opacity 0.82`. | Same 120 ms non-spatial color/opacity swap. |
| Invitation clear badge (`field_clear_button`) | Mounted/unmounted by `when` as the input becomes non-empty/empty; 44×44 pt hit target with a 22 pt `MUTED.opacity(0.14)` circular badge that deepens to `0.22` hover / `0.30` press over 120 ms ease-out and a `BLUE` focus ring. Clears text and inline error in place. | Same 120 ms color swap. |
| Viewfinder brackets, line, torch visibility | Static geometry in place (no entry bounce); scan line uses `motion().play(MotionSpec)` with `TranslateY` 8 → 224 pt, 2400 ms ease-in-out, alternate direction, looping. Paused/reset while an invalid-QR notice is shown. | Scan line motion is stopped and reset (`reduce_motion()` guard). |
| Torch / Photos / Settings / Cancel press | `transition_colors()` 120 ms ease-out wash (`BLUE` opacity or `WHITE.opacity(0.18)`); buttons press-scale to `0.97` (torch icon `0.95`); keyboard focus shows a 2 pt `BLUE` (`WHITE` on viewfinder) outline. | 120 ms state change is instant enough and non-spatial; scale press feedback stays small, or disabled on reduce-motion surfaces. |
| Torch on ↔ off | Background tint swaps between `WHITE.opacity(0.18)` and `BLUE` (`120 ms`), `selected` and `aria-pressed` state exposed to screen readers. | Same 120 ms color change, no motion path. |
| Invalid QR notice appear / clear | Status title/body text swaps in place on the guide card (`LiveRegion::Polite` + `announce_for_accessibility`); 3 s timer clears the message and restarts the scan line. No modal or view swap. | Same immediate text swap. |
| Picking from Photos | Primary button label swaps to `正在识别图片…` (`Reading image…`), becomes `disabled` and `busy`, dims to `0.5` opacity; re-enables when the picker/decoding finishes or is cancelled. | Same immediate label/opacity change. |
| Valid scan accepted | `open` becomes `false`; native modal dismisses into the pairing form or SAS screen (existing native navigation transition). | Immediate dismiss. |

## Home session list

**Primary task:** find and reopen a session in the current workspace. The desktop owns the ordered snapshots, eligible agents and default. The phone owns search, focus and navigation. Use the system navigation bar for Search and New session, and a single full-width list with a compact workspace disclosure. Keep the pairing page separate. Use the same named actions for touch, keyboard and screen readers.

### Motion inventory

- Browsing shows the inline system title and trailing actions. Searching replaces the title with the native input in the same navigation bar, next to Cancel. The list keeps its viewport and scroll owner. Scrolling, releasing a drag, opening a workspace, desktop or session, and navigating back follow the platform, including its reduced-motion settings. No custom swipe or moving selection.
- The system owns header button presses and the iOS agent menu. One available agent starts directly; multiple agents offer creation commands. The alternative toolbar uses 48 pt controls and an NSH menu sheet. Buttons and rows use a 120 ms ease-out hover/press wash and visible keyboard focus, immediate with reduced motion. Pending requests disable creation; no simulated progress.
- Search replaces the title and browsing actions in one row. Use a 180 ms ease-out fade for the field, skipped with reduced motion. A quiet rounded search surface and caret indicate editing; reserve a focus outline for keyboard navigation. Show the clear button only for a non-empty query; clearing keeps focus. Cancel, Escape and Android back clear the filter and restore browsing. The keyboard follows system motion.
- Each workspace has a full-width disclosure header, folder mark, name and trailing chevron. Show counts for all groups, including collapsed and empty ones, when the complete directory arrives. Never show a per-folder loading state on expansion. Search shows the selected workspace’s results even if folded, and Cancel restores the fold. My desktops is the leading navigation action.
- Filter, session status, age, pin, empty, loading, error and unavailable-agent messages update in place, without moving or animating recycled cells. No sound.

Each session is one full-width button. A status dot leads the title. The second line starts at the title edge and previews the latest user or assistant message on one line, with agent availability, activity and pin labels when relevant. Previews arrive and change in place without animation, including with reduced motion. If the host omits a preview, use the last known message for that session revision or a muted unavailable label. Align the desktop's optional monochrome mark and the compact activity time to the trailing edge of their respective lines. The list draws one static hairline between adjacent rows, inset to the title and time edges. Keep it out of the focus order and omit disclosure arrows. The title can use two lines at larger text sizes. The accessible name includes the agent once, the preview, the full status and the spoken relative time.

- New snapshots, search results and minute ticks update the dot, labels, mark and time in place, without animating recycled cells. Missing marks and times leave their positions empty. Reduced motion uses the same immediate updates.
- Center each available agent mark on the desktop's compact 24 pt rounded tile, using the same muted background and foreground. The dot and tile follow the phone's appearance without animation or additional focus stops. The row keeps its existing press wash, keyboard focus outline and native navigation.

### Workspace groups

Use independent disclosures in one scrolling list in desktop order. At startup or pairing, open the selected workspace and those expanded on desktop. `Chat` keeps disclosure choices and session pages by workspace ID outside recycled cells. Tap or press Enter / Space to toggle only that group, even during a load. Search and New session still target the selected workspace. Opening a session in another group selects its workspace first.

- Headers use the row’s 120 ms hover/press wash and keyboard ring. The disclosure chevron turns 90 degrees over 140 ms ease-out and the native `Collapsible` reveals the rows. Both are immediate with reduced motion.
- Publish all workspace rows and counts together, keeping the previous snapshot visible during refresh. Expand and fold locally without a network request. Errors, folder marks and counts change in place. Do not animate refreshes or recycled rows. The session list uses the parent viewport; there is no nested scrolling.
- My desktops, session navigation and scroll release use platform transitions including system reduced motion. No custom gestures or sound.

## My desktops and desktop alias

**Primary task:** recognize, switch and label the paired computers this phone connects to. Aliases live in the phone's `Devices` store (`devices_v2` entries, `#[serde(default)] alias`), never on the relay or desktop. Workspace names are synced metadata for context; a non-empty alias is the primary label on Home and in My desktops.

- My desktops uses iOS grouped surfaces on `PAPER`: a Paired computers card (monitor badge, name, workspace subtitle when aliased, status dot + connection type (`官方` / `自定义` / `局域网直连` from the pairing's relay URL) and connection status (`已连接` / `正在重连…` / `未连接`), with no extra `中继` transport suffix and the relay URL itself hidden, trailing check or chevron cue, and a 44 pt Set alias pill), a Paired card footer row for Add desktop, and an Approval notifications card with icon, permission and push detail plus Open system settings row. Those groups scroll above a **pinned bottom footer**: a hairline, the Unpair current desktop destructive button and a muted footnote explaining only local pairing and drafts are removed (bottom safe area respected), so Unpair stays reachable without scrolling when many computers are paired.
- Tapping an active row returns Home; tapping another row switches to it. Add desktop **presents a native modal sheet** (`dialog()` with `ModalPresentation::PageSheet` on iOS, `FullScreen` elsewhere, over `PAPER`) with its own `NavStack` and an Add desktop page with system title and leading Cancel (`HeaderSystemItem::Cancel`). It never pops My desktops or disconnects the active desktop. The Add page reuses the scan-primary pairing form (`add-scan-qr` primary Scan button, `peno://pair?…` invitation card with `add-paste` inline button and clear badge, `add-connect` button; no My desktops row or guide disclosure; the relay address is read internally from the invitation and never shown) with its own `add_phase` / `add_invitation` / `add_error` / `add_cancel` signals. Cancelling, Android back or swiping down dismisses the sheet and cancels only an in-flight Add pairing attempt; success switches `Devices.active` to the new computer and dismisses the sheet, while errors show inline inside the sheet. External `peno://pair` links close an open Add sheet first and run the normal invitation flow.
- Set alias opens the native `alert_dialog` with input (`select_text_on_focus`, non-required so blank clears the alias) and persists immediately.
- When the active desktop has an alias and Home is online and not searching, the Home navigation title becomes a tappable alias + monitor + chevron title view that opens My desktops; `header_back_title` stays "Sessions" / "会话". Without an alias the default `Sessions` title is unchanged.

### Motion inventory

| Change | Motion | Reduced motion |
|---|---|---|
| Row press / alias pill / unpair press | 120 ms ease-out color/opacity wash (`BLUE` or `RED` tint); chevron and check swap in place. | Immediate state change. |
| Alias saved or cleared | Name, subtitle and Home title binding update in place; rows stay keyed by desktop `id`. | Same immediate update. |
| Switch desktop / open My desktops | Native navigation stack transition and platform scroll physics. | System reduced-motion transition. |
| Add desktop open / close | Native iOS `PageSheet` slide-up / slide-down and swipe-to-dismiss (`close_on_swipe`); `FullScreen` slide-up on non-iOS. Sheet covers My desktops without popping it. | System reduced-motion sheet presentation. |
| Pairing phase / validation error in Add sheet | Form and SAS code blocks swap in place inside the sheet's scroll view; no extra motion on labels. | Same immediate update. |
| Alias dialog | Native `alert_dialog` presentation, keyboard and dismissal. | System dialog motion. |

## Conversation waiting and composer controls

**Primary task:** make turn startup visible without depending on provider thinking events, and keep the composer controls aligned.

| Change | Motion | Reduced motion |
|---|---|---|
| Composer control press | Existing opacity feedback; no size or position change. | Same immediate feedback. |
| Send accepted locally | Show a compact “Sending…” status as soon as the command is queued to the link. | Show immediately; the status remains readable. |
| Conversation opens before history arrives (`Status::Loading` or empty title, no messages) | Show a centered `BLUE` 22 pt Lucide-style loader spinning on `MotionPreset::Spin` (1000 ms linear loop), a 14 pt `MUTED` label, and three placeholder bubbles (one leading, two trailing, `MUTED` tint) whose inner bars pulse opacity 0.45 → 1 → 0.45 over 1200 ms ease-in-out staggered by 120 ms. Exposed as `role: Status` with `busy: true` and `LiveRegion::Polite`. When history arrives, the loading branch unmounts and real messages replace it without an exit bounce. | Spinner and bar pulse stay still (`reduce_motion()` guard skips motion); label, skeleton bars and busy status remain visible. |
| Older messages page loads at timeline top | 14 pt spinning loader inline beside `Loading earlier messages…`, same polite busy status semantics; removes in place when the page arrives. | Loader holds still; text and busy state remain. |
| Agent is working without an active streamed message or tool | Show “Working…” with a 1-second native spin indicator. | Keep the status and hold the indicator still. |
| Streamed assistant, thinking or running tool becomes visible | Let the active timeline item carry progress; remove the generic waiting row. | Same state, without the spin. |
| Turn ends or approval is requested | Remove the waiting row; the approval panel communicates the next action. | Same immediate state change. |
| Composer actions | Controls stay 44 × 44 pt so settings, attachment and send/stop share one touch target. | Same geometry. |
| Voice input start / active / finish / cancel | When the draft is empty (and Stop is not shown), the trailing 44×44 slot shows a mic (`chat-voice-start`) instead of a disabled Send; non-empty drafts can also start voice from the `+` sheet (`chat-voice-sheet`). While recording, the editable multiline `chat-input` stays mounted (grows up to 140 pt then scrolls internally, never capped at 2 lines) with a 5-bar brand-orange waveform status row above it (920 ms `ScaleY` loops, 115 ms phase stagger, UI-thread `bind_motion`); capsule border cross-fades to `BRAND_ORANGE.opacity(0.55)` over 180 ms; `chat-voice-finish` shows a soft orange ripple halo (1800 ms `Scale`/`Opacity` loop) and `scale(0.95)` press feedback. Manual edits commit prior speech so further interim results never overwrite them. | All loops stopped (`reduce_motion()` skips `play`), bars rest still at brand orange; orange halo and color state still convey recording; press scale disabled. |
| Session permissions | Keep the composer mounted across mode changes. Above it, update a concise, politely announced warning in place for automatic actions or agents without approvals. Ask needs no warning. Only an unavailable agent replaces the composer with recovery guidance. | Same immediate updates. |
| Enable Full access | Confirm the consequences in a native alert before requesting the change. Cancelling leaves the session and draft intact. | System dialog motion. |
| Keyboard visibility | The composer rides above the keyboard without adding the home-indicator inset; with the keyboard hidden it keeps a 10 pt bottom margin above the safe area. Sending dismisses the keyboard and never refocuses the input or toggles its editability. | Same layout, using the keyboard's system transition. |

The waiting row follows local send state and the session’s running state. It must not depend on a `Thinking` message, which some providers omit.

## Conversation process rows

**Primary task:** scan what ran, then inspect a thought or tool result without losing the reply. The conversation owns group choices separately from step details, keyed by message identity. Touch, keyboard and assistive technology use the same full-width disclosure buttons with named, expanded states.

- Press and pointer hover use the 120 ms ease-out wash, immediate with reduced motion. Keyboard focus outlines the row.
- Groups and step details use the native Collapsible reveal. The chevron turns 90 degrees over 140 ms ease-out. Both changes are immediate with reduced motion.
- Keep step headers to one line. In the expanded card, wrap selectable output and the original action text at the available width. Preserve embedded line breaks and spaces without animating individual lines.
- Live groups open, settled groups fold, and a waiting approval forces the group open. A manually folded live group previews its two latest steps. Counts, status glyphs and streamed text update in place without entry animations.
- Running tools and groups use the native spin; thinking uses the desktop 1.1 s three-dot opacity wave, staggered by 160 ms. With reduced motion the indicators stay still. The status text remains visible in either case.

## Conversation composer: slash commands and skills

**Primary task:** choose a local command, agent command or skill in the active session. **Owner:** the desktop owns discovery, command semantics and each agent's invocation token; mobile owns the input draft, picker visibility, query, focus and selection.

| Change | Motion | Reduced motion |
|---|---|---|
| Typing and filtering | The native multiline input owns text, caret, composition, and scrolling. Filter rows in place; do not animate each query update. | No row motion. |
| Picker opens | The suggestions surface enters with a 4 pt rise and fade over 180 ms, ease-out. | Show immediately. |
| Arrow or pointer changes the highlighted option | NSH `Command` moves its existing listbox selection; show one subdued accent wash and a 120 ms color transition. | Same selection and wash, without transition. |
| Choosing an option | Replace the active slash word and keep focus on the input; the picker closes as the user completes the command. | Same immediate edit and dismissal. |
| Closing with Escape or the close button | Dismiss the suggestions and keep the draft. The button uses a 120 ms color transition on hover and press. | Dismiss and update button feedback immediately. |
| Loading and no matches | Keep the same surface and rows' scroll owner; show concise inline text. Do not animate status swaps. | No motion. |

Touch and screen readers use NSH `Command` options with desktop-provided descriptions and `Local`, `Agent`, `Skills` group headings. The close button has an accessible name. Up and Down change the highlighted option, Return or Tab completes it, and Escape closes it. On the phone, Return adds a line break when no option matches. Selecting a command or skill never sends the draft; the existing Send button commits it.

## Subscription usage (subtle inline chips on Home + detail sheet)

**Primary task:** sessions come first. Usage is a low-frequency, secondary signal that should stay glanceable without competing with the workspace/session list. **Owner:** the daemon owns `ProviderQuota` snapshots, background refresh and `capabilities.quotas`. The phone owns only which provider's detail sheet is open (`usage_sheet: Signal<Option<String>>`) and which refresh was requested. Credentials never leave the desktop.

### Placement and visual weight

- Directly below the navigation bar and above the session list, as a **single compact horizontal strip (~48–52 pt tall total)** — roughly the height of one session row — with no large card grid.
- Strip layout: a quiet `用量 / Usage` label (12 pt, `MUTED`) on the leading edge (or inline refresh-all icon), followed by a horizontal `Scroll` of compact pill chips (`rounded_full`, 34 pt visual height inside a 48 pt touch target, 8 pt horizontal padding). The trailing edge of the last visible chip can clip naturally to hint horizontal scrolling.
- Each chip carries only: 16 pt provider icon (or first-letter fallback), provider short name (`Claude`, `Codex`, `Qoder`...), and one compact primary metric: the **most constrained window** (highest `used_percent`, e.g. `92%`) with a small 6 pt dot colored by tone (normal `BLUE`, >=70% `AMBER`, >=90% `RED`) or a mini bar. Showing the peak window means the chip warns you if *any* window is tight, without printing every window. Loading shows a subtle shimmer-free dot/skeleton chip; error shows a small warning dot and `!` tooltip-free text in the detail sheet. A refresh never spins indefinitely: the daemon bounds a batch to 20 s and the client clears lingering `Loading` cards to a `Timeout` error (with retry) after 22 s without an update.
- Tapping a chip opens an NSH `sheet()` bottom sheet for that provider with the full card details: icon, full provider name, plan badge, updated time, per-provider refresh button, all reported windows with percentage + progress bars + reset countdowns (or balance amounts), and error/retry state. The sheet dismisses by swipe, backdrop tap, Android back or close button (`close_on_swipe(true)`). Usage never pushes a navigation page and never alters session list or conversation state.

### Motion inventory

| Change | Motion | Reduced motion |
|---|---|---|
| Horizontal swipe of the chip strip | Native horizontal `Scroll` drag/deceleration physics; orthogonal to the vertical session list. | System scroll physics. |
| Chip tap / refresh-all press | 120 ms (`instant`) ease-out press opacity/wash feedback. | Immediate press feedback. |
| Detail sheet open / close | Native NSH `sheet` bottom-sheet presentation, swipe-to-dismiss and system reduced-motion behavior. | System sheet motion. |
| Chip percentage / dot updates (background or refresh) | Text and dot color update in place; chips are keyed by provider id so horizontal positions never jump. | Same immediate update. |
| Chip strip appears on first quota arrival | Strip mounts in place above the list without animating individual chips; the session list keeps its scroll position. | Immediate mount. |
