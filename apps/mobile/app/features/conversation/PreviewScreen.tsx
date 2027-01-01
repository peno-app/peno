import { Image, Scroll, Text, View, windowSize } from "nsh";
import { Dialog, Sheet } from "nsh/base";
import { Preview, type PreviewState } from "peno-mobile/native";
import { ACCENT_TONE, BUTTON_TONE, iconData } from "../../lib/icons";
import { live } from "../../lib/live";

const state = live<PreviewState>(() => Preview.state());

const SHEET =
  "bg-card rounded-t-[26px] pl-[calc(env(safe-area-inset-left)+18px)] pr-[calc(env(safe-area-inset-right)+18px)] pt-1 pb-[calc(env(safe-area-inset-bottom)+12px)]";

/** The attachment preview overlay: a fullscreen image viewer or a file details sheet. */
export function PreviewScreen() {
  const current = () => state();
  const close = () => void Preview.close();
  return (
    <>
      <Dialog
        open={current()?.kind === "image"}
        accessibilityLabel={current()?.label}
        statusBar={{ foreground: "light" }}
        animation="fade"
        onCancel={close}
        onClose={close}
        class="flex-1 w-full bg-viewer pt-[env(safe-area-inset-top)] pb-[env(safe-area-inset-bottom)] pl-[env(safe-area-inset-left)] pr-[env(safe-area-inset-right)]"
      >
        <View class="flex-1 w-full">
          <View class="w-full min-h-[48px] flex-row items-center px-2">
            <View
              testID="preview-close"
              role="button"
              accessibilityLabel={current()?.closeLabel}
              onPress={close}
              class="size-12 items-center justify-center rounded-full active:bg-white/15"
            >
              <Image
                src={iconData("close", BUTTON_TONE)}
                accessible={false}
                class="size-[23px]"
              />
            </View>
            <Text
              testID="preview-title"
              role="header"
              class="min-w-0 flex-1 truncate text-center text-[17px] font-semibold text-white"
            >
              {current()?.name}
            </Text>
            <View class="w-12" accessibilityElementsHidden={true} />
          </View>
          <Scroll
            class="flex-1 w-full"
            minimumZoomScale={1}
            maximumZoomScale={4}
            centerContent={true}
          >
            <Image
              testID="preview-image"
              src={current()?.image ?? ""}
              style={{
                objectFit: "contain",
                width: windowSize().width,
                height: Math.max(160, windowSize().height - 168),
              }}
            />
          </Scroll>
          <Text
            testID="preview-metadata"
            class="w-full py-6 text-center text-sm text-fog"
          >
            {current()?.metadata}
          </Text>
        </View>
      </Dialog>
      <Sheet
        open={current()?.kind === "file"}
        accessibilityLabel={current()?.label}
        popupClass={SHEET}
        backdropClass="bg-viewer/46"
        onOpenChange={(event) => {
          if (!event.open) close();
        }}
        onClose={close}
      >
        <View class="w-full items-center gap-3">
          <View class="w-full items-center py-[10px]" accessibilityElementsHidden={true}>
            <View class="h-[5px] w-10 rounded-full bg-border" />
          </View>
          <Image src={iconData("file", ACCENT_TONE)} accessible={false} class="size-9" />
          <Text class="text-center text-[17px] font-semibold text-foreground">
            {current()?.name}
          </Text>
          <Text class="text-center text-sm text-muted-foreground">
            {current()?.mime} · {current()?.size}
          </Text>
          <Text class="text-center text-sm text-muted-foreground">
            {current()?.unavailableLabel}
          </Text>
          <View class="w-full gap-1">
            <View
              testID="copy-file-name"
              role="button"
              accessibilityLabel={current()?.copyLabel}
              onPress={() => void Preview.copyName()}
              class="min-h-[52px] w-full items-center justify-center rounded-[16px] bg-primary px-4 py-2 active:opacity-80"
            >
              <Text class="text-base font-semibold text-primary-foreground">
                {current()?.copyLabel}
              </Text>
            </View>
            <View
              testID="file-close"
              role="button"
              accessibilityLabel={current()?.doneLabel}
              onPress={close}
              class="h-11 w-full items-center justify-center rounded-[12px] active:bg-muted"
            >
              <Text class="text-[15px] font-medium text-accent-ink">
                {current()?.doneLabel}
              </Text>
            </View>
          </View>
        </View>
      </Sheet>
    </>
  );
}
