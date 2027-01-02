import {
  Image,
  Scroll,
  Text,
  View,
  createMotion,
  reduceMotion,
  type Accessor,
  type JSX,
} from "nsh";
import { Progress, Sheet } from "nsh/base";
import {
  Usage,
  type UsageChipView,
  type UsageDetailView,
  type UsageState,
} from "peno-mobile/native";
import { floatingGlass } from "../../lib/glass";
import { live } from "../../lib/live";
import {
  BUTTON_TONE,
  DANGER_TONE,
  INK_TONE,
  MUTED_TONE,
  iconData,
  rawIconData,
} from "../../lib/icons";

const state = live<UsageState>(() => Usage.state());

const SHEET =
  "bg-card rounded-t-[26px] pl-[calc(env(safe-area-inset-left)+18px)] pr-[calc(env(safe-area-inset-right)+18px)] pt-1 pb-[calc(env(safe-area-inset-bottom)+12px)]";

function ProviderIcon(props: { markup?: string | null; name: string; size: number }) {
  return (
    <View
      accessible={false}
      class="shrink-0 items-center justify-center"
      style={{ width: props.size, height: props.size }}
    >
      <If when={(props.markup ?? "").length > 0}>
        {() => (
          <Image
            src={rawIconData(props.markup ?? "", INK_TONE)}
            class="size-full"
            accessible={false}
          />
        )}
      </If>
      <If when={(props.markup ?? "").length === 0}>
        {() => (
          <Text
            class="font-semibold text-foreground"
            style={{ fontSize: props.size * 0.75 }}
          >
            {props.name.slice(0, 1) || "?"}
          </Text>
        )}
      </If>
    </View>
  );
}

function Spinner(props: { size: number }) {
  const spin = createMotion();
  if (!reduceMotion()) {
    void spin.play("spin", { duration: 1000, iterations: "infinite" });
  }
  return (
    <View accessible={false} style={spin.style}>
      <Image
        src={iconData("spark", INK_TONE)}
        class="size-full"
        accessible={false}
        style={{ width: props.size, height: props.size }}
      />
    </View>
  );
}

function UsageChip(props: { chip: Accessor<UsageChipView> }) {
  const chip = props.chip;
  const percent = () => chip().percent;
  return (
    <View
      testID={chip().testId}
      role="button"
      accessibilityState={{ hasPopup: true, busy: chip().busy }}
      accessibilityLabel={chip().label}
      accessibilityHint={chip().hint}
      class="min-w-[110px] shrink-0 flex-none flex-col items-center gap-1 rounded-lg px-0.5 py-1 active:bg-muted"
      onPress={() => Usage.openDetail(chip().provider)}
    >
      <View class="w-full flex-row items-center gap-1">
        <ProviderIcon markup={chip().iconMarkup} name={chip().shortName} size={17} />
        <Text class="text-[13px] font-medium text-muted-foreground">{chip().shortName}</Text>
        <View class="min-w-[14px] flex-1 items-end">
          <If when={chip().busy}>{() => <Spinner size={14} />}</If>
          <If when={chip().error && !chip().busy}>
            {() => <Image src={iconData("warning", DANGER_TONE)} class="size-[14px]" accessible={false} />}
          </If>
        </View>
        <If when={chip().status !== "error"}>
          {() => (
            <Text
              class="tabular-nums text-[13px] font-medium"
              classList={{
                "text-destructive": (percent() ?? 0) >= 90,
                "text-accent-ink": (percent() ?? 0) >= 70 && (percent() ?? 0) < 90,
                "text-foreground": (percent() ?? 0) < 70,
              }}
            >
              {chip().reading}
            </Text>
          )}
        </If>
      </View>
      <View class="w-full overflow-hidden rounded-full bg-muted h-[3px]">
        <If when={percent() != null}>
          {() => (
            <View
              testID="usage-meter"
              class="h-full rounded-full"
              classList={{
                "bg-destructive": (percent() ?? 0) >= 90,
                "bg-brand": (percent() ?? 0) >= 70 && (percent() ?? 0) < 90,
                "bg-primary": (percent() ?? 0) < 70,
              }}
              style={{ width: `${percent() ?? 0}%` }}
            />
          )}
        </If>
      </View>
    </View>
  );
}

/** The horizontal usage chip strip on the Home screen. */
export function UsageCarousel() {
  const current = () => state();
  return (
    <View class="mt-3 w-full flex-row items-center gap-2">
      <Scroll testID="usage-carousel" horizontal={true} class="min-w-0 flex-1">
        <View class="flex-row items-center gap-3">
          <Each of={current()?.chips ?? []} key={(chip) => chip.provider}>
            {(chip) => <UsageChip chip={chip} />}
          </Each>
        </View>
      </Scroll>
      <View
        testID="usage-refresh-all"
        role="button"
        accessibilityLabel={current()?.refreshAllLabel}
        accessibilityState={{ disabled: current()?.refreshAllEnabled === false }}
        class="size-12 shrink-0 items-center justify-center rounded-full active:bg-muted"
        onPress={() => Usage.refreshAll()}
      >
        <If when={current()?.refreshAllBusy === true}>
          {() => <Spinner size={20} />}
        </If>
        <If when={current()?.refreshAllBusy !== true}>
          {() => <Image src={iconData("update", MUTED_TONE)} class="size-5" accessible={false} />}
        </If>
      </View>
    </View>
  );
}

function UsageWindowRow(props: { item: Accessor<import("peno-mobile/native").UsageWindowView> }) {
  const item = props.item;
  const percent = () => item().percent;
  return (
    <View testID={item().testId} class="w-full gap-3 py-1">
      <View class="w-full flex-row items-center gap-2">
        <Text class="min-w-0 flex-1 text-base font-medium text-foreground">{item().label}</Text>
        <Text class="tabular-nums text-[17px] font-semibold text-foreground">{item().value}</Text>
      </View>
      <If when={percent() != null}>
        {() => (
          <Progress
            testID="usage-progress"
            value={percent() ?? 0}
            accessibilityLabel={item().progressLabel}
            trackClass="w-full h-[7px] rounded-full bg-muted overflow-hidden"
            indicatorClass="h-full rounded-full"
            indicatorStyle={{
              backgroundColor:
                (percent() ?? 0) >= 90 ? "#ad3733" : (percent() ?? 0) >= 70 ? "#ff8001" : "#312f2c",
            }}
          />
        )}
      </If>
      <If when={item().resetLabel.length > 0}>
        {() => <Text class="text-sm text-muted-foreground">{item().resetLabel}</Text>}
      </If>
    </View>
  );
}

function UsageDetail(props: { detail: Accessor<UsageDetailView> }) {
  const detail = props.detail;
  return (
    <View testID={detail().testId} class="w-full min-h-0 flex-1 gap-4">
      <Scroll testID="usage-windows" class="w-full min-h-0 flex-1">
        <View class="w-full gap-6 px-[2px] py-2">
          <View class="w-full flex-row items-center gap-3">
            <ProviderIcon markup={detail().iconMarkup} name={detail().name} size={34} />
            <View class="min-w-0 flex-1 gap-1">
              <Text class="text-[17px] font-semibold text-foreground">{detail().name}</Text>
              <If when={detail().metadata.length > 0}>
                {() => <Text class="text-sm text-muted-foreground">{detail().metadata}</Text>}
              </If>
              <If when={detail().account.length > 0}>
                {() => <Text class="text-sm text-muted-foreground">{detail().account}</Text>}
              </If>
            </View>
          </View>
          <Each of={detail().windows} key={(window) => window.testId}>
            {(window) => <UsageWindowRow item={window} />}
          </Each>
          <If when={detail().windows.length === 0 && !detail().hasError}>
            {() => <Text class="text-sm text-muted-foreground">{detail().emptyLabel}</Text>}
          </If>
          <If when={detail().hasError}>
            {() => (
              <Text
                testID={detail().errorTestId}
                accessibilityLiveRegion="polite"
                class="text-sm text-destructive"
              >
                {detail().errorLabel}
              </Text>
            )}
          </If>
        </View>
      </Scroll>
      <View
        testID={detail().refreshTestId}
        role="button"
        accessibilityLabel={`${detail().refreshLabel} · ${detail().name}`}
        accessibilityState={{ disabled: detail().refreshBusy }}
        class="w-full min-h-[52px] flex-row items-center justify-center gap-2 rounded-[14px] bg-primary px-4 py-2 active:opacity-80"
        onPress={() => Usage.refreshProvider(detail().provider)}
      >
        <View testID={detail().refreshDetailTestId} class="w-full flex-row items-center justify-center gap-2">
          <If when={detail().refreshBusy}>
            {() => <Spinner size={20} />}
          </If>
          <If when={!detail().refreshBusy}>
            {() => <Image src={iconData("update", BUTTON_TONE)} class="size-5" accessible={false} />}
          </If>
          <Text
            testID={detail().retryTestId}
            class="text-base font-medium text-primary-foreground"
          >
            {detail().refreshLabel}
          </Text>
        </View>
      </View>
    </View>
  );
}

/** The per-provider usage detail sheet, mounted above the Home screen. */
export function UsageDetailSheet(): JSX.Element {
  const current = () => state();
  return (
    <Sheet
      testID="usage-sheet"
      open={current()?.detailOpen === true}
      accessibilityLabel={current()?.title}
      popupClass={SHEET}
      popupStyle={floatingGlass()}
      backdropClass="bg-viewer/46"
      onOpenChange={(event) => {
        if (!event.open) Usage.closeDetail();
      }}
    >
      <View class="w-full min-h-[380px] gap-3">
        <View class="w-full items-center py-[10px]" accessibilityElementsHidden={true}>
          <View class="h-[5px] w-10 rounded-full bg-border" />
        </View>
        <View class="w-full min-h-[48px] flex-row items-center gap-2 pb-3 pl-[2px]">
          <Text role="header" class="min-w-0 flex-1 truncate text-[19px] font-semibold text-foreground">
            {current()?.title}
          </Text>
          <View
            testID="usage-close"
            role="button"
            accessibilityLabel={current()?.closeLabel}
            class="size-[34px] items-center justify-center rounded-full bg-muted active:opacity-80"
            onPress={() => Usage.closeDetail()}
          >
            <Image src={iconData("close", INK_TONE)} class="size-[17px]" accessible={false} />
          </View>
        </View>
        <If when={current()?.detail}>
          {(detail) => <UsageDetail detail={detail as Accessor<UsageDetailView>} />}
        </If>
        <If when={!current()?.detail}>
          {() => <Text class="text-sm text-muted-foreground">{current()?.unavailableLabel}</Text>}
        </If>
      </View>
    </Sheet>
  );
}
