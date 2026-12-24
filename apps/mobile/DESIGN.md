# Mobile design notes

## Home session list

**Primary task:** find and reopen a session in the current workspace. The desktop owns the ordered snapshots, eligible agents and default. The phone owns search, focus and navigation. Use the system navigation bar for Search and New session, and a single full-width list with a compact workspace disclosure. Keep the pairing page separate. Use the same named actions for touch, keyboard and screen readers.

### Motion inventory

- Browsing shows the inline system title and trailing actions. Searching replaces the title with the native input in the same navigation bar, next to Cancel. The list keeps its viewport and scroll owner. Scrolling, releasing a drag, opening a workspace, desktop or session, and navigating back follow the platform, including its reduced-motion settings. No custom swipe or moving selection.
- The system owns header button presses and the iOS agent menu. One available agent starts directly; multiple agents offer creation commands. The alternative toolbar uses 48 pt controls and an NSH menu sheet. Buttons and rows use a 120 ms ease-out hover/press wash and visible keyboard focus, immediate with reduced motion. Pending requests disable creation; no simulated progress.
- Search replaces the title and browsing actions in one row. Use a 180 ms ease-out fade for the field, skipped with reduced motion. A quiet rounded search surface and caret indicate editing; reserve a focus outline for keyboard navigation. Show the clear button only for a non-empty query; clearing keeps focus. Cancel, Escape and Android back clear the filter and restore browsing. The keyboard follows system motion.
- The folder switcher is one full-width button on a contrasting surface above the session rows. Group the current folder name, session count and connection status beside the folder icon; put the number of open folders beside the disclosure arrow. Name both counts, and describe a partial list as the number shown. Updates replace the labels in place without animation. Search hides the switcher. Keep the same press wash, focus outline and native navigation as the rows, including with reduced motion.
- Filter, session status, age, pin, empty, loading, error and unavailable-agent messages update in place, without moving or animating recycled cells. No sound.

The desktop supplies the agent name and optional monochrome SVG. Keep the mark and name together on the secondary line, before status and pin state. The title and activity time share a baseline at normal sizes. At larger text sizes, the time moves below the title, which can use two lines. The whole row remains one button for touch, keyboard and screen readers; its label includes the name once.

- A new snapshot or search result updates each keyed row in place without an entrance animation. Update the icon and name together, or show only the name when no icon is available. Reduced motion uses the same immediate updates.
- The mark sits on a compact rounded square using the desktop tile's muted surface and foreground tokens. The tile follows the phone's appearance immediately, without its own animation. It adds no action or focus stop; the row keeps its existing hover and press wash, keyboard focus outline and native navigation.

## Folders

**Primary task:** recognize the current folder and switch to another one on the same desktop. The desktop supplies the ordered folders and current ID; `Chat` owns requests and navigation. Use one inset group of named buttons, with a separate My desktops disclosure. Touch, keyboard and screen readers activate the same rows.

### Motion inventory

- Folder and desktop rows use the session controls’ 120 ms ease-out hover and press wash, immediate with reduced motion. Keyboard focus outlines the row. A pending request disables folder choices without moving them.
- The confirmed folder has an open folder icon, a current label and a check. Loading, empty, error and snapshot updates replace content in place. No speculative selection or entrance animation on recycled rows.
- Opening a folder or My desktops, going back and releasing a scroll use native navigation and scrolling, including system reduced motion. No custom gestures, continuous effects or sound.

## Conversation waiting and composer controls

**Primary task:** make turn startup visible without depending on provider thinking events, and keep the composer controls aligned.

| Change | Motion | Reduced motion |
|---|---|---|
| Composer control press | Existing opacity feedback; no size or position change. | Same immediate feedback. |
| Send accepted locally | Show a compact “Sending…” status as soon as the command is queued to the link. | Show immediately; the status remains readable. |
| Agent is working without an active streamed message or tool | Show “Working…” with a 1-second native spin indicator. | Keep the status and hold the indicator still. |
| Streamed assistant, thinking or running tool becomes visible | Let the active timeline item carry progress; remove the generic waiting row. | Same state, without the spin. |
| Turn ends or approval is requested | Remove the waiting row; the approval panel communicates the next action. | Same immediate state change. |
| Composer actions | Controls stay 44 × 44 pt so settings, attachment and send/stop share one touch target. | Same geometry. |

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
