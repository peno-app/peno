# Protocol frames (draft)

> Status: relay control v1, foreground sessions v1 and local daemon IPC. The persistent remote
> daemon protocol (multi-client subscriber commands over the relay) is still a draft. This is
> the wire specification for [`docs/architecture.md`](../docs/architecture.md); the Rust/TS
> types and golden fixtures in this directory must follow it.

## Transport overview

- Desktop UI ↔ daemon: local IPC (`daemon/src/local/`, authenticated loopback TCP with a
  per-launch token in a 0600 `endpoint.json`), newline-delimited UTF-8 JSON frames. After
  `hello`, clients send `subscribe` for `state` snapshots or `call { id, method, args }` for
  command dispatch (`call_result { id, result, snapshot }`), plus pairing controls
  (`begin`, `attach`, `switch`, `confirm`, `forget`) and `environment` sync. Snapshots are
  serialized `peno_daemon::state::snapshot::StateSnapshot` values; shutdown is explicit.
- Daemon ↔ relay ↔ mobile: WSS to the relay. The relay forwards frames between a spliced
  daemon and mobile device.
- Two layers: **envelope/control** (visible to the relay) and **application** (end-to-end
  encrypted between daemon and client; never parsed by the relay).

## Versioning and handshake

Connect to `wss://<relay>/v1/ws` without URL credentials. Each WebSocket text message is one
UTF-8 JSON object with `v: 1` (exact control version) and `type`. Fields below are additional;
no duplicate or unknown request fields. Send one control request at a time. The first frame,
within 10 s, must be one of:

- Registration: `hello` with `role` (`host` = daemon, `mobile` = phone), `public_key` (opaque
  device public key, 32–128 bytes encoded as unpadded base64url) and optional `name` (≤64 bytes).
- Reconnect: `hello` with `device_id` and secret `token` only. Never put tokens in URLs or logs.

`welcome` returns `device_id`, `role`, `push` (boolean capability), and **only on registration**
a random bearer `token`. Save it in app-private storage; never log it. The token authenticates
the connection to this relay, not the peer's identity to the other endpoint. A new
authenticated connection replaces the previous one for that device. Respond to WebSocket ping
with pong; the default interval is 30 s with a 10 s timeout. See
[wire examples](fixtures/relay-v1.jsonl).

## Envelope and control frames

IDs are opaque strings. Times are Unix seconds. The server derives the sender and destination
from authenticated membership; clients never supply a destination device id for routing.

1. Host sends `pair_register` → `pair_code` with `code`, `expires_at`. Only the newest code
   is valid. Convey it privately via QR, never through a log. Mobile sends `pair_claim` with
   `code`. A code expires after 5 minutes, is consumed once and is invalidated after 5 failed
   secret attempts for that code id. Requests are also limited by source IP.
2. Both receive `pair_status` with `pairing_id`, `peer_id`, `public_key` (the **peer's** key),
   `state` (`pending` or `active`), `confirmed` (this side) and, while pending, `expires_at`.
   Either may send `pair_list` → `pairs` with `pairs` (array of those fields without `v/type`).
   Use it after reconnect or to recover missed notifications. Pending claims expire in 5 minutes.
3. During pending pairing, `pair_handshake` with `pairing_id`, `payload` forwards opaque
   endpoint handshake bytes to the connected peer. Neither endpoint may send application data
   yet. Check the QR pin, authenticate the peer and compare the SAS on **both** endpoints before
   each sends `pair_confirm` with `pairing_id`. Both get updated `pair_status`. Only both
   confirmations activate the route. The relay cannot verify SAS; never trust status alone.
   `pair_handshake` remains valid on an active pairing so a resumed link can run a fresh
   endpoint handshake after splicing; it still forwards only to the connected peer.
4. Each endpoint sends `splice` with an active `pairing_id` after every connect. `splice_status`
   with `pairing_id`, `online` reports whether both sides are bound. Both are notified when the
   other joins/leaves. One connection can bind multiple independent pairings.
5. Only on an online splice, send `data` with `pairing_id`, `payload` (nonempty, unpadded
   base64url ciphertext), optional `droppable` (default false). The relay forwards the same
   logical envelope, without inspecting or storing the inner bytes. `pair_handshake` uses the
   same encoding but is always reliable. Resume from endpoint sequence numbers after a gap,
   offline error or disconnect. There is no relay backlog or delivery receipt.
6. Either sends `unpair` with `pairing_id` (also rejects pending claims) → `unpaired` with
   `pairing_id` to both. This revokes only that pairing. `device_revoke` disables the caller's
   own token, removes all its routes and closes its socket. For a lost device use admin revoke.
7. When `push` is true, mobile sends `push_register` with `push_token` (32–128 bytes of APNs
   device token as contiguous hex pairs) → `push_registered`. Host sends `push_request` with
   `pairing_id` → `push_result` with `pairing_id`, `sent` (true means APNs accepted the wake,
   not that it was delivered). Only content-free background wakes are allowed. Active splices,
   missing registrations and repeat attempts within 30 s of the last wake return `sent: false`.
   On a foreground session link the phone registers its token through the same control frame;
   the desktop requests a wake when an approval is pending and the phone is offline, and the
   phone reconnects to fetch the pending interaction.

`error` has `error` and optionally `pairing_id`. Codes: `unsupported_version` (server `v` is
required), `bad_frame`, `unauthorized`, `forbidden`, `invalid_code`, `invalid_pairing`,
`peer_offline`, `rate_limited`, `push_unavailable`, `internal`. A failed hello or incompatible
version terminates the connection (1008); invalid framing may terminate it (1003/1008/1009).
HTTP 429 before upgrade means capacity exceeded. On an abrupt close (including replacement,
slow consumer or restart) reconnect with backoff, authenticate, list and re-splice.

## Application frames (E2EE)

### Foreground sessions v1

The running desktop is the temporary host. Use **only** a dedicated session invitation
`chat1:<host-id>:<host-public-key>:<relay-code>:<secret>` delivered privately, never logged.
The invitation is one-use. On iOS, phone credentials are stored in the device-only Keychain;
the desktop stores its host credentials in the daemon's private state directory. Android currently
uses app-private storage. Both endpoints register a device identity with the relay and
generate an X25519 static key pair for the pairing; the final field is 32 random bytes
(unpadded base64url), never sent to the relay. The phone checks the host ID and public key
against the invitation. Both bind their peer's advertised key as the Noise remote static and
use the invitation secret as the PSK.

Before `pair_confirm`, exchange `Noise_KKpsk0_25519_ChaChaPoly_SHA256` via `pair_handshake`
(phone initiates, no handshake payload; PSK is the invitation secret). Prologue: the UTF-8
lines `sessions-v1`, normalized relay URL, host ID, phone ID, pairing ID separated by LF,
no final LF. The Android emulator alias `ws://10.0.2.2:port` maps to Mac loopback. Display the
first four handshake hash bytes as eight uppercase hex digits. Each user must compare and
confirm before their endpoint sends `pair_confirm`. After splicing, both first send and verify
the encrypted literal `sessions-v1:confirmed` before exchanging any app data. Relay status is
not proof of user confirmation. Noise transport uses ordered implicit counters, one message
per reliable `data` frame; reject unexpected routes, authentication failures and malformed data.

After a successful first link, each endpoint saves its credentials (relay URL, device id and
token, Noise static key pair, pairing id, peer id and key, invitation secret). The iOS phone uses
the device-only Keychain; the daemon stores its host credentials in its private state directory.
Android currently uses app-private storage. On reconnect both authenticate to the relay with
`hello` reconnect, verify the saved pairing with `splice`, and run a fresh Noise handshake over
`pair_handshake` on the active
pairing using the pinned static keys and saved PSK; no new invitation or SAS prompt is needed.
Each connection still uses fresh Noise ephemerals and transport keys: never resume or replay
transport state on a different connection. Link drops do not revoke the device; clients retry
with backoff. An `unpaired` response, `unauthorized` or `invalid_pairing` clears saved
credentials and requires a new invitation. Explicit disconnect/forget sends `device_revoke`
(or `unpair`) and clears local credentials; disposing an unpaired first-time identity is
best-effort revoked as before.

Subsequent plaintexts inside Noise are compact UTF-8 JSON, at most 60 KiB; see
[golden frames](fixtures/sessions-v1.jsonl) and [Rust types](rust/src/app.rs).

- Phone sends `{id, command}` with positive increasing IDs per link and one outstanding
  request. [Attachment uploads](#attachment-uploads) use additional reliable frames.
  Repeated/out-of-order IDs close the link without dispatch. `workspaces` returns every workspace
  currently open on the desktop and the workspace selected for the current mobile link. On startup
  or pairing the phone expands the selected workspace and any others with `collapsed: false`.
  Later snapshots preserve local disclosure choices. The `workspaces` request subscribes to the
  full directory, including empty and collapsed groups. Each entry has `id`, `name`, `collapsed`,
  `sessions` and `truncated`. Include every non-archived, non-bot session, pinned first and then
  newest first. There is no per-group row cap. The first frame carries `agent`, `agents` and a
  shared `agent_icons` map. If necessary, split a snapshot across consecutive reliable frames of
  at most 60 KiB each, with the same `reply`, `active` and `capabilities`. Continuations use null
  `agent`, empty `agents` and empty `agent_icons`. Append rows for a group that continues with
  the same ID across a frame boundary. `more: true` means keep collecting; only `more: false`
  completes the request and replaces the visible index. Discard incomplete snapshots on disconnect.
  Return `unavailable` rather than a partial index if more than 512 frames would be required.
  `select_workspace` takes a listed numeric workspace ID and returns a bounded `sessions` reply
  when opening a row in another group. It does not narrow the directory subscription.
  Changing selection updates the saved pairing selection used on desktop daemon reconnect.
  `list` returns to the selected workspace, `open` takes a numeric `session`, `new` creates one with
  an optional `agent` id from the advertised agents (default when omitted), and `send` takes the open
  `session` and nonblank `text` (up to 16 KiB). When the session is
  not idle, text-only `send` queues the prompt for dispatch after the active turn finishes
  (up to 8 queued prompts). `stop` takes the open `session` and
  interrupts its active turn, denying any pending approval first. `respond` takes the open
  `session`, the active approval `request_id`, and a `decision` (`allow_once`, `allow_always`
  or `deny`); an unknown or already resolved request returns `error` with `stale` without
  changing state. `history` takes the open `session` and the oldest loaded message `before`
  and returns an older page. `rename` sets a nonempty title; `pin` and `archive` toggle the
  session flags; `delete` removes the session. `set_model`, `set_effort` and
  `set_permission_mode` change the open session controls; unsupported values return
  `unavailable`. No arbitrary paths or tool controls. Only active Ask-capable providers in Ask
  mode are writable. Session commands remain scoped to the selected workspace, even when
  summaries for other workspaces are visible.
- Desktop sends `{reply, view}`. `reply` echoes the request ID or is zero for initial and
  changed snapshots. The mobile client scopes multiple saved desktop pairings and drafts locally.
  Workspace, session and conversation views carry `capabilities`
  (`stop`, `approvals`, `allow_always`, `queue`, `controls`, `manage`, `attachments`, `skills`);
  the phone disables
  actions whose flag is false. `sessions` carries the selectable `agents`, shows up to 96
  non-archived rows (pinned first, then most recently active), and each row has `pinned`.
  A session's `agent` is the desktop display name. Its optional `agent_id` is the stable
  provider ID. The optional `sessions.agent_icons` object maps those IDs to self-contained
  monochrome SVG markup (`currentColor`), once per distinct agent in the list, including
  read-only agents. It does not grant permission to create sessions. Icons are omitted before
  dropping rows to fit the frame budget and never sent in conversation updates. Replace the
  map on each snapshot. The phone uses `agent` for search and accessibility, not the subtitle.
  A `sessions` row may carry `last_message`, a single-line preview of the latest nonblank
  user or assistant message (first attachment name for an attachment-only prompt). The host
  collapses whitespace and sends up to 80 characters plus an optional ellipsis. Skip tools,
  thoughts and notices. Missing means no preview is available yet or it did not fit after
  rows and icons; clipping a preview does not set `truncated`. Conversation headers omit it.
  Upgrade strict v1 readers before deploying a host that sends these fields.
  The optional `updated_at_ms` on a session is its last activity in Unix milliseconds;
  missing or zero means unknown. For older hosts, an absent `attachments` capability is false.
  `sessions` also carries `workspace_count`, the number of currently open desktop workspaces.
  The value reflects the live desktop list even after the selected pairing reconnects.
  `conversation` carries structured messages (`user`, `assistant` with `streaming`,
  `thinking` with `streaming`/`duration_ms`, `tool` with
  `name`/`summary`/`status`/optional bounded `output`, `notice` with `tone`), the single
  pending `interaction` (currently `{"type":"approval","request_id","tool","summary"}` or
  null), `queued` phone prompts, `controls` (current/available model, effort options and
  permission modes), and `has_more`/`truncated` flags. The latest page is built from the tail within
  the 60 KiB frame budget with no fixed item count. An item that does not fit on an empty page is
  clipped with `truncated: true`. `history` returns an older page with its own
  `has_more`/`truncated` flags and never replaces the host's latest window. Status is
  `loading`, `idle`, `running` or `approval`. `error` carries a typed reason (`missing`,
  `read_only`, `busy`, `invalid_prompt`, `no_agent`, `stale`, `unavailable`). Snapshots exclude raw tool inputs and original attachment bytes. A replayed `user` message
  may include `thumbnails` (ordered standard-base64 JPEG previews, at most 8, each at most
  12 KiB encoded, one per trailing `[Image]` line). Omit the whole set if it does not fit;
  never send local paths. Upgrade strict v1 clients before enabling a host that sends this field.
  A tool's `summary` carries the selected action text (for example, a command or path),
  including whitespace and line breaks. Only the row header shortens this text. The action
  and output both count toward the frame budget. A step that does not fit after newer
  messages moves intact to the next history page instead of losing its beginning.

#### Slash suggestions

When `capabilities.skills` is true, the phone may request `skills` for the open, writable
`session` with a zero-based `offset` (start at zero). The `skills` reply contains `session`,
`options` (an ordered array of `{token, description, group, local}`) and `has_more`. Options are
grouped in desktop order: `local`, `agent`, then `skill`. Advance the offset by the number of
returned entries to get the next page. Pages fit the 60 KiB limit and never replace conversation
snapshots. Only complete invocation tokens and short descriptions are sent, not skill files or
their paths. Filtering is local; choosing any option only edits the draft. The phone sends the
final prompt as usual, and the desktop executes local commands using the same handler as its
composer. An absent capability means unsupported. As with `thumbnails`, update strict v1 readers
before deploying a host that advertises this field.

#### Subscription usage (quotas)

When `capabilities.quotas` is true (an absent flag means unsupported), the phone may send
`quotas` (no fields) to subscribe to the host's provider usage cards and `refresh_quotas`
(optional `provider`, a provider ID from `quota.provider`) to request an immediate refresh
of one or all providers. Neither command requires an open session and both leave the
phone's session selection unchanged; unsupported provider IDs return `error` with
`unavailable`. Usage updates are independent of the workspace/session subscription: while
connected, the daemon also pushes `View::Usage` (`reply: 0`) whenever the quota cards change,
so a phone showing the inline Home carousel receives background refreshes without disturbing
its current directory or conversation view.

A `usage` view is `{type: "usage", quotas: [...], provider_icons?, capabilities}` and fits a
single frame of at most 60 KiB (`provider_icons` is added last, bounded by the remaining
frame budget, and omitted when empty). Each card has `provider` (stable ID string such as
`claude`), optional `account` (at most 120 characters) and `plan`, `status` (`loading`,
`ready` or `error`), optional `windows`, optional typed `error` (`{"code":"not_signed_in"}`,
`unauthorized`, `no_subscription`, `unsupported_plan` with `plan_id`, `rate_limited` with
optional `retry_after_ms`, `http` with `status`, `timeout`, `network`, `invalid_response`),
and optional `updated_at_ms` / `retry_after_ms`. Never serialize credentials, tokens,
local paths or raw upstream error bodies. Each window has `id` (`five_hour`, `weekly`,
`monthly`, credits IDs or provider-specific), optional `label`, optional `used_percent`
(0–100), `used`, `limit`, `remaining`, `unit` and `resets_at_ms`. While a card refreshes
with prior data present, `status` is `loading` with the last successful windows and
`updated_at_ms` kept; a failed refresh keeps stale windows beside `error` rather than
inventing zeros. Hosts bound each refresh batch to 20 s and settle cards still `loading` after that
deadline into `timeout` (the phone also applies a 22 s local loading deadline so Home never spins
indefinitely). Providers not signed in on the desktop are omitted from `quotas`. Desktop
and phone localize labels and error copy in their own UI layers. Upgrade strict v1 readers
before enabling a host that advertises this flag.

#### Attachment uploads

A phone may upload 1–8 files to the open, idle, writable session only when the host advertises
`capabilities.attachments: true`. An absent flag means unsupported. All frames use the reliable
Noise application channel. No new relay control messages are involved.

1. For each file, send `{type: "attachment_start", meta, total}`. `meta` contains a positive
   batch-unique `id`, a base `name` (not a path), `mime`, `size` (1 byte to 10 MiB) and
   `sha256` (64 hexadecimal characters). `total` is the size divided by 24 KiB, rounded up.
2. Send `{type: "attachment_chunk", id, index, total, data}` in zero-based order. `data` is
   unpadded base64url of 24 KiB of file bytes, or the remaining bytes for the last chunk.
   Start and chunk frames do not consume command IDs or receive individual replies.
3. Submit one numbered `send_attachments` command with `session`, optional `text` (up to
   16 KiB) and `attachments` containing the same metadata. The desktop verifies completeness,
   order, sizes and hashes before dispatch. Missing or invalid data returns `invalid_prompt`;
   a busy session returns `busy` rather than queuing files.

The desktop discards staged data on completion, session navigation or link loss. Accepted
files have host-generated paths and live with the session runtime. The returned user message
includes names and sizes, not file contents. See the [wire examples](fixtures/sessions-v1.jsonl).

### Future daemon frames

TBD:

- `subscribe` (with `since_seq`) / snapshot / delta
- send prompt, stop, respond to approval (request ids, `already_resolved`)
- normalized agent events and timeline changes
- approval requests/resolutions
- session/workspace lifecycle and settings
- attachment downloads and durable storage beyond the session runtime

## Reliability and sequencing

- Reliable frames: must not be dropped; if a queue fills, the relay disconnects and the client
  resyncs.
- Droppable frames: streaming deltas marked in the envelope; may be coalesced/dropped.
- Sequence numbers live inside the encrypted payload; gap detection triggers snapshot resync.
- Default relay limits: 256 KiB per encoded message, 32 queued messages per connection,
  up to 64 live or pending pairings per device. Daemon batches deltas for 16–50 ms.

## Pairing and E2EE

Desktop invitations are displayed as QR codes encoding the pairing link
`peno://pair?v=1&relay=<relay-wss-url>&ticket=<invitation>`. The link binds the WSS URL,
the invitation and the link version; a `chat1` invitation carries the host id, host key,
one-time code and secret, while a diagnostic `test1` invitation carries the synthetic host key
and code. Clients validate the relay endpoint and invitation after scanning and treat the link
as untrusted input. The mobile app claims the `peno` URL scheme (`nsh.json` `schemes`) so
the system camera can open the link directly. Persistent device enrollment, rekeying and
background QR scanning remain open. Use the foreground session protocol above or synthetic
packets; never send plaintext app data. The disposable `apps/peno-relay-probe` diagnostic uses
synthetic identities in the desktop and mobile apps or on the same device. Its local invitation
format (`test1:<synthetic_host_key>:<code>`) is not a wire frame. The diagnostic marker and
automatic confirmations are not authentication and must never be used for real pairings. Only
diagnostic packets are exchanged.
See `docs/architecture.md` for the required trust model.

## Fixtures

`fixtures/relay-v1.jsonl` exercises the control layer. `fixtures/sessions-v1.jsonl` covers
foreground session queries and updates before encryption.
