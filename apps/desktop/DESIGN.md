# Peno Desktop Design System

Peno desktop pairs a charcoal navigation rail with a warm paper conversation surface.
The reference mockups live in `docs/ui-mockups/desktop/` (`01`–`34`, SVG + PNG).

## Visual language

- **Charcoal rail (`rail-*`)**: charcoal background `#312F2C` in light mode and `#22211F` in
  dark mode, ivory foregrounds (`rail_foreground`), warm-brown selected session
  (`rail-selected`), and a `#413E39` search field. The rail reads only `rail-*` tokens
  (`theme::rail_bg()`, `theme::rail_foreground()`, `theme::rail_muted()`), never
  `theme().sidebar*` or `theme().muted_foreground` (those are calibrated for light surfaces).
  `theme().sidebar` stays a light/dark surface for modal sidebars such as Settings.
- **Paper conversation surface**: warm paper background `#FAF9F6` (dark `#2A2826`), white
  cards (`#FFFFFF` / dark `#34312E`), hairline warm borders (`#E6E2DB` / dark `#45413D`).
- **Primary action (`primary`)**: Logo charcoal fill (`#312F2C` light / `#FFF9EF` ivory dark) with
  ivory text (`#FFF9EF` light / `#312F2C` dark) — matches the Logo and mobile `BLUE_BUTTON`
  convention. Used by primary buttons, the send button, and approval "Allow once".
- **Brand orange (`brand-accent` / `accent-ink`)**: pure logo orange `#FF8001` is reserved for
  small non-text accents (status dots, progress rings/tracks, switch tracks, spinners, focus
  ticks). Small text, links and check marks on light surfaces use `accent_ink` (`#94470B` light /
  `#FFAD66` dark); focus borders use `accent_line` (`#C56719` light / `#FF9639` dark).
  Built-in token keys are always kebab-case (`sidebar-foreground`, `primary-foreground`,
  `muted-foreground`) when calling `Tokens::set_color` / `Theme::set_color`.
- **Semantic status**: `success` / `success-bg` (completed state pill, tool checks),
  `warning` / `warning-bg` (awaiting approval), `danger-bg` / `danger-ink` (Deny button).
- **Tokens**: defined once in `apps/desktop/src/ui/theme.rs` via `brand_tokens()` and
  `tokens_source()`. `#[native_module]` registers them with `Registry::tokens_from`, the
  standalone binary passes them with `Root::tokens`, and `App` has an idempotent
  `ensure_installed` effect for headless tests whose `ui_sets` list is empty.

## Controls

App-owned controls live in `src/ui/controls.rs` and `src/ui/controls/`:

- `Button` tones: `Primary`, `Secondary`, `Outline`, `Danger` (soft red fill + red ink),
  `Ghost`.
- `IconButton` tones: `Default`, `Sidebar` (uses `rail-muted` icons and `rail-surface`
  selection), `OnMedia`, `Primary`.
- `RowButton` with `RowTone::Sidebar` uses `rail-selected` / `rail-selected-hover` fills
  and `rail-hover` resting hover fills.

## Layout conventions

- Session header: 60 pt tall, breadcrumb (`workspace › title`), status pill (`Idle · cost`,
  `Working…`, `Waiting for approval` labels unchanged for daemon/e2e contracts), and a
  session actions menu (`header-session-*` test ids; sidebar `session-more-*` ids are
  untouched).
- Timeline and composer share a centered content column (`90%` width, max `940 pt`).
  Consecutive thinking/tool runs render as bordered rounded-14 cards
  (`process-group-{key}` accessible name and `Processed N steps` text preserved)
  from the first item: a lone step's header shows that step's summary and toggles
  its detail body directly; two or more steps show the group summary header.
  Group bodies open only on reader click or pending approval; while a multi-step
  group belongs to the trailing running turn it keeps its `Working` header/spinner
  and a read-only last-two-step summary preview (thought snippet or tool action,
  without chevrons or nested disclosures) above the body, bridging gaps between
  finished items and settling once when reply prose or the turn end arrives.
- Composer input card: rounded-18, `input` border that turns `accent-line` on focus,
  `composer-add` as a 32×32 muted tile, quiet permission and model/effort triggers, and
  a 34×34 orange arrow-up `composer-send`. A 34×34 microphone button (`composer-voice`)
  sits between the model/effort trigger and send button for local voice dictation; while
  recording it is `selected` and a warm-tinted `Listening…` pill appears beside it
  (Escape cancels and restores the pre-recording draft). Status strip sits below the card with
  workspace, branch, speed and context ring separated by hairlines.

## Motion inventory

| State change | Tool | Tokens / duration |
|---|---|---|
| Session row hover / selection | `RowButton` `transition_colors()` | 120 ms color crossfade (`rail-hover` / `rail-selected`) |
| Sidebar chevron fold/unfold | `folder_chevron` `animated_value().timing()` | 140 ms `EaseOut` rotation; instant with `reduce_motion()` |
| Process card expand / collapse (manual click or approval) | `collapsible().reveal(true)` | Built-in NSH reveal animation; `disclosure_chevron` rotates 140 ms `EaseOut` |
| Process live preview / `Working` summary appear & settle | Immediate semantic swap | No height motion on automatic preview/label transitions (avoids mid-turn height jumps); `reduce_motion()` unaffected |
| Header state pill change | reactive `bg` / `text_color` bindings | Immediate semantic swap (no motion needed for status identity) |
| Input card focus border | `.focus_within()` border color | Immediate 1 pt `accent-line` border |
| Voice dictation start / listening / finish / cancel | `composer-voice` swaps from neutral 34×34 icon button to solid `brand-accent` circular stop/confirm button (white check glyph); borderless inline status beside it: 5 brand-orange waveform bars (`ScaleY` 900 ms loops, 120 ms staggered phase offsets) + `Listening… Esc to cancel` muted label; brand input-card border warms to `brand-accent` opacity 0.45 with 180 ms color transition; `composer-voice` press scales 0.95 (`instant`/`fast` ease-out) | All `bind_motion` loops call `reset()` (bars rest at full height, status label steady, orange button and label still convey recording state); press scale disabled |
| Reply footer (Copy, stats) reveal | `group_hover` / `group_focus_within` opacity + `transition_opacity` | 150 ms; instant when `reduce_motion()` |
| Model option row hover / selection | `OptionRow` `transition_colors()` | 120 ms color crossfade; selected uses `accent` fill and check mark |
| Model thinking flyout hover open / close | `hover_card()` native popup | 140 ms rest delay (30 ms when moving between model rows), 280 ms close grace while pointer stays on the row or flyout; Escape or outside press closes at once; no transform animation, so reduced motion needs no override |
| Thinking trailing affordance hover / focus | `transition_colors()` | 120 ms `foreground` 6% wash; chevron is a static SVG icon |
| Thinking option selection | `OptionRow` selected bindings + picker close | Immediate semantic swap (accent fill, check mark), then popup closes; no motion needed |
| Thinking menu loading / unavailable state | `dynamic` reactive swap | Immediate content swap while a lazy model probe resolves; no layout animation |
