# Peno Link v2 frames

> Status: Link v2 is the single wire contract for the daemon, relay and clients. There is no
> compatibility mode for earlier protocol versions or ticket formats; development state from
> earlier builds is discarded. `protocol/rust`, `protocol/ts` and `protocol/fixtures/` must
> follow this document.

## Transport overview

- Desktop UI ↔ daemon: local IPC (`daemon/src/local/`, authenticated loopback TCP with a
  per-launch token in a 0600 `endpoint.json`), newline-delimited UTF-8 JSON frames. After
  `hello`, clients send `subscribe` for `state` snapshots or `call { id, method, args }` for
  command dispatch (`call_result { id, result, snapshot }`), plus pairing controls and
  `environment` sync. Snapshots are serialized `peno_daemon::state::snapshot::StateSnapshot`
  values; shutdown is explicit. Link v2 lives inside the daemon; the desktop UI does not
  implement the relay or direct transports.
- Daemon ↔ phone: **Link v2**. Every endpoint has a persistent identity (`host_id` or
  `phone_id`) and a Noise static keypair. A phone opens one encrypted session per pairing over
  either transport:
  - **relay**: both endpoints dial `wss://<relay>/v2/ws`; the relay coordinates pairing, splices
    connections, forwards opaque frames and may send APNs wakes.
  - **direct**: the phone dials the daemon's opt-in LAN listener
    `ws://<private-ip>:<port>/v2/link`. No TLS certificate is used; Noise provides
    confidentiality and mutual authentication.
  Application frames are identical on both transports. The phone tries saved direct candidates
  first and falls back to the relay.
- Two layers: **link control** (relay control v2 or direct transport frames; the relay sees only
  envelope fields and opaque payloads) and **application frames** (end-to-end encrypted between
  daemon and client; never parsed by the relay).

## Identities and endpoints

- `host_id` / `phone_id`: 128-bit random identifiers encoded as unpadded base64url, 1–64 chars
  from `[A-Za-z0-9_-]`. The daemon creates `host_id` once per installation and stores it with its
  X25519 static keypair in private daemon state (`identity.json`, 0600). A phone creates
  `phone_id` once per installation and stores it with its static keypair in device-only Keychain
  storage on iOS or app-private storage on Android.
- Pairing: the daemon generates a random `pairing_id` (same id format), a one-time `code`
  (16–64 chars from `[A-Za-z0-9_-]`, at least 128 bits of randomness) and a 32-byte PSK `secret`
  for every invitation. Offers expire after 300 seconds and are single-use. Every `expires_at`
  field is Unix time in seconds.
- Public keys and PSKs are 32 bytes encoded as unpadded base64url (43 characters). Never log
  codes, relay tokens, PSKs, private keys or raw invitations.
- Relay endpoint: `wss://<host>[:port]/v2/ws` without userinfo, query or fragment. Plain `ws://`
  is accepted only for loopback/`localhost` or the Android emulator alias `10.0.2.2`. Path `/` is
  normalized to `/v2/ws`; `/v1/ws` is rejected.
- Direct endpoint: `ws://<host>[:port]/v2/link` without userinfo, query or fragment. The host must
  be loopback, RFC1918 private IPv4, IPv4 link-local, CGNAT `100.64.0.0/10`, IPv6
  loopback/ULA/link-local, `localhost`, or a `.local` name. Public addresses are rejected.
  Path `/` is normalized to `/v2/link`.

## Invitation link

Desktop invitations are shown as QR codes and can be copied as text. The payload is a single
URL:

```text
peno://pair?v=2&host=<host_id>&key=<host_public_key>&pairing=<pairing_id>
  &code=<code>&secret=<psk>[&relay=<relay_url>][&direct=<direct_url>...]
```

- `v` must be `2`. Unknown or duplicate fields are rejected. `direct` may repeat up to four
  times; endpoints are normalized as described above and rebuilt in canonical order
  (`v`, `host`, `key`, `pairing`, `code`, `secret`, `relay`, then `direct`).
- At least one of `relay` or `direct` must be present. `direct` is present only when LAN
  connections are enabled on the daemon.
- Only this invitation form is accepted; earlier ticket formats and invitation versions are
  rejected. The mobile app claims the `peno` URL scheme (`nsh.json` `schemes`, written to iOS
  `CFBundleURLTypes` and the Android `ACTION_VIEW` intent filter) so the system camera or any
  other QR scanner app can open the link directly and launch Peno. The in-app scanner also
  reads the same `peno://pair?v=2…` URL from a live camera preview or a photo from the library,
  parses it with the same strict `Invite::parse` validation, and ignores non-Peno QR codes.
  The whole link is secret because it carries the invitation code and PSK.

## Link session and Noise handshake

- Both transports use `Noise_KKpsk0_25519_ChaChaPoly_SHA256` with the persistent static keys and
  the invitation `secret` as pre-shared key. Every connection generates fresh ephemerals; Noise
  transport state is never resumed across connections.
- UTF-8 prologue separated by LF with no trailing LF:

  ```text
  peno-link-v2
  <relay|direct>
  <host_id>
  <phone_id>
  <pairing_id>
  ```

  The transport line binds the handshake to its transport and prevents relay/LAN reflection.
- Handshake bytes travel in relay `pair_handshake` frames or direct `handshake` frames. After
  the Noise handshake completes, each side sends a Noise-encrypted readiness literal; only after
  receiving the peer's literal do application frames flow, one per Noise transport message.
  Literals: `peno-link-v2:ready` and, for a rejected first pairing, `peno-link-v2:reject`.
- First pairing derives the SAS from the first four Noise handshake hash bytes, shown as eight
  uppercase hex digits (`XX XX XX XX`). Users compare and confirm the same code on both devices.
  Resumes authenticate with the saved static keys and PSK and show no SAS prompt.

## Pairing and resume

### Offer creation

1. The daemon creates `pairing_id`, `code`, `secret` and `expires_at` and stores a pending offer.
   It builds the invitation with the configured relay URL (when used), the direct endpoints
   advertised by its LAN listener, or both.
2. When the invitation includes a relay, the daemon registers the offer on its authenticated
   relay device connection with `offer_register { pairing_id, code, expires_at }`. The relay
   stores only a hash of the code. An invitation without a relay is direct-only.
3. The phone validates the invitation and creates or reuses its persistent `phone_id` and
   keypair. It tries the invitation's direct endpoints and mDNS-discovered endpoints first. If a
   direct candidate wins and the invitation also has a relay, the phone immediately enrolls the
   same one-time offer over the relay using the already-approved SAS (no second prompt); the
   daemon keeps the relay offer alive for this secondary enrollment. If direct cannot complete,
   the relay path is used and the direct endpoints are saved for later upgrades.

### First pairing

- **Relay path**
  1. The phone registers or reconnects its device identity on the relay (`hello`) and sends
     `pair_claim { code }`.
  2. The relay resolves the code hash to the pending offer, creates a pending pairing that binds
     the offer's `host_id` and the calling `phone_id`, and sends `pair_status` with
     `state: "pending"` and the peer's device id/key to both endpoints. The daemon matches the
     claimed `pairing_id`/`host_id` to its local offer.
  3. The phone starts the Noise KKpsk0 handshake. Handshake bytes are forwarded through
     `pair_handshake`. The daemon pins the phone's public key from `pair_status`.
  4. Both endpoints show the SAS. Each user confirms locally; the endpoint then sends
     `pair_confirm { pairing_id }`. The relay marks the pairing active after both confirmations
     and notifies both endpoints. Active pairings may `splice`; after splicing, run a fresh Noise
     handshake if needed, exchange `peno-link-v2:ready`, and continue.
- **Direct path**
  1. The phone connects to `ws://<lan-ip>:<port>/v2/link` and sends
     `hello { host_id, pairing_id, mode: "pair" }`. The daemon echoes `hello` or replies `error`.
  2. The phone sends `pair_claim { code, phone_id, public_key }`. The daemon validates the code,
     expiry, attempt limit, `host_id` and `pairing_id`, and pins the phone's public key.
  3. Noise handshake bytes travel in `handshake` frames. Both endpoints show the SAS. After local
     confirmation each side sends the encrypted `peno-link-v2:ready`; a rejected SAS sends the
     encrypted `peno-link-v2:reject` and closes. Direct transport has no `pair_confirm` frame.
- One primary candidate activates the pairing connection. When direct wins, the daemon keeps the
  relay offer available for the phone's secondary enrollment on the same approved SAS, merges the
  relay route credential into the saved pairing, and drops the extra relay handshake channel. The
  primary route stays direct. When relay wins, other attempts are cancelled and the saved profile
  carries the invitation's direct endpoints for later direct upgrades.
- Codes are single-use across all paths and pending attempts expire. Both sides persist the pairing,
  bound workspace and candidate endpoints.
- An invitation without a relay, or a pairing whose secondary relay enrollment fails, is
  direct-only: it can connect on the LAN but has no relay fallback or push notifications until it is
  paired again through a relay.

### Resume

- Candidate order: last successful direct endpoint, other saved/invitation direct endpoints,
  mDNS-discovered endpoints, manual/CGNAT endpoints, then the relay.
- Direct resume: send `hello { host_id, pairing_id, mode: "resume" }`, run Noise KKpsk0 with the
  saved keys and PSK, exchange `peno-link-v2:ready`, then application frames.
- Relay resume: `hello` reconnect with the device token, `splice { pairing_id }`, run a fresh
  Noise handshake through `pair_handshake` on the active pairing, exchange
  `peno-link-v2:ready`, then application frames.
- Each endpoint keeps at most one active session per pairing. A new authenticated session
  replaces the previous one for that pairing. Link loss never revokes the pairing; clients retry
  with backoff. `unpaired`, `unauthorized`, `invalid_pairing` or `device_revoke` handling clears
  saved credentials for that pairing and requires a new invitation.
- Connection selection: direct candidates are tried with a short bounded timeout (about 600 ms
  in total), then the relay. Reconnect backoff doubles from 500 ms to at most 4 seconds after
  each failed attempt. Foreground return resets the order. Switching transports re-requests the
  visible snapshot; pending mutations are not replayed.

## Relay control v2

Connect to `wss://<relay>/v2/ws` without URL credentials. Each WebSocket text message is one
UTF-8 JSON object with `v: 2` and `type`. Fields are strict: unknown, duplicate or null fields
are rejected, except that optional fields may be omitted and legacy `data` `droppable` may be
`true` (ignored). Send one control request at a time; responses and forwarded frames may interleave.

The first frame, within 10 s, must be one of:

- Registration: `hello` with `role` (`host` or `mobile`), `device_id`, `public_key` (32 bytes
  unpadded base64url) and optional `name` (at most 64 bytes). `device_id` is the persistent
  `host_id` or `phone_id`. The relay stores the public key and returns a random bearer `token`.
  A new `device_id` claims that identity; reusing an existing id with a different key returns
  `device_conflict`.
- Reconnect: `hello` with `device_id` and secret `token` only.

Hosts persist the bearer token as soon as registration succeeds (not only after
pairing completes). If reconnect fails with `unauthorized`, a host retries fresh
registration on a new socket. If fresh registration for an already-stored host
`device_id` fails with `device_conflict` (for example after losing the local token),
the host generates a new `device_id`/keypair and registers that instead; existing
pairings bound to the old host id must be paired again. Relays do not recover lost
bearer tokens.

`welcome` returns `device_id`, `role`, `push` (boolean capability) and `token` (registration
only). Save the token in app-private storage; never log it. The token authenticates this device
to the relay, not the peer's identity. A new authenticated connection replaces the previous
socket for that device. Each device has one live socket; one host socket may splice multiple
pairings concurrently.

Requests and responses (all wrapped in the `v: 2` envelope):

1. `offer_register { pairing_id, code, expires_at }` (host) → `offer_registered { pairing_id,
   expires_at }`. The relay stores a code hash and associates the offer with the host device.
   Only one live offer exists per `pairing_id`; offers expire after 300 seconds.
2. `pair_claim { code }` (mobile) → both endpoints receive `pair_status` for the pending pairing
   created from the matching offer. A code is consumed once and has at most 5 failed secret
   attempts per code handle; claims are also rate-limited by source IP.
3. `pair_status` carries `pairing_id`, `peer_id`, `public_key` (the peer's device id and key),
   `confirmed` (whether the **receiving endpoint** has confirmed), and state: `pending` with
   `expires_at`, or `active` without it. `pair_list {}` → `pairs { pairs: [...] }` reports the
   same fields for every live pairing of the caller.
4. During a pending pairing, `pair_handshake { pairing_id, payload }` forwards opaque endpoint
   handshake bytes to the connected peer. `pair_handshake` also remains valid on an active
   pairing for the fresh Noise handshake after reconnect. Neither endpoint sends application data
   before the pairing is ready.
5. Each endpoint sends `pair_confirm { pairing_id }` only after its user confirms the SAS. Both
   confirmations activate the pairing; pending expiry is cleared and both receive the active
   `pair_status`. Relay status alone never proves user confirmation.
6. Each endpoint sends `splice { pairing_id }` after every connection. Only active pairings may
   splice. `splice_status { pairing_id, online }` reports whether both sides are bound; both are
   notified when the other joins or leaves.
7. Only on an online splice, send `data { pairing_id, payload }`. `payload` is a nonempty
   unpadded base64url Noise transport ciphertext. Every `data` frame is reliable and must be
   delivered and decrypted in stream order: Noise `TransportState` nonces advance per message,
   so dropping or skipping one ciphertext makes every subsequent message fail AEAD. Senders
   omit `droppable`; a legacy peer may still send `droppable: true`, which receivers and the
   relay must ignore. The relay forwards the logical envelope unchanged without inspecting or
   storing the inner bytes. `pair_handshake` uses the same encoding and is also reliable. After
   a suspected gap, offline error or disconnect, reconnect and re-run the Noise handshake
   (then re-request snapshots); there is no relay backlog, sequence skip or delivery receipt.
8. `unpair { pairing_id }` cancels a pending offer/pairing or revokes an active pairing;
   the requester receives `unpaired { pairing_id }`, and an active peer is also notified.
   `device_revoke {}` disables the caller's token, removes its pairings and closes its socket.
9. When `push` is true, the phone sends `push_register { push_token }` (64 hex characters) →
   `push_registered`. The host sends `push_request { pairing_id }` → `push_result { pairing_id,
   sent }`; `sent` means APNs accepted a content-free wake, not that it was delivered. Active
   splices, missing tokens, inactive pairings and repeat attempts within 30 seconds of the last
   wake return `sent: false`. The host does not request a wake while a direct session for that
   pairing is active.

`error` carries `error` and optionally `pairing_id`. Codes: `unsupported_version` (server `v` is
required), `bad_frame`, `unauthorized`, `forbidden`, `invalid_code`, `invalid_pairing`,
`device_conflict`, `peer_offline`, `rate_limited`, `push_unavailable`, `internal`. A failed hello
or incompatible version closes the connection (1008); invalid framing may close it
(1003/1008/1009). On an abrupt close (including replacement, slow consumer or restart), reconnect
with backoff, authenticate, list and re-splice. Limit each connection's send queue as before:
`data` and `pair_handshake` frames are never silently dropped or coalesced, and queue overflow
disconnects the slow peer for reconnect and resync. Defaults: 256 KiB per encoded message, 32
queued messages per connection, at most 64 live or pending pairings per device.

## Direct transport

The daemon starts the direct listener only when LAN connections are enabled (opt-in, off by
default), on TCP port `6769` unless configured. Only while enabled it advertises
`_peno._tcp` over mDNS with TXT fields `host_id`, `port`, `v=2` and display name; it never
advertises secrets. Phones authenticate candidates with the Noise handshake, not by trusting
discovery. The listener accepts connections only from private/loopback/CGNAT peer addresses,
rejects browser `Origin` headers, limits concurrent incomplete handshakes per IP and globally,
and drops idle or out-of-order connections.

Connect to `ws://<lan-ip>:<port>/v2/link`. Every WebSocket text message is one strict UTF-8 JSON
object with `v: 2` and `type`:

1. The phone's first frame within 5 s is `hello { host_id, pairing_id, mode }`, where `mode` is
   `pair` or `resume`. The daemon echoes `hello { host_id, pairing_id, mode }` if it accepts the
   pairing id and host id, or sends `error`.
2. In `pair` mode only, before the Noise handshake, the phone sends `pair_claim { code, phone_id,
   public_key }`. The daemon validates the pending offer and pins the phone key.
3. Both sides exchange Noise handshake bytes in `handshake { payload }` frames (nonempty
   base64url, at most 256 decoded bytes). After the handshake completes, the first decrypted
   `data` payload from each side is `peno-link-v2:ready` or `peno-link-v2:reject` (see Pairing
   and resume). The encrypted readiness literal is required in both directions before
   application frames; for a rejected first pairing the rejecting side closes after sending it.
4. `data { payload }` carries one Noise transport ciphertext (base64url), decrypted payload at
   most 60 KiB. Application frames are the compact UTF-8 JSON values specified below, one per
   Noise message.
5. Either side may send `error { error }` using the error codes above; the peer closes after
   reporting it. Invalid frame order, an unpaired `pairing_id`, a wrong code/key/PSK, or a
   connection for a revoked pairing closes the connection without dispatching application
   frames.

## Application frames

The application frame set is shared by both transports and carried inside Noise. See the
[golden frames](fixtures/app-v2.jsonl) and [Rust types](rust/src/app.rs).

Phone sends `{id, command}` with positive increasing IDs per link and one outstanding request.
[Attachment uploads](#attachment-uploads) use additional reliable frames. Repeated/out-of-order
IDs close the link without dispatch. After the session is ready the phone also sends
`{type: "device_info", name, model?, os?, os_version?}` once per connection so the desktop can
show the phone's display name and device details. `name` is trimmed to at most 64 characters;
`model`, `os` and `os_version` are optional, trimmed, and at most 64, 32 and 32 characters
respectively. Older clients omit the optional fields. The frame needs no reply and is not tied
to a command ID. `device_info` always describes the system default device identity; when the
host advertises `capabilities.device_name`, the phone sends
`{type: "set_device_name", name}` (or `name: null` to restore the default) once after receiving
capabilities and again after every local change. `name` is trimmed to at most 64 characters and
blank/null clears the custom name. Hosts without the capability reject unknown phone frames, so
clients must not send `set_device_name` unless it was advertised; older daemons only keep
upgrading the default name from legacy `device_info` frames. The phone may send `{type: "unpair"}` on the active encrypted session to end the
pairing from its side: the desktop removes the pairing locally and on the relay, closes the
session and stops reconnecting. The frame needs no reply; the phone closes after sending it.
`workspaces` returns every non-bot workspace currently open on
the desktop and the workspace currently selected on the link. Pairing does not bind a workspace:
`active` is the first open workspace until the phone selects another, or 0 when none is open. On
first load the phone expands only the active workspace; disclosure state is local to the phone,
and later snapshots preserve local disclosure choices. The `workspaces` request subscribes to the
full directory, including empty groups. Each entry has `id`, `name`, optional `icon`, `sessions`
and `truncated`. `icon` is either `{"kind":"builtin","id":"folder|terminal|rocket|star|bolt|book|cube|heart"}`
or `{"kind":"image","hash":"<sha256>"}` for a content-addressed 64×64 PNG thumbnail.
`rename_workspace { workspace, name }` sets the display name; a null or blank name restores the
folder name, and names are trimmed to 80 characters. `set_workspace_icon { workspace, icon }
selects a built-in icon; null restores the default folder icon. `set_workspace_icon_image
{ workspace, attachment }` consumes a phone-uploaded image attachment and sets it as the workspace
icon. `refresh_workspace_icon { workspace }` asks the daemon to fetch the repository owner avatar
from the workspace's GitHub `origin`; the daemon caches the image and pushes the updated workspace
view when ready. `load_workspace_icon { workspace, hash }` returns
`workspace_icon { workspace, hash, mime, data }` containing the base64 64×64 PNG for that hash;
this only reads the daemon's local thumbnail cache and never contacts GitHub. `remove_workspace
{ workspace }` removes a non-bot workspace from the list without deleting its folder or session
histories. Workspace changes return the refreshed `workspaces` view.
Include every non-archived, non-bot session, pinned first and then newest first. There is no
per-group row cap. The first frame carries `agent` and `agents` (every selectable agent, even
without a session). If necessary, split a snapshot across consecutive reliable frames of at most
60 KiB each, with the same `reply`, `active` and `capabilities`. Continuations use null `agent`
and empty `agents`. Append rows for a group that continues with the same ID across a frame
boundary. `more: true` means keep collecting; only `more: false` completes the request and
replaces the visible index. Discard incomplete snapshots on disconnect. Return `unavailable`
rather than a partial index if more than 512 frames would be required. Interleaved non-directory
views or replies for other requests pass through without disturbing an assembly in progress. A
complete unsolicited (`reply: 0`) snapshot or a new `more: true` stream supersedes an unfinished
assembly; a malformed continuation (wrong `active`, empty `workspaces`, or frame budget exceeded)
discards partial state and triggers a fresh directory request rather than a disconnect.

`select_workspace` takes a listed numeric workspace ID and returns a bounded `sessions` reply when
opening a row in another group. It does not narrow the directory subscription. Selection is kept in
host memory across reconnects on the same daemon and resets to the first open workspace after a
daemon restart. `list` returns to the selected workspace, `open` takes a numeric `session`, `new`
creates one with an optional `agent` id from the advertised agents (default when omitted) and an
optional `workspace` id selecting an existing open non-bot workspace on the host (the link's selected
workspace when omitted or null). `new` with `workspace` verifies the target workspace still exists
and is non-bot (returning `error` with `missing` otherwise, without changing the link's selected
workspace), creates the session there, makes that workspace the link's selected workspace, and opens
and returns its `conversation` view; the desktop window's own active workspace is not changed. The
phone omits `workspace` when creating in the link's current workspace, so that path stays compatible
with older daemons; older daemons reject `new` frames carrying `workspace` (`deny_unknown_fields`), so
upgrade the daemon and mobile app together for cross-workspace creation. `new` may also be sent
repeatedly on an untouched draft to switch its agent or workspace: the host reuses or replaces the
workspace's empty draft and returns the resulting `conversation` with the new session. A session row
carries `draft: true` when it is an untouched draft with no user message yet (omitted otherwise);
the phone shows workspace and agent selectors on that draft's initial chat page and hides them once
the first message is sent or the draft is no longer untouched. `send` takes the open
`session` and nonblank `text` (up to 16 KiB). When the session is not idle,
text-only `send` queues the prompt for dispatch after the active turn finishes (up to 8 queued
prompts, shared with desktop queue actions and including attachment prompts). `withdraw_queued`
takes the open `session` and a queue `id`, removes a text-only entry, and returns a `queued_draft`
view (`session`, `id`, `text`) so the phone can place it back in the composer; attachment entries
return `unavailable`. `remove_queued` deletes one queue entry and returns the updated
`conversation`; `promote_queued` sends or steers an entry now and returns the updated
`conversation`. `stop` takes the open `session` and interrupts its active turn, denying any
pending approval first; it also pauses a non-empty queue so nothing is automatically sent after
stopping. `resume_queue` clears that pause and returns the updated `conversation`; any new prompt
sent or queued from the phone or desktop also clears it. `respond` takes the
open `session`, the active approval `request_id`, and a `decision` (`allow_once`, `allow_always`
or `deny`); an unknown or already resolved request returns `error` with `stale` without changing
state. `history` takes the open `session` and the oldest loaded message `before` and returns an
older page. `rename` sets a nonempty title; `pin` and `archive` toggle the session flags;
`delete` removes the session. `set_model`, `set_effort` and `set_permission_mode` change the open
session controls; unsupported values return `unavailable`. `refresh_models` asks the host to
re-check the open session's provider model catalog (`force` bypasses cache TTL/backoff); the
updated controls arrive in the reply or a later snapshot. No arbitrary paths or tool controls.
`writable` reflects whether the session's agent is enabled and available on the host, independent
of turn status or tool approval mode. The host offers the same agents for `new` as the desktop,
including agents without a permission selector. Prompts use the session's current permission mode;
they do not switch it to `ask`. An unavailable agent leaves history readable but returns `read_only`
for sends, skills and permission mode changes. Session commands remain scoped to the selected
workspace, even when summaries for other workspaces are visible, except `new` with an explicit
`workspace`, which targets and selects that workspace before opening the new session.

Desktop sends `{reply, view}`. `reply` echoes the request ID or is zero for initial and changed
snapshots. The mobile client scopes multiple saved desktop pairings and drafts locally.
Workspace, session and conversation views carry `capabilities` (`stop`, `approvals`,
`allow_always`, `queue`, `queue_actions`, `controls`, `manage`, `attachments`, `skills`,
`quotas`, `latency`, `device_name`); the
phone disables actions whose flag is false and only samples latency when `latency` is true.
`queue_actions` gates per-entry queue edit/remove/promote and the Resume control; older daemons
omit it and encode `queued` as read-only display strings, which the phone still accepts. `sessions` carries the selectable `agents`, shows up to 96
non-archived rows (pinned first, then most recently active), and each row has `pinned`. A
session's `agent` is the desktop display name. Its optional `agent_id` is the stable provider ID.
Provider icons are client presentation assets and never travel in Link v2 application frames:
`workspaces`, `sessions` and `usage` omit `agent_icons` and `provider_icons`, and strict readers
reject frames carrying them. Upgrade daemon and mobile together for this app-frame revision.
Clients resolve bundled marks from `agent_id`, `AgentOption.id` or `ProviderQuota.provider` (with
an exact display-name fallback when `agent_id` is absent) and draw a local fallback for unknown
IDs. Bounded `sessions` replies prioritize rows and then previews. The phone uses `agent` for
search and accessibility, not the subtitle. A `sessions` row may carry
`last_message`, a single-line preview of the latest nonblank user or assistant message (first
attachment name for an attachment-only prompt). The host collapses whitespace and sends up to 80
characters plus an optional ellipsis. Skip tools, thoughts and notices. Missing means no preview
is available yet or it did not fit after rows; clipping a preview does not set
`truncated`. Conversation headers omit it. The optional `updated_at_ms` on a session is its last
activity in Unix milliseconds; missing or zero means unknown. An absent `attachments` capability
is false. `sessions` carries `workspace_count`, the number of currently open desktop
workspaces; it is omitted when zero and decoders default a missing value to 0. The value
reflects the live desktop list even after the selected pairing reconnects.

`conversation` carries structured messages (`user`, `assistant` with `streaming`, `thinking` with
`streaming`/`duration_ms`, `tool` with `name`/`summary`/`status`/optional bounded `output`,
`notice` with `tone`; a model-switch divider is an `info` notice whose text is two U+2063
characters followed by `old → new`, which current phones draw as a divider and older phones show
as that text), the single pending `interaction` (currently
`{"type":"approval","request_id","tool","summary"}` or null), `queued` entries waiting for the
next turn as `{id, text}` objects (optional `attachment_count` when nonzero; `text` is the
display text or attachment names, shared desktop/phone queue), optional `queue_paused: true` when
Stop paused a non-empty queue, optional `can_steer: true` when the active provider can take a
mid-turn message now, optional `steering_id` naming the queue entry with a pending steer
acknowledgement (its row locks edit/remove/promote with a steering state), and optional
`steer_interrupts: true` when steering interrupts the current reply instead of injecting into it
(all omitted when false/absent), `controls`
(current/available model, effort options and permission modes), and `has_more`/`truncated` flags.
The latest page is built from the tail within the 60 KiB frame budget with no fixed item count.
An item that does not fit on an empty page is clipped with `truncated: true`. `history` returns
an older page with its own `has_more`/`truncated` flags and never replaces the host's latest
window. Status is `loading`, `idle`, `running` or `approval`. `error` carries a typed reason
(`missing`, `read_only`, `busy`, `invalid_prompt`, `no_agent`, `stale`, `unavailable`). Snapshots
exclude raw tool inputs and original attachment bytes. A replayed `user` message may include
`thumbnails` (ordered standard-base64 JPEG previews, at most 8, each at most 12 KiB encoded, one
per trailing `[Image]` line). Omit the whole set if it does not fit; never send local paths.
Upgrade strict app-frame readers before a daemon sends these optional fields. A tool's `summary`
carries the selected action text (for example, a command or path), including whitespace and line
breaks. Only the row header shortens this text. The action and output both count toward the frame
budget. A step that does not fit after newer messages moves intact to the next history page
instead of losing its beginning.

### Host display name

After a link becomes ready and whenever the desktop's display name changes, the host sends
`{type: "host_name", name}` as a host-to-phone frame parallel to `Update`, never wrapped in a
`View`. `name` is trimmed to at most 64 characters and is the name shown on the desktop Remote
connection page: the user-set desktop name when present, otherwise the computer's system name.
The phone may store it with the saved pairing and use it as that desktop's default label until
the user sets a phone-local alias. Older strict clients reject unknown host events, so upgrade
daemon and mobile together for this frame.

### Link latency probing

When `capabilities.latency` is true, the phone may send out-of-band reliable frames inside the
Noise session while connected. Neither frame consumes a command ID or the single outstanding
request slot. `{type: "ping", id}` carries a positive probe ID that increases per connection. The
host answers immediately with `{type: "pong", id}` — a host-to-phone frame parallel to `Update`,
never wrapped in a `View` — without dispatching through the session engine. The phone times the
round trip with its own monotonic clock, so the measurement needs no clock synchronization
between endpoints. It covers the active transport end to end (LAN direct or relay) plus link
scheduling.

The phone sends `{type: "latency_report", rtt_ms}` with the integer millisecond median it
currently displays (last five valid samples). The host records it only when `rtt_ms <= 60000`,
updates the paired device row, and clears the value on disconnect, reconnect or transport switch;
it is not persisted. Larger values and blank reports leave the stored value unchanged. Clients
hide values older than 15 seconds. A missing capability means unsupported; strict app-frame
readers must be upgraded together before a host advertises `latency`.

### Slash suggestions

When `capabilities.skills` is true, the phone may request `skills` for the open, writable
`session` with a zero-based `offset` (start at zero). The `skills` reply contains `session`,
`options` (an ordered array of `{token, description, group, local}`) and `has_more`. Options are
grouped in desktop order: `local`, `agent`, then `skill`. Advance the offset by the number of
returned entries to get the next page. Pages fit the 60 KiB limit and never replace conversation
snapshots. Only complete invocation tokens and short descriptions are sent, not skill files or
their paths. Filtering is local; choosing any option only edits the draft. The phone sends the
final prompt as usual, and the desktop executes local commands using the same handler as its
composer. An absent capability means unsupported. As with `thumbnails`, update strict app-frame
readers before a daemon advertises this field.

### Subscription usage (quotas)

When `capabilities.quotas` is true (an absent flag means unsupported), the phone may send
`quotas` (no fields) to subscribe to the host's provider usage cards and `refresh_quotas`
(optional `provider`, a provider ID from `quota.provider`) to request an immediate refresh of one
or all providers. Neither command requires an open session and both leave the phone's session
selection unchanged; unsupported provider IDs return `error` with `unavailable`. Usage updates
are independent of the workspace/session subscription: while connected, the daemon also pushes
`View::Usage` (`reply: 0`) whenever the quota cards change, so a phone showing the inline Home
carousel receives background refreshes without disturbing its current directory or conversation
view.

A `usage` view is `{type: "usage", quotas: [...], capabilities}` and fits a single frame of at
most 60 KiB. Each card has `provider` (stable ID string such as `claude`),
optional `account` (at most 120 characters) and `plan`, `status` (`loading`, `ready` or `error`),
optional `windows`, optional typed `error` (`{"code":"not_signed_in"}`, `unauthorized`,
`no_subscription`, `unsupported_plan` with `plan_id`, `rate_limited` with optional
`retry_after_ms`, `http` with `status`, `timeout`, `network`, `invalid_response`), and optional
`updated_at_ms` / `retry_after_ms`. Never serialize credentials, tokens, local paths or raw
upstream error bodies. Each window has `id` (`five_hour`, `weekly`, `monthly`, credits IDs or
provider-specific), optional `label`, optional `used_percent` (0–100), `used`, `limit`,
`remaining`, `unit` and `resets_at_ms`. While a card refreshes with prior data present, `status`
is `loading` with the last successful windows and `updated_at_ms` kept; a failed refresh keeps
stale windows beside `error` rather than inventing zeros. Hosts bound each refresh batch to 20 s
and settle cards still `loading` after that deadline into `timeout` (the phone also applies a 22 s
local loading deadline so Home never spins indefinitely). The daemon only publishes loading cards
for known accounts, never the full selection. A signed-out provider is omitted; a configured
account with a failed usage check remains as `error`. Neither the optional `account` label nor
the list of launchable agents determines card membership. The desktop-only snapshot flag
`quota_refreshing` (default false) covers discovery even with no cards. Desktop and phone localize labels and error copy in their own UI
layers. Upgrade strict app-frame readers before a daemon advertises this flag.

### Attachment uploads

A phone may upload 1–8 files to the open, idle, writable session only when the host advertises
`capabilities.attachments: true`. An absent flag means unsupported. All frames use the reliable
Noise application channel. No new relay control messages are involved.

1. For each file, send `{type: "attachment_start", meta, total}`. `meta` contains a positive
   batch-unique `id`, a base `name` (not a path), `mime`, `size` (1 byte to 10 MiB) and `sha256`
   (64 hexadecimal characters). `total` is the size divided by 24 KiB, rounded up.
2. Send `{type: "attachment_chunk", id, index, total, data}` in zero-based order. `data` is
   unpadded base64url of 24 KiB of file bytes, or the remaining bytes for the last chunk. Start
   and chunk frames do not consume command IDs or receive individual replies.
3. Submit one numbered `send_attachments` command with `session`, optional `text` (up to 16 KiB)
   and `attachments` containing the same metadata. The desktop verifies completeness, order,
   sizes and hashes before dispatch. Missing or invalid data returns `invalid_prompt`; a busy
   session returns `busy` rather than queuing files.

The desktop discards staged data on completion, session navigation or link loss. Accepted files
have host-generated paths and live with the session runtime. The returned user message includes
names and sizes, not file contents. See the [golden frames](fixtures/app-v2.jsonl).

### Future daemon frames

TBD:

- `subscribe` (with `since_seq`) / snapshot / delta
- send prompt, stop, respond to approval (request ids, `already_resolved`)
- normalized agent events and timeline changes
- approval requests/resolutions
- session/workspace lifecycle and settings
- attachment downloads and durable storage beyond the session runtime

## Reliability and sequencing

- Reliable frames: `data` (Noise ciphertext) and `pair_handshake` frames must never be dropped;
  if a queue fills, the relay disconnects the slow peer and the client reconnects and resyncs.
- No wire droppable frames: outer envelopes never mark Noise session data as droppable. If
  coalescing or delta-dropping is used, it happens inside the encrypted application payload or
  before encryption, never by dropping Noise `TransportState` messages on the wire.
- Sequence numbers are the Noise transport nonces (and any inner application sequence); an outer
  frame gap desynchronizes Noise decryption, so recovery is a fresh connection + Noise handshake
  followed by snapshot resync.
- Daemon batches deltas for 16–50 ms.
- Link v2 does not store messages or replay mutations. A reconnect re-authenticates, splices,
  re-runs endpoint authentication, and re-requests snapshots through application commands.

## Security and trust model

- The invitation pins the daemon's static key and carries a per-pairing PSK; the phone pins the
  host key from the invitation on every transport. The daemon pins the phone key from the claim
  and both users confirm the SAS on first pairing. This stops the relay or a LAN attacker from
  impersonating either endpoint.
- Relay path: the relay sees device ids, pairing ids, timing, sizes and connection metadata;
  it cannot decrypt application frames or read the PSK. Direct path: traffic stays on the LAN or
  private network and is still encrypted by Noise; mDNS advertises only host id, port, version
  and display name. A spoofed discovery record can trigger a failed dial but cannot complete the
  pinned Noise handshake.
- Relay tokens, pairing codes, PSKs and private keys are never put in URLs, logs or application
  frames. The invitation URL itself is secret.
- Revocation: `unpair`/`device_revoke` remove relay routes and tokens; daemon revocation closes
  matching direct sessions too. An active session carries the encrypted `unpair` application frame
  over both transports, so a phone-initiated unpair reaches the desktop over relay or direct LAN
  alike. Lost phone = revoke the device on the relay and remove the
  pairing on the daemon; direct-only pairings are revoked locally on the daemon. A direct-only
  pairing removed while offline on one side cannot notify the other; its desktop row remains
  until removed there.

## Fixtures

- `fixtures/relay-v2.jsonl` — relay control v2 requests, responses and forwarded frames.
- `fixtures/direct-v2.jsonl` — direct transport frames.
- `fixtures/invite-v2.txt` — canonical invitation links (online relay + direct, offline direct).
- `fixtures/app-v2.jsonl` — application queries, updates, history and attachment frames.
