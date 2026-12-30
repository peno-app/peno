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
  - Draft selectors: two static rows above the composer (`chat-draft-workspace`, `chat-draft-agent`)
    use the existing `row_control` press wash (`feedback_ms`, 0 ms with reduced motion) and show a
    persistent selected value; they appear with the draft page and disappear once the first message
    is sent (draft flag clears).
  - Workspace / agent picker sheets: native NSH `sheet` slide and backdrop fade; Escape, back,
    backdrop and close button share dismissal. Workspace rows show the selected workspace first so
    no scroll animation is needed; choosing a row closes the sheet and updates the inline label in
    place after the daemon replies (`new` replaces the draft). Text already typed in the composer
    stays mounted and unchanged; only the agent/workspace labels and subtitle swap.
  - Picker rows: `row_control` press wash and `ACCENT_TINT` selected wash at `feedback_ms`, 0 ms with
    reduced motion; check glyphs update in place, no height or spatial travel.
  - Busy / error: while a draft switch is pending, the composer send and selectors disable; a
    missing target reports the localized workspace-unavailable line in the notices area without
    moving the selected workspace or clearing typed text. No spinner or sound is added.
  - Search field in long workspace pickers: native input focus ring; filtered rows update in place
    without animation (recycled rows are keyed by workspace id).
- Conversation: use an orange-tinted user bubble and unboxed agent text. Give tappable
  process rows a 120 ms press wash and a 140 ms rotating chevron. Pair it with an explicit
  Expand / Collapse action on thoughts. Change the content height in one layout pass,
  keeping the tapped row in place instead of following the new end. Do not animate
  deltas, history pages or recycled rows. Keep the native two-line title stable: active
  or unavailable states take precedence over the idle workspace and provider subtitle.
  Use the system ellipsis on iOS. The fallback More icon uses 120 ms opacity feedback
  without a background, instant with reduced motion. Omit ellipses from action labels.
- Copy: confirm in the original action slot for 1.6 s, with a check or warning and a
  spoken result. Replace the reply label in place; keep the code action icon-only.
  Cross-fade glyphs over 120 ms. Reduced motion makes both feedback and chevrons instant.
- Composer: use 48 pt action slots. Show the mic on an empty draft, the send arrow
  when there is content, and stop while working unless the message can be queued.
  When queueing, swap the arrow for a list-plus glyph. Show the count, non-interruption
  hint and individual queued prompts above the composer.
  Dictation feedback is a live waveform. Keep the same draft input mounted through
  recording and permission changes. Acknowledge approvals above the editor.
- Usage, device management, attachments and voice language: use native sheets or
  dialogs, immediate focus and a 120 ms press wash. Return to the trigger on dismissal.
  Use the daemon's signed-in accounts, not the session agent picker. Keep each account's
  last reading during refresh and show an inline warning on failure. Show the shared
  progress ring beside it (alone on first load, static with reduced motion). Replace readings
  in place without animating the numbers or bar. Confirm destructive actions.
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
  above the safe-area footer. Use native dialogs for alias, switching and unpairing;
  switch status text in place, not by rebuilding the navigation stack.

## Palette and geometry

`src/lib.rs` defines adaptive colors. `PAPER` is near-white `#FFFEFC` or graphite
`#232220`, `PANEL` is `#FFFFFF` or `#302E2B`, and `SIDE` and `QUIET` distinguish
insets from controls. Use `BORDER` for hairlines and `OUTLINE` for fields. `FOCUS`
is deep amber `#AD5509` or light orange `#FF9F44`.

Logo charcoal `#312F2C` and ivory `#FFF9EF` invert for primary actions. `BLUE_BUTTON`
and `BUTTON_TEXT` are the existing semantic action tokens, with 12.7:1 contrast.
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

My desktops shows aliases, route type, status, notification access and speech language.
Keep the unpair action above the bottom safe area. Do not display relay credentials or
endpoints. Adding a desktop opens an independent sheet; cancellation leaves the active
pairing in place. Keep per-desktop drafts and in-memory files separate across switches.
A blank alias restores the desktop name. Unpair removes local drafts and notifies the
connected computer to revoke the pairing. It does not delete desktop sessions.

## Directory and usage

`chat-sessions` is the scroll owner. Workspace headers and session lists share the parent
viewport. Publish the complete directory snapshot together. The first snapshot expands the
active workspace and any workspace open on the desktop. Later refreshes preserve local folds.
Opening a session in another workspace selects that workspace before sending the open request.
The new-session entry opens a draft chat page directly: two inline selector rows (workspace and
agent) sit above the composer, defaulting to the link's active workspace and the desktop default
agent. Tapping a selector opens a full-height picker sheet; workspaces include folded and empty
groups, put the selected workspace first, and add a search field when there are more than five
folders. It never offers adding a folder. Choosing either sends `new { agent, workspace? }` for the
untouched draft with `workspace` omitted when targeting the link's active workspace, preserving any
typed text and attachments; on success the labels, conversation subtitle and link active workspace
follow the target. If the target workspace was removed meanwhile, the page reports the localized
workspace-unavailable message without moving the selected workspace or clearing the draft. The
selectors stay until the first message is sent; there is no separate one-tap shortcut.

Each row has a 40 pt agent tile with a bundled provider mark resolved by stable provider ID
(never fetched from daemon frames; unknown IDs use a name-initial fallback), 14 pt gap, stable
trailing age, title, status and preview. The draft agent picker and usage cards resolve from the
same local mark set.
The spoken label includes agent, status, age and preview. Align separators with the preview,
not the tile. Search covers titles, agents and workspace names, including folded groups;
Cancel, Escape and Android back return to the same browsing state. Loading, no workspaces,
empty workspace, missing agent and no matches each have distinct recovery actions.

The compact horizontal usage strip shows the most constrained reported percentage for each
provider. No percentage means no filled meter, not zero. The detail sheet exposes all windows,
reset times, balances, errors and retry. A timeout releases the busy state without erasing data.
Dismissing details preserves search text, session selection and directory scroll.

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
