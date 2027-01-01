import { Text, View } from "nsh";
import { Button as BaseButton, Tooltip } from "nsh/base";
import {
  Composer as ComposerBridge,
  SessionPicker,
  type ComposerState,
  type SessionPickerState,
} from "peno/native";
import { live } from "../../lib/live";
import { Icon, icons } from "../../ui";
import { ComposerAddMenu } from "./ComposerAddMenu";
import { ComposerInputArea } from "./ComposerInput";
import { ComposerPermissionBar, ComposerReadOnlyCard } from "./ComposerPrompts";
import { ComposerQueue } from "./ComposerQueue";
import { ComposerStatus } from "./ComposerStatus";
import { ComposerVoiceControls, ComposerVoiceNotice } from "./ComposerVoice";
import { PermissionSelect } from "./PermissionSelect";
import { SessionConfigPicker } from "./SessionConfigPicker";

const composer = live<ComposerState>(() => ComposerBridge.state());
const picker = live<SessionPickerState>(() => SessionPicker.state());

const SEND_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 19V5"/><path d="m5 12 7-7 7 7"/></svg>';
const STOP_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><rect x="5" y="5" width="14" height="14" rx="2"/></svg>';

function TransportButton() {
  const stop = () => composer()?.action === "stop";
  const disabled = () => composer()?.sendDisabled ?? true;
  const tooltipID = () => (stop() ? "composer-stop-tooltip" : "composer-send-tooltip");
  const icon = () => {
    if (stop()) return STOP_ICON;
    switch (composer()?.action) {
      case "queue":
        return icons.queue;
      case "steer":
        return icons.steer;
      default:
        return SEND_ICON;
    }
  };
  return (
    <View
      class="shrink-0"
      tooltip={
        <Tooltip
          testID={tooltipID()}
          placement="top"
          offset={6}
          class="rounded-lg border border-border bg-card px-[9px] py-1.5"
        >
          <Text class="text-[13px] text-foreground">{composer()?.sendTooltip ?? ""}</Text>
        </Tooltip>
      }
    >
      <BaseButton
        testID={stop() ? "composer-stop" : "composer-send"}
        accessibilityLabel={composer()?.sendLabel ?? ""}
        disabled={disabled()}
        onPress={() => {
          if (stop()) ComposerBridge.stop();
          else ComposerBridge.submit();
        }}
        class={`size-10 shrink-0 items-center justify-center rounded-full transition-colors motion-reduce:transition-none focus-visible:outline-2 focus-visible:outline-ring ${
          disabled() ? "bg-muted" : "bg-primary hover:opacity-90 active:scale-95 active:opacity-80"
        }`}
      >
        <Icon
          svg={icon()}
          size={21}
          tone={disabled() ? "muted-foreground" : "primary-foreground"}
        />
      </BaseButton>
    </View>
  );
}

function Controls() {
  return (
    <View class="w-full flex-row items-center gap-1.5 px-[15px] pt-[11px] pb-[11px]">
      <ComposerAddMenu />
      <If when={(picker()?.permissionModes.length ?? 0) > 1}>
        <PermissionSelect />
      </If>
      <View class="min-w-0 flex-1 flex-row items-center justify-end gap-1.5">
        <SessionConfigPicker />
        <ComposerVoiceControls />
        <TransportButton />
      </View>
    </View>
  );
}

/** The session composer: approvals, queue, editor card and status strip. */
export function Composer() {
  const state = () => composer();
  return (
    <View testID="conversation-composer" class="flex-none w-full flex-col gap-3 pt-2 pb-4">
      <If when={state()?.permissionVisible}>
        <ComposerPermissionBar />
      </If>
      <If when={state()?.queueVisible || state()?.voiceNoticeVisible}>
        <View class="flex-col gap-3">
          <If when={state()?.queueVisible}>
            <ComposerQueue />
          </If>
          <If when={state()?.voiceNoticeVisible}>
            <ComposerVoiceNotice />
          </If>
        </View>
      </If>
      <If
        when={state()?.readOnly}
        else={
          <View class="w-full flex-col gap-2">
            <ComposerInputArea>
              <Controls />
            </ComposerInputArea>
            <ComposerStatus />
          </View>
        }
      >
        <ComposerReadOnlyCard />
      </If>
    </View>
  );
}
