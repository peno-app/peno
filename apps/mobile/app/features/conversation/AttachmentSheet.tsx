import { Image, Text, View, type Accessor } from "nsh";
import { Sheet } from "nsh/base";
import {
  AttachmentSheet,
  type AttachmentSheetRow,
  type AttachmentSheetState,
} from "peno-mobile/native";
import { floatingGlass } from "../../lib/glass";
import { INK_TONE, MUTED_TONE, iconData, type IconName } from "../../lib/icons";
import { live } from "../../lib/live";

const state = live<AttachmentSheetState>(() => AttachmentSheet.state());

const SHEET =
  "bg-card rounded-t-[26px] pl-[calc(env(safe-area-inset-left)+18px)] pr-[calc(env(safe-area-inset-right)+18px)] pt-1 pb-[calc(env(safe-area-inset-bottom)+12px)]";

function Row(props: { row: Accessor<AttachmentSheetRow> }) {
  const row = () => props.row();
  return (
    <View
      testID={row().id}
      role="button"
      accessibilityLabel={row().title}
      accessibilityHint={row().detail}
      disabled={row().disabled}
      onPress={() => void AttachmentSheet.choose(row().action)}
      class="w-full min-h-[64px] flex-row items-center gap-4 rounded-[14px] px-4 py-3 active:bg-muted"
      classList={{ "opacity-50": row().disabled }}
    >
      <Image
        src={iconData(row().icon as IconName, INK_TONE)}
        accessible={false}
        class="size-5 shrink-0"
      />
      <View class="min-w-0 flex-1 gap-1">
        <Text class="text-base font-medium text-foreground">{row().title}</Text>
        <Text class="text-sm text-muted-foreground">{row().detail}</Text>
      </View>
      <If when={row().chevron}>
        {() => (
          <Image
            src={iconData("chevron", MUTED_TONE)}
            accessible={false}
            class="size-[17px] shrink-0"
          />
        )}
      </If>
    </View>
  );
}

/** The add-attachment sheet over the Rust picker and voice commands. */
export function AttachmentSheetScreen() {
  const current = () => state();
  return (
    <Sheet
      open={current()?.open === true}
      accessibilityLabel={current()?.accessibilityLabel}
      closeOnSwipe={true}
      popupClass={SHEET}
      popupStyle={floatingGlass()}
      backdropClass="bg-viewer/46"
      onOpenChange={(event) => void AttachmentSheet.setOpen(event.open)}
      onClose={() => void AttachmentSheet.closed()}
    >
      <View class="w-full items-center py-[10px]" accessibilityElementsHidden={true}>
        <View class="h-[5px] w-10 rounded-full bg-border" />
      </View>
      <View class="w-full min-h-[48px] flex-row items-center gap-2 pb-3 pl-[2px]">
        <Text role="header" class="min-w-0 flex-1 truncate text-[19px] font-semibold text-foreground">
          {current()?.title}
        </Text>
        <View
          testID="chat-attach-close"
          role="button"
          accessibilityLabel={current()?.closeLabel}
          onPress={() => void AttachmentSheet.setOpen(false)}
          class="size-[34px] items-center justify-center rounded-full bg-muted active:opacity-80"
        >
          <Image src={iconData("close", MUTED_TONE)} accessible={false} class="size-[17px]" />
        </View>
      </View>
      <Each of={current()?.rows ?? []}>{(row) => <Row row={row} />}</Each>
    </Sheet>
  );
}
