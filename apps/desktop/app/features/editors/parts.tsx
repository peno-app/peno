import { Scroll, Text, View, type JSX } from "nsh";
import { Dialog } from "nsh/base";
import { tr } from "../../lib/i18n";
import { Button, IconButton, icons, Switch } from "../../ui";

export const INPUT =
  "h-[38px] w-full min-w-0 rounded-[9px] border border-input bg-card px-3 text-[13px] text-foreground focus:outline-2 focus:outline-ring";

export function Field(props: { label: string; class?: string; children: JSX.Element }) {
  return (
    <View class={`min-w-0 gap-2 ${props.class ?? ""}`}>
      <Text class="text-sm font-medium text-foreground">{props.label}</Text>
      {props.children}
    </View>
  );
}

export function Section(props: { title: string; note: string; children: JSX.Element }) {
  return (
    <View class="mt-1 w-full gap-3 border-t border-border pt-4">
      <View class="flex-row flex-wrap items-center justify-between gap-2">
        <Text role="header" accessibilityLevel={2} class="text-base font-semibold text-foreground">{props.title}</Text>
        <Text class="text-[13px] text-muted-foreground">{props.note}</Text>
      </View>
      {props.children}
    </View>
  );
}

/** The card both editors share: a title, scrolling fields, a notice and actions. */
export function EditorDialog(props: {
  testID: string;
  overlayID: string;
  dismissID: string;
  prefix: string;
  noticeID: string;
  title: string;
  create: boolean;
  enabled: boolean;
  notice: string | undefined;
  onDismissNotice: () => void;
  onEnabled: (next: boolean) => void;
  onClose: () => void;
  onSave: () => void;
  extra?: JSX.Element;
  children: JSX.Element;
}) {
  return (
    <Dialog
      testID={props.overlayID}
      open
      onOpenChange={(event) => !event.open && props.onClose()}
      accessibilityLabel={props.title}
      animation="fade"
      backdropClass="bg-scrim/35"
      closeOnEscape
      class="m-auto h-[760px] max-h-[94%] w-[704px] max-w-[94%] gap-0 overflow-hidden rounded-[22px] border border-border bg-card p-0 text-foreground shadow-lg"
    >
      <View testID={props.testID} class="h-full w-full">
        <View class="h-16 w-full shrink-0 flex-row items-center gap-3 px-6">
          <Text role="header" class="truncate min-w-0 flex-1 text-[20px] font-semibold text-foreground">{props.title}</Text>
          <IconButton testID={props.dismissID} label={tr("Close", "关闭")} icon={icons.close} onPress={props.onClose} />
        </View>
        <Scroll class="min-h-0 w-full flex-1">
          <View class="w-full gap-4 px-6 py-3">{props.children}</View>
        </Scroll>
        <If when={props.notice}>
          {(message) => (
            <View testID={props.noticeID} class="w-full flex-row items-center gap-2 bg-danger-bg px-6 py-2">
              <Text role="alert" accessibilityLiveRegion="assertive" class="min-w-0 flex-1 text-[13px] text-destructive">{message()}</Text>
              <IconButton testID={`${props.noticeID}-dismiss`} label={tr("Dismiss", "关闭")} icon={icons.close} onPress={props.onDismissNotice} />
            </View>
          )}
        </If>
        <View class="w-full shrink-0 flex-row flex-wrap items-center gap-3 border-t border-border px-6 py-5">
          <View class="flex-row items-center gap-3">
            <Switch
              testID={`${props.prefix}-enabled`}
              label={`${tr("Enabled", "启用")}: ${props.enabled ? tr("On", "已开启") : tr("Off", "已关闭")}`}
              checked={props.enabled}
              onChange={props.onEnabled}
            />
            <Text class="text-sm font-medium text-foreground">{tr("Enabled", "启用")}</Text>
          </View>
          {props.extra}
          <View class="grow flex-row flex-wrap justify-end gap-3">
            <Button testID={`${props.prefix}-cancel`} variant="outline" onPress={props.onClose}>
              {tr("Cancel", "取消")}
            </Button>
            <Button testID={`${props.prefix}-save`} variant="primary" onPress={props.onSave}>
              {props.create ? tr("Create", "创建") : tr("Save", "保存")}
            </Button>
          </View>
        </View>
      </View>
    </Dialog>
  );
}
