import { Image, Scroll, Text, View } from "nsh";
import { Dialog } from "nsh/base";
import { Scan, ScanCamera, type ScanState } from "peno-mobile/native";
import { INK_TONE, iconData, type IconTone } from "../lib/icons";
import { live } from "../lib/live";

const state = live<ScanState>(() => Scan.state());

const IVORY_TONE: IconTone = { light: "#fff9ef", dark: "#fff9ef" };
const FOG_TONE: IconTone = { light: "#c9c3b9", dark: "#c9c3b9" };

function Action(props: {
  testID: string;
  label: string;
  icon: "settings" | "image";
  ghost?: boolean;
  disabled?: boolean;
  busy?: boolean;
  onPress: () => void;
}) {
  return (
    <View
      testID={props.testID}
      role="button"
      accessibilityLabel={props.label}
      disabled={props.disabled}
      onPress={props.onPress}
      class="min-h-[52px] w-full flex-row items-center justify-center gap-3 rounded-[14px] px-4 active:opacity-75"
      classList={{
        "bg-[#fff9ef]": !props.ghost,
        "opacity-50": props.disabled === true,
      }}
    >
      <Image
        src={iconData(props.icon, props.ghost ? IVORY_TONE : INK_TONE)}
        accessible={false}
        class="size-5 shrink-0"
      />
      <Text
        class="text-base font-medium"
        classList={{
          "text-[#312f2c]": !props.ghost,
          "text-[#fff9ef]": props.ghost === true,
        }}
      >
        {props.label}
      </Text>
    </View>
  );
}

/** The QR scanner sheet, with the native camera viewport and Rust-driven guidance. */
export function ScanSheet() {
  const current = () => state();
  return (
    <Dialog
      testID="scan-sheet"
      open={current()?.open === true}
      accessibilityLabel={current()?.title}
      presentation="fullScreen"
      animation={current()?.reduceMotion === true ? "none" : "slide"}
      closeOnSwipe
      closeOnEscape
      onCancel={() => Scan.close()}
      class="w-full flex-1 bg-viewer"
    >
      <View class="w-full flex-1 bg-viewer">
        <View class="w-full flex-row items-center gap-3 pl-[calc(env(safe-area-inset-left)+16px)] pr-[calc(env(safe-area-inset-right)+16px)] pt-[calc(env(safe-area-inset-top)+10px)] pb-3">
          <View
            testID="scan-cancel"
            role="button"
            accessibilityLabel={current()?.closeLabel}
            onPress={() => Scan.close()}
            class="size-11 items-center justify-center rounded-full active:opacity-75"
          >
            <Image src={iconData("close", IVORY_TONE)} accessible={false} class="size-6" />
          </View>
          <Text role="header" class="min-w-0 flex-1 text-base font-semibold text-[#fff9ef]">
            {current()?.title}
          </Text>
        </View>
        <Scroll testID="scan-scroll" class="w-full flex-1 bg-viewer">
          <View
            class="w-full max-w-[520px] self-center pt-5 pb-[calc(env(safe-area-inset-bottom)+16px)] gap-9"
            classList={{ "pt-2 gap-4": current()?.compact === true }}
          >
            <ScanCamera />
            <View
              class="w-full gap-6 pl-[calc(env(safe-area-inset-left)+22px)] pr-[calc(env(safe-area-inset-right)+22px)]"
              classList={{ "gap-3": current()?.compact === true }}
            >
              <View
                role="status"
                accessibilityLiveRegion="polite"
                class="w-full gap-3"
              >
                <Text class="text-center text-xl font-semibold text-[#fff9ef]">
                  {current()?.statusTitle}
                </Text>
                <Text testID="scan-hint" class="text-center text-base leading-[23px] text-[#c9c3b9]">
                  {current()?.hint}
                </Text>
              </View>
              <View class="w-full gap-1">
                <If when={current()?.showSettings === true}>
                  {() => (
                    <Action
                      testID="scan-open-settings"
                      label={current()?.settingsLabel ?? ""}
                      icon="settings"
                      onPress={() => Scan.openSettings()}
                    />
                  )}
                </If>
                <Action
                  testID="scan-photos"
                  label={current()?.photosLabel ?? ""}
                  icon="image"
                  ghost={current()?.showSettings === true}
                  disabled={current()?.picking === true}
                  busy={current()?.picking === true}
                  onPress={() => Scan.pickFromPhotos()}
                />
              </View>
            </View>
          </View>
        </Scroll>
      </View>
    </Dialog>
  );
}
