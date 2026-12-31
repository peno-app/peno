import { Window } from "nsh/desktop";
import { Shell } from "peno-mobile/native";

/** The app's single surface. Screens move out of `Shell` as they are ported. */
export function AppShell() {
  return (
    <Window id="main">
      <Shell class="flex-1" />
    </Window>
  );
}
