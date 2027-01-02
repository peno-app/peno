import { Image, Scroll, Text, View, windowSize } from "nsh";
import { Input, Radio, RadioGroup, Sheet } from "nsh/base";
import {
  OptionsSheet,
  type OptionsRow,
  type OptionsSheetState,
} from "peno-mobile/native";
import { floatingGlass } from "../../lib/glass";
import { INK_TONE, MUTED_TONE, iconData, rawIconData, type IconName } from "../../lib/icons";
import { live } from "../../lib/live";

const state = live<OptionsSheetState>(() => OptionsSheet.state());

const SHEET =
  "bg-card rounded-t-[26px] pl-[calc(env(safe-area-inset-left)+18px)] pr-[calc(env(safe-area-inset-right)+18px)] pt-1 pb-[calc(env(safe-area-inset-bottom)+12px)]";

function RowIcon(props: { row: OptionsRow }) {
  const row = () => props.row;
  return (
    <>
      <If when={row().iconMarkup !== ""}>
        {() => (
          <Image
            testID="chat-agent-svg"
            src={rawIconData(row().iconMarkup, INK_TONE)}
            accessible={false}
            class="size-[22px] shrink-0"
          />
        )}
      </If>
      <If when={row().iconMarkup === "" && row().icon === "" && row().monogram !== ""}>
        {() => (
          <View
            testID="chat-agent-icon"
            class="size-10 shrink-0 items-center justify-center rounded-[11px] bg-side"
          >
            <Text class="text-base font-semibold text-foreground">{row().monogram}</Text>
          </View>
        )}
      </If>
    </>
  );
}

function SummaryRow(props: { row: OptionsRow; disabled: boolean }) {
  const row = () => props.row;
  return (
    <View class="w-full">
      <View
        testID={row().id}
        role="button"
        disabled={props.disabled}
        onPress={() => void OptionsSheet.select(row().action)}
        class="w-full min-h-[58px] flex-row items-center gap-3 rounded-[12px] px-3 active:bg-muted"
        classList={{ "opacity-50": props.disabled }}
      >
        <Image
          src={iconData(row().icon as IconName, MUTED_TONE)}
          accessible={false}
          class="size-5 shrink-0"
        />
        <Text class="min-w-0 flex-1 text-base text-foreground">{row().title}</Text>
        <Text
          testID={`${row().id}-value`}
          class="min-w-0 max-w-[55%] shrink truncate text-right text-[15px] text-muted-foreground"
        >
          {row().value}
        </Text>
        <Image
          src={iconData("chevron", MUTED_TONE)}
          accessible={false}
          class="size-[18px] shrink-0"
        />
      </View>
      <View class="w-full px-3">
        <View class="h-px w-full bg-border" />
      </View>
    </View>
  );
}

function RadioOption(props: { row: OptionsRow }) {
  const row = () => props.row;
  return (
    <View class="w-full">
      <Radio
        testID={row().id}
        checked={row().selected}
        disabled={row().disabled}
        onChange={() => void OptionsSheet.select(row().action)}
        class="w-full min-h-[64px] flex-row items-center gap-3 rounded-[14px] px-4 py-3 active:bg-muted"
        classList={{ "bg-accent": row().selected, "opacity-50": row().disabled }}
      >
        <If when={row().icon !== ""}>
          {() => (
            <Image
              src={iconData(row().icon as IconName, MUTED_TONE)}
              accessible={false}
              class="size-5 shrink-0"
            />
          )}
        </If>
        <RowIcon row={row()} />
        <View class="min-w-0 flex-1 gap-1">
          <Text class="min-w-0 truncate text-base font-medium text-foreground">
            {row().title}
          </Text>
          <If when={row().detail !== ""}>
            {() => (
              <Text class="min-w-0 truncate text-sm text-muted-foreground">
                {row().detail}
              </Text>
            )}
          </If>
        </View>
        <If when={row().selected}>
          {() => (
            <Image
              src={iconData("check", INK_TONE)}
              accessible={false}
              class="size-5 shrink-0"
            />
          )}
        </If>
      </Radio>
      <View class="w-full px-4">
        <View class="h-px w-full bg-border" />
      </View>
    </View>
  );
}

function ActionRow(props: { row: OptionsRow; disabled: boolean }) {
  const row = () => props.row;
  return (
    <View
      testID={row().id}
      role="button"
      disabled={props.disabled}
      onPress={() => void OptionsSheet.select(row().action)}
      class="mt-1 w-full min-h-[56px] flex-row items-center gap-3 rounded-[12px] px-4 active:bg-muted"
      classList={{ "opacity-50": props.disabled }}
    >
      <Image
        src={iconData(row().icon as IconName, MUTED_TONE)}
        accessible={false}
        class="size-5 shrink-0"
      />
      <Text class="text-base font-medium text-foreground">{row().title}</Text>
    </View>
  );
}

/** The conversation options sheet over the Rust control commands. */
export function OptionsSheetScreen() {
  const current = () => state();
  const rows = () => current()?.rows ?? [];
  return (
    <Sheet
      open={current()?.open === true}
      accessibilityLabel={current()?.accessibilityLabel}
      closeOnSwipe={true}
      popupClass={SHEET}
      popupStyle={floatingGlass()}
      backdropClass="bg-viewer/46"
      onOpenChange={(event) => void OptionsSheet.setOpen(event.open)}
      onClose={() => void OptionsSheet.setOpen(false)}
    >
      <View testID="chat-options-sheet" class="w-full">
        <View class="w-full items-center py-[10px]" accessibilityElementsHidden={true}>
          <View class="h-[5px] w-10 rounded-full bg-border" />
        </View>
        <View class="w-full min-h-[48px] flex-row items-center gap-1 pb-3 pl-[2px]">
          <If when={current()?.page !== "home"}>
            {() => (
              <View
                testID="chat-options-back"
                role="button"
                accessibilityLabel={current()?.backLabel}
                onPress={() => void OptionsSheet.back()}
                class="size-[34px] items-center justify-center rounded-full active:bg-muted"
              >
                <Image
                  src={iconData("back", INK_TONE)}
                  accessible={false}
                  class="size-5"
                />
              </View>
            )}
          </If>
          <Text role="header" class="min-w-0 flex-1 truncate text-[19px] font-semibold text-foreground">
            {current()?.title}
          </Text>
          <View
            testID="chat-sheet-done"
            role="button"
            accessibilityLabel={current()?.doneLabel}
            onPress={() => void OptionsSheet.done()}
            class="min-w-[48px] items-center justify-center rounded-[12px] px-2 active:bg-muted"
          >
            <Text class="text-base font-medium text-foreground">{current()?.doneLabel}</Text>
          </View>
        </View>
        <Scroll
          testID={current()?.containerId}
          class="w-full shrink"
          style={{ maxHeight: windowSize().height * 0.72 }}
        >
          <View class="w-full pb-4 pt-1">
            <If when={current()?.searchVisible === true}>
              {() => (
                <View class="w-full pb-2">
                  <Input
                    testID="chat-draft-workspace-search"
                    accessibilityLabel={current()?.searchLabel}
                    placeholder={current()?.searchLabel}
                    value={current()?.searchValue ?? ""}
                    autoCapitalize="none"
                    autoCorrect={false}
                    class="w-full min-h-[48px] rounded-[12px] border border-input bg-card px-3 text-base text-foreground"
                    onChange={({ value }) => void OptionsSheet.setQuery(value)}
                  />
                </View>
              )}
            </If>
            <If when={rows().length === 0 && current()?.emptyLabel !== ""}>
              {() => (
                <Text class="w-full px-4 py-6 text-center text-base text-muted-foreground">
                  {current()?.emptyLabel}
                </Text>
              )}
            </If>
            <RadioGroup accessibilityLabel={current()?.title}>
              <Each of={rows()}>
                {(row) => (
                  <>
                    <If when={row().kind === "summary"}>
                      {() => (
                        <SummaryRow
                          row={row()}
                          disabled={current()?.page !== "home"}
                        />
                      )}
                    </If>
                    <If when={row().kind === "radio"}>
                      {() => <RadioOption row={row()} />}
                    </If>
                    <If when={row().kind === "action"}>
                      {() => <ActionRow row={row()} disabled={current()?.page !== "model"} />}
                    </If>
                  </>
                )}
              </Each>
            </RadioGroup>
          </View>
        </Scroll>
      </View>
    </Sheet>
  );
}
