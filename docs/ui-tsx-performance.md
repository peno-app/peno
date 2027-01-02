# TSX UI performance acceptance measurements

Measured 2027-01-02 against the performance acceptance criteria in `docs/ui-tsx-migration.md` §7.3 and §11. All numbers are from debug headless builds on Apple M2 Pro / macOS 27.2.1, `nsh 0.11.0 (02c8f4f)`, `rustc 1.99.0`.

**Revision measured.** Working tree at `f941080e11a676a42e7595dab82208d989d765e4` plus in-flight uncommitted `daemon-api` refactor, exported to `/tmp/peno-perf-run/wt-f941080e11a676a42e7595dab82208d989d765e4` to isolate it from parallel sessions sharing the checkout. Self-contained `CARGO_TARGET_DIR` and `NSH_DAEMON_BIN` pointed at that export; no tracked files were changed by the harness. Mobile 10k was also run directly in the checkout at `cc25555`/`40762a6` (same TSX bundle) with matching results.

**Pass criteria (from `docs/ui-tsx-migration.md` §7.3):** `<List>` stays virtualized on a 10k-message timeline; no full-list remounts during open/scroll/append/streaming; ~100 tok/s streaming completes; typing stays off the daemon snapshot path (24 chars ≈ 19/17/79 ms at 0/200/2000 sessions); session tree updates do not remount all rows.

## 1. 10k-message timeline: open and scroll

| Case | Command | Open | Scroll | Mount batches / max batch | Virtualized |
| --- | --- | --- | --- | --- | --- |
| Mobile TSX (`apps/mobile/tests/timeline_perf.rs`) | `cargo test --manifest-path apps/mobile/Cargo.toml --locked --test timeline_perf -- --ignored --nocapture` | 115.3 ms (4 batches, 1975 mount items, max 1255) | -4000 pt: 50.8 ms (891 mount items) | max batch 1255 overall | **PASS** (1255 ≪ 40000) |
| Desktop TSX (`nsh test --trace App.tsx` stdin steps, 1180×760) | `sh /tmp/peno-perf-run/d10k.sh` | 94.4 ms across 3 commits (27.5 / 66.4 / 0.5 ms; 2490 mount items incl. viewport, max batch 1722, 546 nodes, list JS 20.6 ms) | -4000 pt: 61 commits, median 79 µs / p95 4881 µs / max 11431 µs, 1791 items, max batch 88; +4000 pt: 75 commits, median 58 µs / p95 2490 µs / max 3444 µs, 1300 items, max batch 69 | max batch 1722 on open, 88 / 69 on scroll; nodes 546–557 | **PASS** |

Seeded 5,000 user + 5,000 assistant messages (10,000 items). Desktop scroll steps are `app.scroll("id:conversation-timeline", -4000)` then `+4000`, with `await app.setViewport(1180, 760)` first. Compared with the 2027-01-02 baseline recorded in the migration doc (desktop open ~110 ms, max batch 1016, scroll p95 10129/3541 µs, max 12517/4228 µs; mobile 121 ms / 50.5 ms), there is no regression: open cost is similar and the scroll-back tail improved.

## 2. 100 tok/s streaming on long timelines

Fake CLI `tests/fixtures/fake-claude.py` with `NSH_FAKE_CLAUDE_SLOW=0.01 NSH_FAKE_CLAUDE_STREAM_CHARS=4 NSH_FAKE_CLAUDE_REPLY_WORDS=800` (4 chars / 10 ms ≈ 100 tok/s). Desktop commands: `sh /tmp/peno-perf-run/d100.sh` and `CASE_DIR=/tmp/peno-perf-run/d100-long ROWS=200 LONG=1 sh /tmp/peno-perf-run/d100.sh`.

| Case | Commits after SENT | View ops (max/commit) | Mount items (max batch) | Commit µs median / p95 / max | Mounted nodes | Outcome |
| --- | --- | --- | --- | --- | --- | --- |
| Desktop, 200 saved sessions | 544 | 7831 (140) | 6133 (97) | 529 / 2336 / 6178 | 2837 constant | **PASS** — `TURN-ENDED REPLY-SHOWN`, no full-list remount |
| Desktop, 200 saved sessions + 10k-message timeline open | 53 | 869 (141) | 1006 (97) | 1010 / 2160 / 150811 | 3146–3169 | **PASS with latency spike** — reply completed, no full-list remount, but one 149.3 ms `list js` commit |
| Mobile, 10k-message timeline | — | — | — | — | — | **UNMEASURED** |

Baseline in the migration doc for 200 saved sessions: 627 commits, 8456 ops (max 139), 6988 mount items, median 462 µs / p95 651 µs / max 5113 µs, ~2837 nodes. Our median/max are comparable; p95 is higher (2336 µs) partly due to the extra `setViewport` and `wait(500)` steps and host load. The one 149 ms `list js` commit on the 10k-message timeline is a real latency risk (see Recommendations).

**Mobile streaming gap.** `apps/mobile/tests/timeline_perf.rs` drives the TSX timeline from an offline cache with an unreachable Link v2 endpoint (`ws://127.0.0.1:1/v2/ws`) and cannot emit live deltas. A snapshot-only attempt to inject deltas into `Chat.messages` via a `host.on`/native bridge failed because NSH's reactive graph is owned by the engine thread: calls from `host.on`, `setInterval`, and `Button.onPress` all hit `no reactive runtime` (nsh-core reactive.rs:196) unless the app's own native command marshalling enters that runtime. No repo source was modified for this attempt. A mobile 100 tok/s number therefore requires a proper Link v2 streaming fixture (see below).

## 3. Typing latency / draft debounce verification

24 characters typed into `id:composer-input` with `nsh test --trace App.tsx` (`sh /tmp/peno-perf-run/typing.sh`, `ROWS=0|200|2000`, 1180×760). Timing is `console.log("TYPED", Date.now() - t0)` around `app.type` + `waitUntil(value === text)`.

| Saved sessions | Typing 24 chars | Initial tree mount (first commits) | Tree commits during typing | Draft debounce |
| --- | --- | --- | --- | --- |
| 0 | 16 ms | 424 items, 110 nodes (startup 31.3 ms + open 6.7 ms) | 0 | **PASS** |
| 200 | 6 ms | 15478 items, 2789 nodes, 45.5 ms commit | 0 | **PASS** |
| 2000 | 53 ms | 150478 items, 26189 nodes, 2 commits totaling 540.3 ms | 0 | **PASS** (typing), **RISK** (initial render) |

The `DraftSyncGate` 250 ms debounce fix is confirmed: typing is essentially flat from 0 to 2000 sessions (16 / 6 / 53 ms), better than the 19 / 17 / 79 ms recorded in the migration doc and orders of magnitude below the pre-fix 116 / 494 / 18200 ms. No `set_draft` RPC fires on the keystroke path; no tree/view rebuild occurs during typing.

## 4. Session tree update cost and full-list remount checks

| Case | Command | Tree / list update cost | Full-list remount |
| --- | --- | --- | --- |
| Turn with 2000 saved sessions | `CASE_DIR=/tmp/peno-perf-run/dturn2000 ROWS=2000 SLOW=0.05 CHARS=4 WORDS=20 sh /tmp/peno-perf-run/d100.sh` | Initial tree render 2 commits / 540.3 ms / 150520 items / 26189 nodes (list JS 176.6 ms); `press(composer-send)` 33.2 ms (list JS 28.2 ms); after SENT: 14 commits, 514 ops (max 141), 424 mount items (max 101), median 3307 µs / p95 33157 µs / max 38728 µs, nodes 26237 steady | **PASS** after SENT (max batch 101 ≪ 2000 rows); initial mount is deliberately full-tree because the tree is not virtualized |
| Streaming with 200 saved sessions (§2) | `sh /tmp/peno-perf-run/d100.sh` | 544 commits, max 140 ops, max batch 97, nodes 2837 constant; streaming text does not rebuild the tree | **PASS** |
| Typing with 2000 sessions (§3) | `ROWS=2000 sh /tmp/peno-perf-run/typing.sh` | 0 tree commits during typing | **PASS** |

The migration doc's earlier 200-session turn estimate (6–7 tree rebuilds, 0.25 ms in Rust; view ops cut from 610 to 13 by `app/lib/share.ts`) is consistent with the small per-commit op counts here. At 2000 sessions the non-virtualized tree dominates startup and turn commit cost, not the streaming row update.

## Regressions, risks, and gaps

1. **Non-virtualized session tree (open risk):** first render at 2000 sessions costs ~540 ms, 150k mount items, 26k nodes, list JS 177 ms; a turn still has occasional 30 ms list JS commits. Recommend virtualizing the session tree (or at least collapsing off-screen workspaces) before S4 cutover, and adding a 2000-session tree benchmark to CI.
2. **Streaming on a 10k-message desktop timeline:** one 149 ms `list js` commit appeared during streaming (also 333 ms and 665 ms list JS commits during open/wait on that case). Recommend profiling the desktop `<List>` cell-binding / scroll-anchor path when the timeline holds 10k cached items and streaming updates arrive.
3. **Desktop streaming p95 drift:** 2336 µs vs 651 µs in the earlier baseline at 200 sessions. Not a remount regression, but worth re-running on a quiet host to separate harness/viewport effects from app cost.
4. **Mobile 100 tok/s streaming unmeasured:** add a checked-in `apps/mobile/tests/stream_perf.rs` that drives real Link v2 message deltas from a local `peno-daemon` + `fake-claude.py` at ~100 tok/s on a 10k cached conversation (or add a test-only native command that enters the engine's reactive runtime properly).
5. **Still unmeasured per migration doc §7.3:** frame rate / CPU on physical iOS/Android and desktop hosts (`nsh test --fps`, `--target macos/ios/android`), CJK IME composition, and cross-line copy/selection under 10k / 100 tok/s loads.
6. **Shared-tree build-id churn:** while parallel sessions refactored `daemon-api` and `daemon`, `PENO_DAEMON_BUILD_ID` changed between builds, causing desktop to reject the spawned daemon (`daemon build mismatch`, expected vs found hash) and abort headless runs. Isolating the build in `/tmp` with `NSH_DAEMON_BIN` resolved it. This is a measurement hazard, not a UI regression; re-verify acceptance once the refactor lands.

## Exact commands

```sh
# Mobile 10k timeline (in repo checkout)
cargo test --manifest-path apps/mobile/Cargo.toml --locked --test timeline_perf -- --ignored --nocapture

# Desktop benchmarks (snapshot export, 1180x760, `nsh test --trace App.tsx` stdin steps)
sh /tmp/peno-perf-run/d10k.sh
sh /tmp/peno-perf-run/d100.sh
CASE_DIR=/tmp/peno-perf-run/d100-long ROWS=200 LONG=1 sh /tmp/peno-perf-run/d100.sh
ROWS=0 sh /tmp/peno-perf-run/typing.sh
ROWS=200 sh /tmp/peno-perf-run/typing.sh
ROWS=2000 sh /tmp/peno-perf-run/typing.sh
CASE_DIR=/tmp/peno-perf-run/dturn2000 ROWS=2000 SLOW=0.05 CHARS=4 WORDS=20 sh /tmp/peno-perf-run/d100.sh
```

`analyze.py` parsed `perf commit:` and `── <step>` lines from each trace; raw traces and scripts are under `/tmp/peno-perf-run/`.
