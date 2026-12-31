# Claude Code stream-json protocol notes

Captured locally against Claude Code 2.1.353 on macOS. Sanitized samples live in
`tests/fixtures/`.

## Launch command

```
claude --print --verbose \
  --input-format stream-json \
  --output-format stream-json \
  --include-partial-messages \
  --permission-prompt-tool stdio \
  --permission-mode default \
  [--resume <session-id>] \
  [--model <alias-or-id>]
```

- `--model` carries the session's selected model on every launch. A resumed session does not
  reliably keep its model: with model overrides in `~/.claude/settings.json`, `--resume` without
  the flag ran the global `model` (observed with 2.1.358).
- A live switch uses the `set_model` control request. A rejected one is answered with
  `subtype: "error"` and the previous model stays in force; the daemon restores the selection.
- `--permission-mode` carries the session permission mode: `default` (Ask), `acceptEdits`
  (Accept edits), `auto` (Auto-review) and `bypassPermissions` (Full access). The CLI's
  `system/init` frame reports the active `permissionMode`. A live switch uses
  `control_request(subtype: "set_permission_mode", mode: "<id>")`; the reply carries the mode now
  in effect (`response.mode`) or an error. The CLI refuses `bypassPermissions` unless the process
  was launched with it, so Full access still needs a fresh spawn (the daemon respawns and resumes).

Key findings (all observed empirically):

- `--permission-prompt-tool stdio` is what enables permission requests over the **control
  protocol**: the CLI emits `control_request` with `can_use_tool`. Without it (2.1.353 defaults
  to `--permission-prompts host`, which does not actually ask the host), the CLI auto-denies any
  tool that needs approval and prints `system/permission_denied` on stdout. The flag is absent
  from `claude --help`, but it works.
- `--include-partial-messages` enables `stream_event` (token-level deltas). Without it only full
  `assistant` frames are emitted.
- Child process cwd = workspace directory. Keep stdin open (one JSON object per line) and parse
  stdout line by line.
- stderr carries only noise (e.g. `[claude-code:unrecognized_model] ...`); keep it in a ring
  buffer for diagnostics, not as an error signal.

## Client -> CLI (stdin, one JSON object per line)

Send a user message:

```json
{"type":"user","message":{"role":"user","content":[{"type":"text","text":"..."}]}}
```

With attached images, `content` carries text plus image blocks:

```json
{"type":"user","message":{"role":"user","content":[
  {"type":"text","text":"..."},
  {"type":"image","source":{"type":"base64","media_type":"image/png","data":"..."}}
]}}
```

Answer a permission request (the `response` value is the Agent SDK's `PermissionResult`):

```json
{"type":"control_response","response":{"subtype":"success","request_id":"<request_id>","response":{"behavior":"allow","updatedInput":{"file_path":"...","content":"..."}}}}
```

```json
{"type":"control_response","response":{"subtype":"success","request_id":"<request_id>","response":{"behavior":"deny","message":"The user declined this action."}}}
```

- `updatedInput` must be sent back (usually `request.input` verbatim); omitting it may cause the
  CLI to reject the call.
- "Allow for session" sends the request's `permission_suggestions` back as
  `updatedPermissions` alongside `behavior: "allow"`. A session-scoped `setMode` suggestion (for
  example `acceptEdits` for a Write request) changes the CLI's live permission mode, so the daemon
  applies the same mode to the session metadata and composer selector.
- Both `allow` and `deny` were verified against the real CLI: after a deny, the `user/tool_result`
  frame carries the denial message, the agent wraps up, and a `result` frame follows.

Interrupt the current turn:

```json
{"type":"control_request","request_id":"<self-uuid>","request":{"subtype":"interrupt"}}
```

The CLI replies with
`{"type":"control_response","response":{"subtype":"success","request_id":"...","response":{"still_queued":[]}}}`,
and the turn ends with a `result` (`subtype: "error_during_execution"`, `is_error: true`).

Mid-turn steering (`priority`):

```json
{"type":"user","message":{"role":"user","content":[{"type":"text","text":"..."}]},"priority":"now"}
```

Verified against Claude Code 2.1.355 (2026-12-26): `priority` is a top-level field. Sending
`"priority": "now"` while a request is streaming interrupts the current request — the CLI emits a
`result` with `subtype: "error_during_execution"`, `is_error: true`, and an empty result — then
emits a fresh `system/init`, processes the injected user message as the next request in the same
process/session, and emits a second `result` (`success`, `queued_turn_count: 0`). The CLI does not
replay the user frame. `"priority": "next"` joins the next request without interrupting the
current one (used while compacting). The daemon records the user message itself and suppresses the
expected interrupt `result`. A plain interrupt without steering also ends with
`error_during_execution` and is handled as a normal stopped turn.

## CLI -> client (stdout)

`tests/fixtures/stream-basic.jsonl` (no tool call) and
`tests/fixtures/stream-tool-permission.jsonl` (Write tool + permission approval) are sanitized
real captures.

| type | Meaning |
| --- | --- |
| `system` / `subtype: init` | Session start: `session_id`, `cwd`, `model`, `permissionMode`, `tools`, `slash_commands` (command names rendered in the composer `/` menu), etc. |
| `system` / `subtype: status` | Status changes such as `status: "requesting"` (ignorable) |
| `system` / `subtype: thinking_tokens` | Thinking progress heartbeat (ignorable) |
| `system` / `subtype: hook_started` / `hook_response` | User-configured hook output (ignorable) |
| `system` / `subtype: permission_denied` | Tool auto-denied without asking us (should not occur with stdio enabled) |
| `stream_event` | Anthropic Messages streaming events: `message_start`, `content_block_start`, `content_block_delta` (`text_delta` / `thinking_delta` / `input_json_delta`), `content_block_stop`, `message_delta`, `message_stop` |
| `assistant` | A complete assistant message (`message.content` is an array of blocks: `text` / `thinking` / `tool_use`). **The same `message.id` can appear in multiple frames**, each carrying the newly completed block(s); reconcile against the last frame. A non-null `parent_tool_use_id` marks a sub-agent message. |
| `user` | Tool result callback: `message.content` is an array of `tool_result` blocks matched by `tool_use_id`; also carries `tool_use_result` (structured result). |
| `control_request` | `request.subtype == "can_use_tool"`: `request_id`, `tool_name`, `display_name`, `input`, `description`, `tool_use_id`, `permission_suggestions` |
| `result` | End of turn: `subtype` (`success` / `error_during_execution` / ...), `is_error`, `result` (final text), `session_id`, `total_cost_usd`, `usage`, `num_turns`, `duration_ms`, `permission_denials`, `modelUsage` (per-model token counts and `contextWindow`, used for the composer's context usage ring) |

### Streaming assembly rules

- `content_block_start` (index N) carries the initial block (`text` empty / `thinking` / `tool_use`
  with `id`, `name`, and `input: {}`).
- `content_block_delta` (index N):
  - `text_delta`: append `delta.text` to the text
  - `thinking_delta`: append `delta.thinking` to the thinking block
  - `input_json_delta`: append `delta.partial_json` to the tool_use input JSON; parse it at
    `content_block_stop`
- When the complete `assistant` message arrives, reconcile it over the matching `message.id`
  content so the final state equals what the CLI reports (no duplicated or dropped text).
- `message_start` / `message_stop` mark the beginning and end of one assistant message.

### Session transcript files

The CLI stores full sessions in `~/.claude/projects/<encoded cwd>/<session_id>.jsonl` (`/` in the
cwd becomes `-`, e.g. `/example/project` -> `-example-project`). Each line has a `type`; only
these matter to us:

- `type: "user"` with a `message.content` `text` block (user input; skip `tool_result` rows)
- `type: "assistant"` with `message.content` `thinking` / `text` / `tool_use` blocks

All other rows (`attachment`, `queue-operation`, `api-request`, ...) are ignored, as are rows
with `isSidechain: true` (sub-agent sidechains). History is folded into the same `Item` timeline
as live events, and the session is continued with `--resume <session_id>`.
