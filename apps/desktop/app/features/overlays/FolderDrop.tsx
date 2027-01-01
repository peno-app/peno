import { Image, Text, View } from "nsh";
import { Overlays } from "peno/native";
import { tr } from "../../lib/i18n";
import { IconButton, icons } from "../../ui";
import { overlays } from "./store";

/** The card shown over a zone while a folder is dragged across it. */
export function DropPreview(props: { zone: "pane" | "sidebar" }) {
  const shown = () => (overlays()?.card.zone === props.zone ? overlays()?.card : undefined);
  return (
    <View
      testID={props.zone === "pane" ? "right-pane-drop-preview" : "sidebar-workspace-drop-preview"}
      accessible={false}
      class={`pointer-events-none absolute ${
        props.zone === "pane" ? "inset-0 p-3" : "top-[30px] right-1.5 bottom-1.5 left-1.5 min-h-[260px]"
      }`}
    >
      <View
        class={`size-full flex-col items-center justify-center gap-5 rounded-[22px] border-2 border-dashed bg-background transition-opacity motion-reduce:transition-none ${
          shown()?.adds ? "border-ring" : "border-muted-foreground"
        } ${shown() ? "opacity-100" : "opacity-0"}`}
      >
        <If when={shown()}>
          {(card) => (
            <>
              <Image
                src={`data:image/svg+xml;utf8,${encodeURIComponent(card().artwork)}`}
                accessible={false}
                class="w-[332px] max-w-full"
                style={{ aspectRatio: 256 / 144 }}
              />
              <Text class="truncate max-w-[90%] text-[27px] font-semibold text-foreground">{card().title}</Text>
              <If when={card().adds}>
                <Text class="text-base text-muted-foreground">
                  {tr("Drop this folder to add it as a workspace.", "松开鼠标，将此文件夹添加为工作区。")}
                </Text>
              </If>
            </>
          )}
        </If>
      </View>
    </View>
  );
}

export function FolderNotice() {
  return (
    <View class="pointer-events-box-none absolute bottom-5 h-12 w-full flex-row items-center justify-center px-6">
      <If when={overlays()?.notice}>
        {(notice) => (
          <View
            testID="workspace-drop-notice"
            role="status"
            accessibilityLiveRegion="polite"
            class="pointer-events-auto h-10 flex-row items-center gap-2.5 rounded-[10px] border border-border bg-card px-3 py-2"
          >
            <Text class="text-xs text-foreground">{notice()}</Text>
            <IconButton testID="workspace-drop-notice-dismiss" label={tr("Dismiss", "关闭")} icon={icons.close} compact onPress={() => Overlays.dismissNotice()} />
          </View>
        )}
      </If>
    </View>
  );
}
