# Peno UI

Shared TSX design-system controls used by the Peno desktop and mobile apps under NSH mixed mode.

- `src/ui/` holds the styled controls wrapping `nsh/base` behavior (`Button`, `Icon`, `Select`, `Segmented`,
  `Switch`, `TextField`, `Card`, typography, ...).
- Apps import from here through their local `app/ui/` barrel so feature imports stay stable.
- `theme.json` is the single canonical token source for both apps (desktop and mobile roles merged, with
  aliases); `apps/desktop/nsh.json` and `apps/mobile/nsh.json` both point `"theme"` at it, and Rust reads
  the same file through `include_str!`.

See `docs/ui-tsx-migration.md` for the migration plan.
