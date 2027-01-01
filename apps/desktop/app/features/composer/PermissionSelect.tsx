import { signal, Text, View, type JSX } from "nsh";
import { Button as BaseButton, Popover } from "nsh/base";
import { SessionPicker, type SessionPickerState } from "peno/native";
import { tr } from "../../lib/i18n";
import { live } from "../../lib/live";
import { Icon, icons } from "../../ui";

const state = live<SessionPickerState>(() => SessionPicker.state());

const modeIcon = (value: string) => {
  if (value === "full-access") return icons.bolt;
  if (value === "accept-edits") return icons.pencil;
  return icons.shield;
};

/** Permission mode selector beside the composer's add menu. */
export function PermissionSelect(): JSX.Element {
  const open = signal(false);
  const current = () => state();
  return (
    <Popover
      testID="permission-select-popover"
      open={open()}
      onOpenChange={(event) => open.set(event.open)}
      placement="top"
      align="start"
      offset={8}
      margin={8}
      popupClass="w-96"
      trigger={
        <BaseButton
          testID="permission-select"
          accessibilityLabel={current()?.permissionAccessibleLabel ?? ""}
          class={`h-8 min-w-0 flex-row items-center gap-1.5 rounded-[9px] border px-2.5 transition-colors motion-reduce:transition-none active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring ${
            open()
              ? "border-border/45 bg-accent hover:bg-accent"
              : "border-transparent hover:border-border/45 hover:bg-foreground/5"
          }`}
        >
          <Icon svg={icons.shield} size={17} tone="muted-foreground" />
          <Text
            class={`text-[13px] font-medium ${current()?.permission === "full-access" ? "text-destructive" : "text-foreground"}`}
          >
            {current()?.permissionLabel ?? ""}
          </Text>
        </BaseButton>
      }
    >
      <View class="w-full flex-col rounded-2xl border border-border bg-popover p-2 shadow-md">
        <If when={(current()?.permissionModes.length ?? 0) === 0}>
          <Text class="p-2 text-sm text-muted-foreground">
            {tr("No permission modes available.", "暂无可选权限模式。")}
          </Text>
        </If>
        <Each of={current()?.permissionModes ?? []} key={(mode) => mode.value}>
          {(mode) => (
            <BaseButton
              testID={`permission-option-${mode().value}`}
              accessibilityLabel={mode().label}
              accessibilityState={{ selected: current()?.permission === mode().value }}
              onPress={() => {
                SessionPicker.setPermission(mode().value);
                open.set(false);
              }}
              class="w-full flex-row items-center gap-2 rounded-lg px-2 py-1.5 hover:bg-foreground/6 active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring"
            >
              <Icon
                svg={modeIcon(mode().value)}
                size={18}
                tone={mode().danger ? "destructive" : "muted-foreground"}
              />
              <View class="min-w-0 flex-1 flex-col gap-0.5">
                <Text
                  class={`text-[13px] font-medium ${mode().danger ? "text-destructive" : "text-foreground"}`}
                >
                  {mode().label}
                </Text>
                <Text class="text-xs text-muted-foreground">{mode().description}</Text>
              </View>
              <View class={current()?.permission === mode().value ? "opacity-100" : "opacity-0"}>
                <Icon svg={icons.check} tone="accent-ink" />
              </View>
            </BaseButton>
          )}
        </Each>
      </View>
    </Popover>
  );
}
