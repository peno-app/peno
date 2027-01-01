import { platform, signal } from "nsh";
import { Application, Window, type TitleBarOptions } from "nsh/desktop";
import { Shell } from "peno/native";
import { SettingsWindow } from "../features/settings/SettingsWindow";
import { WorkspaceSettingsDialog } from "../features/workspace/WorkspaceSettingsDialog";
import { RenameDialog } from "../features/workspace/RenameDialog";

// Center the 60 pt traffic lights in the main window's 76 pt navigation rail.
const titleBar: TitleBarOptions = {
  style: "hidden",
  height: 48,
  controlsOffset: platform.os === "macos" ? { x: 8, y: 17 } : null,
};

export function MainWindow() {
  const open = signal(true);
  Application.on("reopen", () => open.set(true));
  return (
    <Window
      id="main"
      title="Peno"
      open={open()}
      onOpenChange={(event) => open.set(event.open)}
      defaultSize={{ width: 1280, height: 840 }}
      minSize={{ width: 880, height: 560 }}
      restoreBounds
      titleBar={titleBar}
      // Transparent Win32 windows lose their frame, shadow and caption buttons.
      transparent={platform.os !== "windows"}
    >
      <Shell class="flex-1" />
      <SettingsWindow />
      <WorkspaceSettingsDialog />
      <RenameDialog />
    </Window>
  );
}
