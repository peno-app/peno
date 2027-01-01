# Peno UI

Shared TSX design-system controls used by the Peno desktop and mobile apps under NSH mixed mode.

- `src/ui/` holds the styled controls wrapping `nsh/base` behavior (`Button`, `Icon`, `Select`, `Segmented`,
  `Switch`, `TextField`, `Card`, typography, ...).
- Apps import from here through their local `app/ui/` barrel so feature imports stay stable.
- The shared `theme.json` (desktop and mobile roles merged, with aliases) moves here as foundations progress;
  until then each app keeps its own `theme.json`.

See `docs/ui-tsx-migration.md` for the migration plan.
