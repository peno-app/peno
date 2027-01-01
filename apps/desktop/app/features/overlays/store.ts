import { Overlays, type OverlayState } from "peno/native";
import { live } from "../../lib/live";

export const overlays = live<OverlayState>(() => Overlays.state());
