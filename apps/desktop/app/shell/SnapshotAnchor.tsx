import { View } from "nsh";
import { MainShell } from "peno/native";
import { live } from "../lib/live";

const revision = live<number>(() => MainShell.revision());

/**
 * A zero-height reactive anchor, so daemon snapshot arrivals produce a commit
 * even when only non-visual session state changed.
 */
export function SnapshotAnchor() {
  return <View class="h-0" style={{ width: (revision() ?? 0) % 2 === 0 ? 0 : 0.01 }} />;
}
