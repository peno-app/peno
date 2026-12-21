# Protocol frames (draft)

> Status: skeleton, to be filled in during Phase 1/2 of
> [`docs/architecture.md`](../docs/architecture.md). `frames.md` is the single source of truth;
> the Rust/TS types and golden fixtures in this directory must follow this spec.

## Transport overview

- Desktop UI ↔ daemon: local IPC (`local/`, Unix domain socket / named pipe), plaintext.
- Daemon ↔ relay ↔ mobile: WSS to the relay. The relay forwards frames between a spliced
  daemon and mobile device.
- Two layers: **envelope/control** (visible to the relay) and **application** (end-to-end
  encrypted between daemon and client; never parsed by the relay).

## Versioning and handshake

- Hello frame carries protocol/control version and capabilities (for example `push`).
- Daemon and client negotiate versions; self-hosted relays may lag. Minimum-version mismatches
  must return an explicit error, not hang.
- TBD: exact version fields, capability list, close/error codes.

## Envelope and control frames

Only what the relay needs: version, type/kind, `droppable` flag, opaque routing identifiers.
No business content.

TBD:

- pairing code register (daemon) / claim (mobile)
- splice binding and device auth
- heartbeat ping/pong
- push token registration/update and push request (routing metadata + opaque payload only)
- unpair/revoke and active-splice teardown
- quota/capacity errors and close codes

## Application frames (E2EE)

Daemon ↔ client commands, events, snapshots and attachment chunks. Never parsed by the relay.

TBD:

- `subscribe` (with `since_seq`) / snapshot / delta
- send prompt, stop, respond to approval (request ids, `already_resolved`)
- normalized agent events and timeline changes
- approval requests/resolutions
- session/workspace lifecycle and settings
- attachment chunking, hashes and size limits

## Reliability and sequencing

- Reliable frames: must not be dropped; if a queue fills, the relay disconnects and the client
  resyncs.
- Droppable frames: streaming deltas marked in the envelope; may be coalesced/dropped.
- Sequence numbers live inside the encrypted payload; gap detection triggers snapshot resync.
- TBD: batching window, max frame size, per-connection queue limits.

## Pairing and E2EE

TBD: QR payload fields, SAS verification flow, handshake/keys, AEAD suite, replay protection,
rekeying, revocation. Requirements are listed in `docs/architecture.md`.

## Fixtures

TBD: golden JSON fixtures for envelope/control and application frames, exercised by Rust, Go
and TS implementations.
