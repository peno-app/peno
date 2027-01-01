# Peno Desktop Design System

Peno V2 pairs a 76 pt charcoal destination rail with a resizable session directory
(244 pt preferred) and a near-white or graphite conversation surface. Reference:
`docs/ui-mockups_v2/desktop/` (local only). Use live session data, never sample content.

## V2 interaction and motion inventory

- Navigate Sessions, Schedule, Bots, Usage and Remote on the rail. Remote replaces the
  directory and pane in place with a scrollable connection page; keep pairing alive
  across navigation. Only Settings opens a secondary window. Selected destinations use a distinct
  surface and signal dot. Pointer washes take 120 ms (instant with reduced motion);
  selections update in place. Focus outlines are immediate. Tab reaches the named
  controls, Enter/Space activates and Escape dismisses overlays.
- On Windows, keep the system frame and caption buttons on both windows. Reserve their
  space using the live title-bar insets. Settings uses the system close button or Escape;
  the platform handles window motion and button feedback without an app transition.
- Bots replaces the project directory with its own search, create action and Home
  chat rows. Switch directories and empty states in place without moving the rail;
  retain each directory's query and return to the previous chat when available.
  Bot rows use the same selection and hover feedback as session rows.
- Schedule and Usage replace the directory title, search and rows in place with tasks
  and reporting providers. Keep one query per directory. `RowButton` selection uses
  the same 120 ms wash (instant with reduced motion); selecting a row narrows the
  existing pane immediately, and All restores the overview. During account discovery, spin
  the refresh icon (static with reduced motion) without placeholder providers. Show only
  daemon-reported accounts. Keep readings in place on refresh and show errors beside them.
- Directory resize follows the pointer. Hiding the directory preserves query, selection
  and scroll; the rail, search shortcut and session destination restore access. The rail
  logo is decorative, with no hover, press or keyboard focus.
  Searching expands matches locally and updates the result count in place; clearing
  the query restores saved folds. Disclosure motion uses the same 140 ms chevron.
- The session header, menu bar and directory open one centered rename dialog by target ID,
  even for a hidden row. Use the native modal fade, immediate with reduced motion. Focus
  and select the field on open; Enter saves, Escape cancels. Blank session titles disable
  Rename; blank workspace names restore the folder name.
- Menus, model/effort flyouts, permission and branch pickers open at their trigger.
  Use native dismissal and 120–180 ms feedback. Process, agent and history disclosures
  use native reveal. Leave streaming, progress, quota and usage values anchored in place.
- Restoring an empty transcript shows the signal mark with a native spin and three
  static placeholder lines only while the daemon reports loading. Stop the spin with
  reduced motion. Replace the placeholder in place, never remount the draft input.
- Approval actions replace the request immediately. Keep send/stop in a stable slot.
  New sessions center the same editor used below the conversation; do not remount drafts.
- Agent headers use a single full-row disclosure and a separate enable switch. Hover and
  press wash the entire header in 120 ms; the chevron rotates 140 ms with the native
  reveal. Reduced motion makes both instant. Switch presses never change the disclosure.
- Settings → Agents keeps a single trailing action lane. Missing commands show a small
  outline Install button or a guide instead of a disabled switch. Tab reaches disclosure
  and action separately; Enter/Space installs, cancels, retries or opens the guide.
  Desktop-owned jobs survive Settings dismissal. Use the same 120 ms hover/press wash,
  a native spin while busy (static with reduced motion), and immediate in-place status,
  action, failure and sign-in hint swaps. Native downloads use the same lane and spin;
  show the official source and destination in the disclosure, with the guide as a fallback.
  Do not reorder rows or animate the list on
  asynchronous completion. Disabled default fields show no fallback agent or model.
- Workspace, bot, automation and route forms use native dialogs. Keep inline errors next
  to inputs and toggle feedback local. Preserve focus return and scroll on refresh.
- Reduced motion removes spatial movement and loops; do not rely on sound, color or
  motion to identify an action, active destination or request.

## Visual language

- **Charcoal rail (`rail-*`)**: `#312F2C` in both modes, ivory foreground and a
  `#47443F` active tile. Session directory and Settings use `sidebar` (`#F6F4EE` /
  `#292825`) and `sidebar-accent` (`#FFE3BF` / `#57391E`) instead.
- **Reading surface**: `#FFFEFC` / `#232220`, raised surfaces `#FFFFFF` / `#302E2B`,
  warm hairlines `#E4E1D9` / `#48453F`. Reserve charcoal and ivory for command output.
- **Primary action (`primary`)**: Logo charcoal fill (`#312F2C` light / `#FFF9EF` ivory dark) with
  ivory text (`#FFF9EF` light / `#312F2C` dark) — matches the Logo and mobile `BLUE_BUTTON`
  convention. Used by primary buttons, the send button, and approval "Allow once".
- **Brand orange (`brand-accent` / `accent-ink`)**: pure logo orange `#FF8001` is reserved for
  small non-text accents (status dots, progress rings/tracks, switch tracks, spinners, focus
  ticks). Small text, links and check marks use `accent_ink` (`#8C4306` light /
  `#FFB369` dark); focus borders use `accent_line` (`#AD5509` light / `#FF9F44` dark).
  Built-in token keys are always kebab-case (`sidebar-foreground`, `primary-foreground`,
  `muted-foreground`) when calling `Tokens::set_color` / `Theme::set_color`.
- **Semantic status**: `success` / `success-bg` (completed state pill, tool checks),
  `warning` / `warning-bg` (awaiting approval), `danger-bg` / `danger-ink` (Deny button).
- **Tokens**: defined once in `apps/peno-ui/theme.json` (shadcn format), named by `nsh.json`
  `"theme"`. TSX uses token classes; remaining Rust reads the same file through
  `ui/theme.rs`. TSX controls live in `apps/peno-ui/` and reach features through `app/ui/`; features compose them and never restyle
  `nsh/base` controls themselves.

## Controls

App-owned controls live in `src/ui/controls.rs` and `src/ui/controls/`:

- `Button` tones: `Primary`, `Secondary`, `Outline`, `Danger` (soft red fill + red ink),
  `Ghost`.
- `IconButton` tones: `Default`, `Sidebar`, `OnMedia`, `Primary`. Sidebar and row
  selection use `sidebar-accent`; hovering an unselected row uses a quiet ink wash.
- A 34 × 20 switch uses a charcoal thumb on orange for the on state. Fields use
  a 38 pt height and a 9 pt radius. Provider glyphs are monochrome.

## Layout conventions

- Consecutive thinking/tool runs share a single process disclosure from the first item
  (`process-group-{key}` accessible name and `Processed N steps` text preserved).
  A lone step's header shows its summary and toggles its detail body directly;
  two or more steps show the group summary header.
  Group bodies open only on reader click or pending approval; while a multi-step
  group belongs to the trailing running turn it keeps its `Working` header/spinner
  and a read-only last-two-step summary preview (thought snippet or tool action,
  without chevrons or nested disclosures) above the body, bridging gaps between
  finished items and settling once when reply prose or the turn end arrives.
- Session header: 66 pt minimum, workspace and title, an icon and status text,
  and a session actions menu. Keep the controls outside window drag regions.
- Timeline, composer, schedules and usage share a centered column (92%, max 792 pt).
  User requests have tinted backgrounds. The agent name, process disclosures, output
  and reply actions form one reading order on the canvas, not stacked message cards.
- The composer has a 20 pt radius, accented focus border, and quiet permission and
  model/effort triggers. The mic sits between the model selector and a 40 pt circular
  send/stop control. Branch, speed and context details stay below the editor.
- Settings occupies a separate window. Its 216 pt destination list stays in place
  while the 596 pt form column scrolls. Quota windows share one table rather than a grid.
- General settings keep the Queue/Steer choice in a segmented control. The indicator
  slides in 180 ms or changes immediately with reduced motion.
- Settings → Agents shows one composite default select for agent/model/thinking and a
  separate default permissions select. Settings defaults, editor fields and the composer
  picker use the same `agent_model_picker` component and option-row/loading behavior.

## Motion inventory

| State change | Tool | Tokens / duration |
|---|---|---|
| Session row hover / selection | `RowButton` `transition_colors()` | 120 ms ink wash or `sidebar-accent`; immediate with reduced motion |
| Sidebar chevron fold/unfold | `folder_chevron` `animated_value().timing()` | 140 ms `EaseOut` rotation; instant with `reduce_motion()` |
| Process card expand / collapse (manual click or approval) | `collapsible().reveal(true)` | Built-in NSH reveal animation; `disclosure_chevron` rotates 140 ms `EaseOut` |
| Process live preview / `Working` summary appear & settle | Immediate semantic swap | No height motion on automatic preview/label transitions (avoids mid-turn height jumps); `reduce_motion()` unaffected |
| Header state pill change | reactive `bg` / `text_color` bindings | Immediate semantic swap (no motion needed for status identity) |
| Input card focus border | `.focus_within()` border color | Immediate 1 pt `accent-line` border |
| Voice dictation start / listening / finish / cancel | `composer-voice` swaps from neutral 34×34 icon button to solid `brand-accent` circular stop/confirm button (white check glyph); borderless inline status beside it: 5 brand-orange waveform bars (`ScaleY` 900 ms loops, 120 ms staggered phase offsets) + `Listening… Esc to cancel` muted label; brand input-card border warms to `brand-accent` opacity 0.45 with 180 ms color transition; `composer-voice` press scales 0.95 (`instant`/`fast` ease-out) | All `bind_motion` loops call `reset()` (bars rest at full height, status label steady, orange button and label still convey recording state); press scale disabled |
| Reply actions | Keep Copy and stats visible on completed replies. Reveal secondary timestamps with `group_hover` / `group_focus_within` and `transition_opacity` | 150 ms; instant when `reduce_motion()` |
| Draft model picker open / dismiss | Anchored `Popover` above the composer, focus search on open; Escape discards the preview | 150 ms opacity transition; immediate with reduced motion |
| Agent preview / search | Named `IconButton` rail with tooltips and independent scroll. Tab reaches the icons and model rows; Enter/Space activates. Switch the pinned agent title, results and loading state in place; only a model or default choice commits. | 120 ms sidebar hover/selection wash (instant with reduced motion); no height animation or movement on catalog updates |
| Model option row hover / selection | `OptionRow` `transition_colors()` | 120 ms color crossfade; selected uses `accent` fill and check mark |
| Model thinking flyout hover open / close | `hover_card()` native popup | 140 ms rest delay (30 ms when moving between model rows), 280 ms close grace while pointer stays on the row or flyout; Escape or outside press closes at once; no transform animation, so reduced motion needs no override |
| Thinking flyout direction | Split the hovered model row at its own midpoint, excluding the agent rail and scrollbar. Prefer the pointer's half; the trailing button and keyboard request the right. Native `HoverCard` can flip to fit the screen. | Only the flyout changes sides, immediately even with reduced motion. The trailing chevron stays fixed and points right. |
| Thinking trailing affordance hover / focus | `transition_colors()` | 120 ms `foreground` 6% wash |
| Thinking option selection | `OptionRow` selected bindings + picker close | Immediate semantic swap (accent fill, check mark), then popup closes; no motion needed |
| Thinking menu loading / unavailable state | `dynamic` reactive swap | Immediate content swap while a lazy model probe resolves; no layout animation |
