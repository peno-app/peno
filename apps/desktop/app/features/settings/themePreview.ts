import theme from "../../../../peno-ui/theme.json";

export type ThemeChoice = "system" | "light" | "dark";

/**
 * A miniature workspace in the chosen appearance. One vector drawing per option
 * scales together at narrow widths. It reads the theme file directly because it
 * shows both appearances at once, whichever one is active.
 */
export function themePreview(choice: ThemeChoice): string {
  const { light, dark } = theme.cssVars;
  const coal = light["rail-bg"];
  const ivory = light["rail-foreground"];
  const paper = choice === "dark" ? coal : ivory;
  const split = choice === "system" ? coal : paper;
  const directory = choice === "dark" ? dark["rail-surface"] : light.muted;
  const composer = choice === "light" ? light.muted : dark.muted;
  const neutral = light["switch-off"];
  const bubble = light["nav-selected-bg"];
  const accent = light["brand-accent"];
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="164" height="102" viewBox="0 0 164 102">
<rect width="164" height="102" rx="9" fill="${coal}"/>
<rect x="23" width="141" height="102" rx="8" fill="${paper}"/>
<rect x="95" width="69" height="102" rx="8" fill="${split}"/>
<rect x="29" y="8" width="37" height="86" rx="4" fill="${directory}"/>
<rect x="34" y="15" width="26" height="5" rx="2.5" fill="${accent}"/>
<path d="M35.5 29.5h16m-16 10h22m-22 10h16m-16 10h22M75.5 40.5h51m-51 8h68m-68 8h51" stroke="${neutral}" stroke-width="3" stroke-linecap="round"/>
<rect x="106" y="15" width="45" height="12" rx="5" fill="${bubble}"/>
<rect x="74" y="71" width="77" height="21" rx="6" fill="${composer}"/>
<circle cx="141" cy="81" r="5" fill="${accent}"/>
</svg>`;
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
}
