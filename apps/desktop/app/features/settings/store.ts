import { Settings, type SettingsState } from "peno/native";
import { live } from "../../lib/live";

export const settings = live<SettingsState>(() => Settings.state());
export { Settings, type SettingsState };
