# daemon

Planned Rust local daemon. Not implemented yet — see [`docs/architecture.md`](../docs/architecture.md)
for the design and Phase 1 delivery plan.

Intended modules:

```
src/
  agent/       # harness adapters: claude, pi, codex, qoder, codebuddy, acp
  session/     # session state, event normalization, persistence, resync snapshots
  approval/    # approval policy, permission-gate, pi extension
  api/         # transport-agnostic command/event dispatcher
  local/       # UDS / named-pipe server for the desktop UI
  link/        # outbound relay connections, pairing, E2EE, device keys
  workspace/   # workspaces, file index, attachments, git status
  settings/    # provider detection, enabled/default agents, config
```
