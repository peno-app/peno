# Peno connectivity and route design

Status: the routing and pairing pieces below marked **implemented** are in the current client,
daemon and link library; the broker/route-session protocol refactor is the next step. The design
separates durable pairing trust from the route used to reach the host so a LAN pairing cannot lose
its relay fallback and a network switch cannot strand a paired phone.

## Goals

- Pair once, then connect from any network: LAN when reachable, official or self-hosted relay otherwise.
- Prefer the local path for pairing when available without losing relay credentials or push.
- Keep one logical session across route changes; never replay in-flight mutations.
- Verify every route as the expected host before sending credentials; keep relays blind forwarders.

## Reference patterns distilled

Four open-source client/server designs in the workspace references were reviewed. Their reusable
patterns, without product names:

- **Identity is independent of the route.** A host keeps a stable id across restarts and address
  changes. A route is an address plus credentials; the app protocol is the same over every route.
- **Explicit, ranked route set.** Route kinds (loopback, LAN, private/tailnet, public, SSH, relay)
  have priorities and can be reordered; a host advertises LAN/tailnet routes while reachable through
  a cloud route. Connect using the last working route, then open a better route beside the live
  session and cut over only after the new connection is authenticated and ready.
- **Pair by racing candidates, then provision fallback through the winner.** Direct and relay pairing
  candidates race; direct wins an exact tie. After either wins, the secure session requests host RPC
  to provision relay resume credentials and route endpoints, then saves both. Fallback enrollment
  does not depend on which transport won the SAS race.
- **Rotation-friendly relay credentials.** Relay resume tokens carry version, expiry and grace/pending
  slots; explicit refusal advances to the next credential; a region director/cell split can re-home a
  host without re-pairing.
- **Logical session over physical paths.** Subscriptions and request generations live above the
  transport; migration authenticates the new path, moves subscriptions, and closes the old one. Reads
  can resubscribe; mutations are never automatically replayed and may report delivery unknown.
- **Network-aware path choice and hysteresis.** Remember the last good path per network fingerprint
  (Wi-Fi subnet vs cellular); skip LAN probing on cellular; upgrade relay to direct only after
  consecutive verified faster probes with a failure/fallback dwell; ties keep the path stable.
  Foregrounding probes the live connection before replacing it; background suspends probes.
- **Dual-path fallback can be explicit and reliable.** A persistent control/signaling channel plus
  direct data channels with sequence/ack/dedup lets pending sends move to direct and fall back to
  relay without duplication; direct paths may be retained for a bounded grace during signaling loss.
- **mDNS relocation requires host proof.** Discovery is a hint; a nonce challenge plus an HMAC proof
  bound to the saved token and candidate origin must pass before a saved address is relocated.
- **One retry owner and explicit lifecycle.** A per-host supervisor owns backoff, offline/auth waits,
  network/lifecycle wakeups and route changes; foreground probes first, failed/silent probes replace;
  in-flight calls are marked result unknown rather than resent.

## Current implementation (implemented)

- **Direct-preferred pairing with relay provisioning.** An invitation with both direct endpoints and a
  relay first tries direct candidates. If direct wins, the phone completes the SAS once, then
  enumerates the same one-time offer over the relay with an automatic confirmation; the host keeps the
  relay offer alive, merges the relay URL/token into the saved profile, and keeps the direct
  connection active. If direct is unreachable, relay pairing wins and direct endpoints are saved. If
  the relay is unreachable during secondary enrollment, direct pairing still succeeds (bounded wait)
  and remains direct-only. Invitations without a relay remain direct-only.
- **Both sides agree on secondary enrollment outcome.** After the secondary relay attempt, the phone
  sends `pairing_status { relay_bound }` over the direct pairing channel before returning to the app;
  the host waits for that status (not a fixed timeout) before finalizing credentials or dropping the
  relay offer. This prevents a slow relay (for example >4 s over a real WAN) from leaving the host with
  relay credentials while the phone has already returned a direct-only profile.
- **Phone relay identity preflight.** Before direct pairing starts on an invitation with a relay, the
  phone ensures it has a valid relay bearer token. A stale token falls back to fresh device
  registration; if the relay still holds an old registration for the same device id, the phone rotates
  its identity before either pairing path begins, so direct and secondary relay enrollment use the same
  phone identity. Relay network failure is bounded and falls back to direct-only without blocking LAN
  pairing.
- **Reconnect route ordering.** Resume tries saved/last successful direct endpoints and mDNS first,
  then the relay. Network state from the platform is consulted: on cellular the phone skips LAN
  candidates and dials the relay immediately; a network change wakes a waiting reconnect.
- **Live route upgrade.** A live relay session probes saved direct routes while foreground and idle;
  when direct authenticates, the host replaces its relay link with the direct link and the phone
  swaps channels and re-requests the visible snapshot without rebuilding app state. Failed probes
  retry after a dwell; network arrival triggers a probe sooner.
- **Fast path-loss detection.** The host watches relay handshake activity for the paired phone while a
  direct link is active, so the phone's first relay attempt immediately ends the stale direct link.
  The phone fails a direct link on the cellular network transition (500 ms poll), fails a silent link
  after the latency probe's 3 s deadline, and retries relay promptly instead of waiting for a TCP
  retransmit timeout. In simulator testing, turning LAN access off moved the session to relay in about
  0.8 s; returning to LAN upgrades on the next direct probe (immediately on a real network change).
- **Relay resume robustness.** Shared-relay handshakes ignore duplicate splice status frames, buffer a
  handshake that arrives before the host route exists, and resume by sending a fresh splice before
  the Noise handshake. This removes the stale host binding race that previously broke cellular
  fallback.
- **No mutation replay.** Reconnect re-requests directory/conversation snapshots; pending sends are
  not replayed by the transport loop.

## Next step: route-set and relay route-session refactor

The current wire still carries the v2 pairing/splice model internally, so the following remains a
planned protocol cleanup (link v3) rather than partially emulated:

1. Separate pairing trust (host/device ids, static keys, permissions, revocation epoch) from the
   route set stored under it.
2. Replace persistent per-pairing relay splice binding with leased, ephemeral route sessions:
   `route_open` (host), `route_join` (phone), `route_ready` (both attached), `route_close`, explicit
   expiry/epoch; stale joins return `route_gone` rather than a false online status. Relay control
   becomes a broker (credentials, rotation, optional region director) and the data path only forwards
   opaque encrypted frames for active route sessions.
3. Add signed route descriptors with kind/priority/expiry/capabilities and authenticated pushes of
   route updates; direct, relay, and future manual/tailnet/SSH/HTTPS routes share the same supervisor.
4. Add relay credential versions with grace/pending rotation and explicit refresh; add runtime
   diagnostic/UI route state and per-host "local network only" opt-out.
5. Extend connection-lab tests for path cutover, stale route sessions, network handoffs, credential
   rotation and relay cell migration.

## Implemented test coverage

- Link library unit tests and protocol fixtures.
- Daemon integration tests against a real local relay binary covering: direct pairing provisions
  relay fallback; unreachable direct falls back to relay; unreachable relay falls back to direct;
  relay resume without LAN; live relay-to-direct upgrade; seeded pairing replay rejection; unpair.
- Mobile unit/UI flow tests and NSH check; offline-cache tests remain green.
- Real WAN timing check: the direct-pairing test also passes with
  `PENO_TEST_RELAY_URL=wss://relay.peno.app/v2/ws` (a slow public relay, not only the local relay).
- iOS simulator end-to-end: fresh direct pairing enrolls relay fallback; disabling LAN access on the
  desktop makes the phone reconnect through the relay; enabling LAN returns the live session to direct
  without re-pairing.
