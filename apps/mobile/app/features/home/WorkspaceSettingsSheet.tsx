import { Image, Scroll, Text, View, windowSize, type Accessor } from "nsh";
import { Input, Sheet } from "nsh/base";
import {
  WorkspaceSettings,
  type WorkspaceIconChoice,
  type WorkspaceSettingsState,
} from "peno-mobile/native";
import {
  DANGER_TONE,
  INK_TONE,
  MUTED_TONE,
  iconData,
  rawIconData,
  type IconName,
} from "../../lib/icons";
import { live } from "../../lib/live";

const state = live<WorkspaceSettingsState>(() => WorkspaceSettings.state());

const SHEET =
  "bg-card rounded-t-[26px] pl-[calc(env(safe-area-inset-left)+18px)] pr-[calc(env(safe-area-inset-right)+18px)] pt-1 pb-[calc(env(safe-area-inset-bottom)+12px)]";

function ActionRow(props: {
  testID: string;
  label: string;
  icon: IconName;
  disabled: boolean;
  onPress: () => void;
}) {
  return (
    <View
      testID={props.testID}
      role="button"
      accessibilityLabel={props.label}
      disabled={props.disabled}
      onPress={props.onPress}
      class="min-h-[56px] w-full flex-row items-center gap-3 rounded-[12px] px-3 active:bg-muted"
      classList={{ "opacity-50": props.disabled }}
    >
      <Image src={iconData(props.icon, MUTED_TONE)} accessible={false} class="size-5 shrink-0" />
      <Text class="min-w-0 flex-1 text-base text-foreground">{props.label}</Text>
    </View>
  );
}

function IconTile(props: { icon: Accessor<WorkspaceIconChoice>; disabled: boolean }) {
  const icon = () => props.icon();
  return (
    <View
      testID={`workspace-icon-${icon().id}`}
      role="button"
      accessibilityLabel={icon().label}
      disabled={props.disabled}
      onPress={() => WorkspaceSettings.selectIcon(icon().id)}
      class="size-12 items-center justify-center rounded-2xl"
      classList={{
        "bg-accent border border-accent-line": icon().selected,
        "bg-side": !icon().selected,
        "opacity-50": props.disabled,
      }}
    >
      <Image
        src={rawIconData(icon().markup, INK_TONE)}
        accessible={false}
        class="size-5"
      />
    </View>
  );
}

/** The per-workspace name and icon settings sheet. */
export function WorkspaceSettingsSheet() {
  const current = () => state();
  return (
    <Sheet
      testID="workspace-settings-sheet"
      open={current()?.open === true}
      accessibilityLabel={current()?.title}
      popupClass={SHEET}
      backdropClass="bg-viewer/46"
      onOpenChange={(event) => {
        if (!event.open) WorkspaceSettings.setOpen(false);
      }}
    >
      <View class="w-full gap-4">
        <View class="w-full items-center py-[10px]" accessibilityElementsHidden={true}>
          <View class="h-[5px] w-10 rounded-full bg-border" />
        </View>
        <View class="w-full min-h-[48px] flex-row items-center gap-2 pb-3 pl-[2px]">
          <Text role="header" class="min-w-0 flex-1 truncate text-[19px] font-semibold text-foreground">
            {current()?.title}
          </Text>
          <View
            testID="workspace-settings-done"
            role="button"
            accessibilityLabel={current()?.doneLabel}
            disabled={current()?.disabled === true}
            onPress={() => WorkspaceSettings.done()}
            class="min-h-[44px] items-center justify-center rounded-full px-3 active:opacity-70"
            classList={{ "opacity-50": current()?.disabled === true }}
          >
            <Text class="text-base font-semibold text-accent-ink">{current()?.doneLabel}</Text>
          </View>
        </View>
        <Scroll
          testID="workspace-settings-scroll"
          class="w-full shrink"
          style={{ maxHeight: windowSize().height * 0.72 }}
        >
          <View class="w-full gap-5 pb-2">
            <View class="w-full gap-2">
              <Text class="px-1 text-base font-medium text-foreground">{current()?.nameLabel}</Text>
              <View class="w-full min-h-[56px] flex-row items-center gap-2 rounded-[15px] border border-border bg-card pl-4 pr-1">
                <Input
                  testID="workspace-settings-name"
                  accessibilityLabel={current()?.nameLabel}
                  placeholder={current()?.namePlaceholder}
                  autoComplete="off"
                  autoCorrect={false}
                  maxLength={80}
                  value={current()?.name ?? ""}
                  onChange={({ value }) => WorkspaceSettings.setName(value)}
                  onSubmit={() => WorkspaceSettings.done()}
                  class="min-h-[48px] min-w-0 flex-1 text-base text-foreground"
                />
              </View>
              <Text class="px-1 text-sm text-muted-foreground">{current()?.nameHint}</Text>
            </View>
            <View class="w-full gap-3">
              <Text class="px-1 text-base font-medium text-foreground">{current()?.iconLabel}</Text>
              <View class="w-full flex-row items-center gap-3">
                <If when={(current()?.currentIconImage ?? "") !== ""}>
                  {() => (
                    <Image
                      src={current()?.currentIconImage}
                      accessible={false}
                      class="size-7 rounded-md"
                    />
                  )}
                </If>
                <If when={(current()?.currentIconImage ?? "") === ""}>
                  {() => (
                    <Image
                      src={rawIconData(current()?.currentIconMarkup ?? "", INK_TONE)}
                      accessible={false}
                      class="size-7"
                    />
                  )}
                </If>
                <Text class="text-sm text-muted-foreground">{current()?.currentIconLabel}</Text>
              </View>
              <View class="w-full flex-row flex-wrap items-center gap-2">
                <Each of={current()?.icons ?? []} key={(icon) => icon.id}>
                  {(icon) => <IconTile icon={icon} disabled={current()?.disabled === true} />}
                </Each>
                <ActionRow
                  testID="workspace-icon-upload"
                  label={current()?.uploadLabel ?? ""}
                  icon="image"
                  disabled={current()?.disabled === true}
                  onPress={() => WorkspaceSettings.uploadImage()}
                />
                <ActionRow
                  testID="workspace-icon-git"
                  label={current()?.gitLabel ?? ""}
                  icon="link"
                  disabled={current()?.disabled === true}
                  onPress={() => WorkspaceSettings.refreshGitIcon()}
                />
                <ActionRow
                  testID="workspace-icon-clear"
                  label={current()?.clearLabel ?? ""}
                  icon="close"
                  disabled={current()?.disabled === true}
                  onPress={() => WorkspaceSettings.clearIcon()}
                />
              </View>
            </View>
            <View class="w-full gap-2">
              <View
                testID="workspace-delete"
                role="button"
                accessibilityLabel={current()?.removeLabel}
                disabled={current()?.removeDisabled === true}
                onPress={() => WorkspaceSettings.remove()}
                class="min-h-[50px] w-full items-center justify-center rounded-[14px] px-4 active:opacity-70"
                classList={{
                  "bg-danger-bg": true,
                  "opacity-50": current()?.removeDisabled === true,
                }}
              >
                <Text class="text-base font-medium text-destructive">
                  {current()?.removeLabel}
                </Text>
              </View>
              <Text class="px-1 text-sm text-muted-foreground">{current()?.removeHint}</Text>
            </View>
          </View>
        </Scroll>
      </View>
    </Sheet>
  );
}
