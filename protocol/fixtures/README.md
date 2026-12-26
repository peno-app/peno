# protocol fixtures

Golden frames used by conformance tests across the Rust, Go and TS implementations.

Each fixture follows `protocol/frames.md` and is UTF-8 JSON Lines (one frame per line), except
the invitation fixture:

- `relay-v2.jsonl` — Link v2 relay control requests, responses and forwarded frames.
- `direct-v2.jsonl` — Link v2 direct transport frames.
- `invite-v2.txt` — canonical `peno://pair?v=2` invitation links (online relay + direct,
  offline direct).
- `app-v2.jsonl` — application queries, updates, history, device info and attachment upload frames.
