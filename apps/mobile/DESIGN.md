# Mobile design notes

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
