# Peno mobile design system

## V2 interaction and motion inventory

The reference is the local `docs/ui-mockups_v2/mobile/` set at 390 × 844 pt. Keep the
native navigation stack, system back gesture, safe areas, keyboard insets and dialogs.
The client owns local drafts, search, folds and sheet state. Session data, permissions,
available models and quota windows come from the connected desktop.

- Pairing: prioritize scanning. Keep paste, clear and photo import available. Present the
  scanner natively, pause the 2400 ms sweep on error and keep verification codes still.
  Replace status, validation and activity in place. Do not echo invitations in status text.
- Sessions: the dark desktop switcher precedes quota meters and the directory. Update
  ages and previews in place. Resolve session and new-session marks from the same
  bundled provider catalog; replace initials in place without moving or animating the tile.
  Use a 140 ms disclosure chevron and no height animation
  that would clip a virtualized list. Keep search folds independent of browsing folds.
  New-session draft chat page motion inventory (no workspace creation):
  - Trigger pressed: existing header opacity feedback / row wash at `feedback_ms` (`INSTANT_MS`),
    0 ms with reduced motion.
  - New-session entry: pressing "+" or the empty-workspace action sends `new` and pushes the draft
    conversation page through the native nav stack; there is no intermediate picker sheet.
  - Empty state: the agent mark and "Start a chat with {agent}" title replace the old
    selector cards and Session controls button; the composer sits directly below.
  - Composer pill: a single Chat options pill sits in the action row with `row_control` press
    wash (`feedback_ms`, 0 ms with reduced motion). It shows the agent's provider mark, the current
    model and the reasoning effort (e.g. `Sonnet · High`), falling back to permission/agent when no
    model catalog is loaded, and updates in place; the draft workspace stays in the header subtitle
    and the first Chat options row, so the action row never wraps. Long labels truncate within the
    pill's max width. The pill disappears when the session has neither controls nor draft choices
    left.
  - Options sheet: one native NSH `sheet` (slide + backdrop fade, shared Escape/back/backdrop
    dismissal) with in-sheet pages: Home rows (Workspace/Agent on drafts, Model, Reasoning effort,
    Permissions) navigate to subpages; Back returns Home and Done closes. Choice rows are radios
    with `ACCENT_TINT` checked wash and a check glyph (`feedback_ms`, 0 ms with reduced motion).
    Model/effort/permission picks return Home; workspace/agent picks close the sheet and replace the
    draft after the daemon replies, keeping the mounted chat page, typed text and attachments.
  - Busy / error: while a draft switch is pending, the composer send and option pills disable; a
    missing target reports the localized workspace-unavailable line in the notices area without
    moving the selected workspace or clearing typed text. No spinner or sound is added.
  - Search field in long workspace pages: native input focus ring; filtered rows update in place
    without animation.
- Conversation: use an orange-tinted user bubble and unboxed agent text. Give tappable
  process rows a 120 ms press wash and a 140 ms rotating chevron. Pair it with an explicit
  Expand / Collapse action on thoughts. Change the content height in one layout pass,
  keeping the tapped row in place instead of following the new end. Do not animate
  deltas, history pages or recycled rows. Keep the native two-line title stable: active
  or unavailable states take precedence over the idle workspace and provider subtitle.
  Use the system ellipsis on iOS via `ios.headerRightItems` (`ellipsis.circle` + native
  `UIMenu`). The fallback More icon uses 120 ms opacity feedback without a background,
  instant with reduced motion. Omit ellipses from action labels.
- Copy: confirm in the original action slot for 1.6 s, with a check or warning and a
  spoken result. Replace the reply label in place; keep the code action icon-only.
  Cross-fade glyphs over 120 ms. Reduced motion makes both feedback and chevrons instant.
- Composer: use 48 pt action slots. Show the mic on an empty draft, the send arrow
  when there is content, and stop while working unless the message can be queued.
  When queueing, swap the arrow for a list-plus glyph. Show the count, non-interruption
  hint and individual queued prompts above the composer, with per-entry Send now/Steer now
  (hidden while running when the provider cannot steer), Edit (text-only), and Remove actions
  plus a Resume row when Stop paused the queue. Show attachment counts, keep 48 pt targets, and
  replace row actions with a disabled Steering… state while a steer acknowledgement is pending.
  Dictation feedback is a live waveform. Keep the same draft input mounted through
  recording and permission changes. Acknowledge approvals above the editor.
- Usage, device management, attachments and voice language: use native sheets or
  dialogs, immediate focus and a 120 ms press wash. Return to the trigger on dismissal.
  Use the daemon's signed-in accounts, not the session agent picker. Keep each account's
  last reading during refresh and show an inline warning on failure. Show the shared
  progress ring beside it (alone on first load, static with reduced motion). Replace readings
  in place without animating the numbers or bar. Confirm destructive actions. Pin refresh-all
  at the trailing edge beside the scrolling chip strip so it never overlaps a reading. Keep
  the composer surface neutral on focus with roomy vertical input padding and 12 pt card side
  and bottom inset so the action buttons and pill never sit on the rim; model and reasoning
  choice lists stay text-only without leading icons.
- Honor reduced motion: no custom selection travel, pulsing, looping or spatial
  transitions. Indicators and labels still describe the state. No sound.

### Mobile board coverage and transitions

- 01–12, 53: keep the pairing illustration, title and form on one center line. The
  guide replaces the art using a disclosure; a single trailing action swaps Paste
  for Clear. Verification digits never move. The camera frame adapts to short
  heights; denial and invalid-code feedback replace instructions in place.
- 13–23, 59–60: the directory title gives way to search without moving the desktop
  switcher. Preserve native scrolling, 140 ms chevrons, 120 ms row feedback and
  native agent/usage sheets. Keep stale values during refresh and errors.
- 24–37: use one agent heading per response, a continuous process lane and a single
  settled reply footer. Keep streamed text stationary. Use the same action sheet
  on both phones. Rename, archive and delete use native confirmation and focus.
- 38–51: picker selection swaps checks immediately; send and stop share a slot.
  Keep notices, progress and voice feedback above the keyboard. Restore the
  draft and its focus after closing a picker, photo or suggestion surface.
- 52–58: put the paired computer list, notification settings and speech language
  above the safe-area footer. Use native dialogs for switching and unpairing;
  switch status text in place, not by rebuilding the navigation stack.

## Native iOS chrome and Liquid Glass

On iOS, `NavStack`/`NavPage` uses UIKit's own navigation bar: leave `headerStyle`,
`headerClass` and `headerShadowVisible` unset so iOS 26+ draws Liquid Glass
automatically (an opaque header override veils the native material). Trailing
actions use `ios.headerRightItems` with SF symbols (`ellipsis.circle` for session
actions, `close` for the Add desktop page sheet), giving native `UIMenu` and
glass capsules; the `headerRight` slot is omitted on iOS (native bar items take
precedence, so passing both would be redundant) and remains the fallback where
native bar items are not drawn. The Add desktop `pageSheet` carries a
`NavStack`/`NavPage` for its native title and close button.

Floating chrome — the composer pill and bottom `Sheet` popups — uses
`app/lib/glass.ts`: on iOS 26+ bare `glassEffect: "regular"` (`"regular
interactive"` for the composer unless reduced motion) with a transparent
background, no border and no shadow; on earlier iOS a `backdropFilter:
"blur(20px)"` with a ~0.92 opaque tinted fill keeps text legible; other platforms
keep their existing opaque theme surface. Conversation rows and full-screen
pages stay opaque so message text never competes with glass.

## Palette and geometry

`src/lib.rs` defines adaptive colors. `PAPER` is near-white `#FFFEFC` or graphite
`#232220`, `PANEL` is `#FFFFFF` or `#302E2B`, and `SIDE` and `QUIET` distinguish
insets from controls. Use `BORDER` for hairlines and `OUTLINE` for fields. `FOCUS`
is deep amber `#AD5509` or light orange `#FF9F44`.

Logo charcoal `#312F2C` and ivory `#FFF9EF` invert for primary actions. `BLUE_BUTTON`
and `BUTTON_TEXT` are the existing semantic action tokens, with 12.7:1 contrast;
icons on `bg-primary` must use `BUTTON_TONE` (`primary-foreground`), never
`INK_TONE`, so the glyph stays visible in both appearances and while disabled.
`BRAND_ORANGE` (`#FF8001`) marks activity and progress, never small light-background
text. `BLUE` (`#8C4306` / `#FFB369`) is the accessible accent ink, `MUTED` is
`#68645D` / `#C3BDB3`, and `ACCENT_TINT` is `#FFEBD2` / `#4A3523`. Use `GREEN`
and `RED` for outcomes; never communicate status by color alone. The desktop switcher
and scanner stay dark in both appearances with `IVORY` and `FOG` foregrounds.

Use the shared controls in `src/ui.rs` and `src/ui/`. Most touch targets are 48 pt;
minimums are 44 pt on iOS and 48 dp on Android. Use platform type, 16 pt body text,
13–14 pt metadata and monospace for code. Allow labels to wrap at larger sizes.
Inline icons and decorative art are not independent accessibility stops. Name controls,
expose expanded, selected and busy states, and use polite announcements for progress.

## Pairing and desktops

The offline page owns its branded top row, not a second system title. The 54 pt scan
action and the pairing code field precede Connect. An empty submission explains how to
obtain a pairing code. A parsed link makes Connect the primary action and exposes the
validity hint. The 2048-character input supports invitations with direct endpoints.
Expand the guide only on request and hide its illustration while editing on small screens.

System URL delivery, the live scanner and offline photo decoding all use the same
validated `peno://pair` invitation flow. Keep QR controls usable on camera denial or
simulators. Compare the exact code supplied by the handshake; do not format or replace
it with sample digits. Waiting preserves the confirmed code only for that attempt.

My desktops shows route type, status, notification access and speech language in one
grouped-card surface. Paired rows use the full card width with a full-bleed selected wash and
no alias action. Keep the unpair action above the bottom safe area. Do not display relay
credentials or endpoints. Adding a desktop opens an independent sheet; cancellation leaves
the active pairing in place. Keep per-desktop drafts and in-memory files separate across
switches. Unpair removes local drafts and notifies the connected computer to revoke the
pairing. It does not delete desktop sessions.

## Directory and usage

`chat-sessions` is the scroll owner. The directory toolbar's 28 pt title uses a leading
18 pt inset (`items-start` inside the flex-1 area); only the search bar swaps into that
slot. Workspace headers and session lists share the parent viewport. Publish the complete
directory snapshot together. The first snapshot expands the
active workspace and any workspace open on the desktop. Later refreshes preserve local folds.
Workspace headers show only the icon, name and disclosure chevron; image icons keep a 5 pt
rounded clip, titles are vertically centered in the row, the session count stays in the
spoken label, and the current workspace is not visually highlighted. Workspace actions live in a
long-press context sheet (new session here, settings, remove); session rows open the same style of
long-press sheet for rename, pin, archive and delete. Workspace and session rows use edge-to-edge
full-width press washes with content inset 18 pt. The desktop switcher card ends in a trailing
chevron because it opens the desktops page. Opening a session in another workspace selects that
workspace before sending the open request.
The new-session entry opens a draft chat page directly: the empty state shows
the agent mark and "Start a chat with {agent}", and the composer's action row holds a single Chat
options pill showing the current model (or permission/agent when no model catalog is loaded). The
draft workspace stays visible in the header subtitle (`workspace · agent`) and as the first Chat
options row, so the action row never wraps. Tapping the pill opens a single options sheet with
in-sheet pages: Home lists Workspace and Agent on drafts plus Model, Reasoning effort and
Permissions, each with a leading icon and right-aligned value; subpages offer icon-led radio
choices with Back/Done and generous row spacing. Workspaces include folded and empty
groups, put the selected workspace first, and add a search field when there are more than five
folders; adding a folder is never offered. Workspace and agent picks close the sheet and send
`new { agent, workspace? }` for the untouched draft with `workspace` omitted when targeting the
link's active workspace, preserving typed text and attachments and keeping the mounted chat page;
model/effort/permission picks return Home and keep the sheet open. If the target workspace was
removed meanwhile, the page reports the localized workspace-unavailable message without moving the
selected workspace or clearing the draft. The options pill stays until the session has no
controls or draft choices left; there is no separate one-tap shortcut and no duplicate Session
controls entry.

Each row has a 40 pt agent tile with a bundled provider mark resolved by stable provider ID
(never fetched from daemon frames; unknown IDs use a name-initial fallback), 14 pt gap, stable
trailing age, title, status and preview. The options agent page and usage cards resolve from the
same local mark set.
The spoken label includes agent, status, age and preview. Align separators with the preview,
not the tile. Search covers titles, agents and workspace names, including folded groups;
Cancel, Escape and Android back return to the same browsing state. Loading, no workspaces,
empty workspace, missing agent and no matches each have distinct recovery actions.

The compact horizontal usage strip shows the most constrained reported percentage for each
provider. No percentage means no filled meter, not zero. Refresh-all sits right-aligned outside
the scrolling strip. The detail sheet exposes all windows, reset times, balances, errors and
retry. A timeout releases the busy state without erasing data. Dismissing details preserves
search text, session selection and directory scroll.

All sheets share `src/ui/sheet.rs`: one NSH sheet surface, backdrop, grabber, 19 pt title header,
safe-area insets, 64 pt list rows and menu rows, so the chat options, attachments, workspace
settings, usage, desktop and context sheets stay visually consistent.

## Conversation and controls

The timeline groups adjacent thoughts and tools using `peno-chat-presentation`. Keep step
and group choices keyed by message identity, outside recycled cells. Groups default to
folded. The live tail shows a read-only preview of its last two steps, including between
steps. Pending approval forces its group open until resolved. Preserve whitespace in
expanded commands and offer a copy action for the original reply or patch. Make older-page
loading, sending and waiting visible even for providers without a thinking stream.

The approval panel separates the action summary, Deny and Allow once, with Allow for this
session below only when supported. Never approve automatically from a notification tap.
Automatic permissions show a notice; Full access requires confirmation. Unavailable agents
keep readable history and a recovery message rather than an editable composer.

Keep the editor above the keyboard without applying the bottom safe area twice. Dictation
Cancel restores the prior draft, Done keeps the transcript and manual edits remain intact.
Attachments stay local until acknowledged. Opening a photo must not discard the caption.
Slash commands and skills insert the desktop-provided token only: arrows move selection,
Return or Tab completes it, Escape dismisses, and sending is a separate step.
