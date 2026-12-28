# peno-provider-icons

Shared brand marks for the desktop and mobile UIs. Provider icons are presentation
assets, not protocol data: Link v2 frames carry stable provider IDs (`agent_id`,
`AgentOption.id`, `ProviderQuota.provider`) and never SVG payloads.

- `assets/<provider_id>.svg` is the single editable source for each mark. Use
  monochrome geometry with `fill="currentColor"` or `stroke="currentColor"` and a
  `viewBox` (24×24 preferred); callers supply the theme tint.
- `src/lib.rs` embeds the files with `include_str!`, so icons render without an
  asset server, packaging manifest entries, or runtime file reads.
- `svg(provider_id)` is an exact ID lookup. `for_agent(agent_id, display_name)`
  prefers the exact ID and falls back only to exact official display-name aliases
  when a legacy session summary omits `agent_id`. Unknown IDs return `None` and
  the caller draws its local fallback.

Adding a provider: add `assets/<id>.svg`, register it in `PROVIDER_IDS` and `ICONS`
in catalog order, and add any display-name alias in `DISPLAY_NAME_IDS`. Tests in
`daemon` (`provider_catalog_matches_bundled_icons`) and `apps/mobile` keep the
catalog in sync and verify every SVG compiles to a non-empty NSH vector drawing.
