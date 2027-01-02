import { View, type JSX } from "nsh";
import { Overlays } from "peno/native";

/** The main window's root: takes dropped folders and links. */
export function WorkspaceDropZone(props: { children?: JSX.Element }) {
  return (
    <View
      testID="workspace-drop-root"
      class="flex-1 w-full h-full flex-col bg-transparent text-foreground"
      onFileDragEnter={(event) => Overlays.dragEnter(event.uris, event.links)}
      onFileDragLeave={() => Overlays.dragLeave()}
      onFileDrop={(event) => Overlays.drop(event.uris, event.links, event.files.length > 0)}
    >
      {props.children}
    </View>
  );
}
