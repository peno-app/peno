import { t } from "nsh/i18n";
import { Text, View } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Composer as ComposerBridge, type ComposerState } from "peno/native";
import { live } from "../../lib/live";
import { Icon, icons } from "../../ui";

const composer = live<ComposerState>(() => ComposerBridge.state());

const MIC_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="2" width="6" height="12" rx="3"/><path d="M5 10a7 7 0 0 0 14 0M12 17v5M8 22h8"/></svg>';
const DONE_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.8" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>';

/** Microphone button and live dictation status beside the composer controls. */
export function ComposerVoiceControls() {
  const state = () => composer();
  const active = () => state()?.voiceActive ?? false;
  const listening = () => state()?.voiceListening ?? false;
  const bars = [6, 13, 17, 11, 5];
  return (
    <View class="flex-row items-center gap-2">
      <If when={active()}>
        <View
          testID="composer-voice-status"
          role="status"
          accessibilityLiveRegion="polite"
          class="flex-row items-center gap-2.25 pl-1"
        >
          <View
            class={`h-[18px] flex-row items-center gap-0.5 ${
              listening() ? "animate-pulse motion-reduce:animate-none" : ""
            }`}
          >
            <Each of={bars} key="index">
              {(height) => (
                <View
                  class="w-[3px] rounded-full bg-brand-accent"
                  style={{ height: height() }}
                />
              )}
            </Each>
          </View>
          <Text class="text-xs font-medium text-muted-foreground">
            {listening()
              ? t("listening_49c417")
              : t("starting_microphone_6dbaf5")}
          </Text>
          <Text class="rounded-[4px] border border-border bg-muted px-[5px] py-px text-[10px] font-medium text-muted-foreground">
            Esc
          </Text>
        </View>
      </If>
      <BaseButton
        testID="composer-voice"
        accessibilityLabel={
          active() ? t("finish_voice_input_65fd0a") : t("voice_input_629ea0")
        }
        onPress={() => ComposerBridge.toggleVoice()}
        class={`relative size-[34px] items-center justify-center rounded-full transition-colors motion-reduce:transition-none active:scale-95 focus-visible:outline-2 focus-visible:outline-ring ${
          active() ? "bg-brand hover:opacity-88" : "hover:bg-foreground/6"
        }`}
      >
        <If when={active()}>
          <View class="absolute inset-0 rounded-full bg-brand opacity-30 animate-ping motion-reduce:animate-none" />
        </If>
        <If
          when={active()}
          else={<Icon svg={MIC_ICON} size={16} tone="muted-foreground" />}
        >
          <Icon svg={DONE_ICON} size={16} tone="primary-foreground" />
        </If>
      </BaseButton>
    </View>
  );
}

/** Banner shown when voice input needs attention. */
export function ComposerVoiceNotice() {
  const state = () => composer();
  const denied = () => state()?.voicePermissionDenied ?? false;
  return (
    <If when={(state()?.voiceNotice ?? "") !== "" && !(state()?.voiceActive ?? false)}>
      <View
        testID="composer-voice-notice"
        role="alert"
        accessibilityLiveRegion="polite"
        class={`w-full flex-row items-center gap-2.5 rounded-[10px] border px-3 py-2 ${
          denied() ? "border-accent-line/50 bg-warning-bg" : "border-border bg-muted/50"
        }`}
      >
        <Text class="min-w-0 flex-1 text-xs leading-[17px] text-foreground">
          {state()?.voiceNotice ?? ""}
        </Text>
        <If
          when={denied()}
          else={
            <BaseButton
              testID="composer-voice-dismiss-notice"
              accessibilityLabel={t("dismiss_c17131")}
              onPress={() => ComposerBridge.dismissVoiceNotice()}
              class="size-6 flex-none items-center justify-center rounded-md hover:bg-foreground/6 active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring"
            >
              <Icon svg={icons.close} size={14} tone="muted-foreground" />
            </BaseButton>
          }
        >
          <BaseButton
            testID="composer-voice-open-settings"
            accessibilityLabel={t("open_system_settings_a2d43c")}
            onPress={() => ComposerBridge.openVoiceSettings()}
            class="flex-none rounded-[7px] bg-brand px-3 py-[5px] hover:opacity-88 active:opacity-80 focus-visible:outline-2 focus-visible:outline-ring"
          >
            <Text class="text-xs font-semibold text-primary-foreground">
              {t("open_settings_6c33df")}
            </Text>
          </BaseButton>
        </If>
      </View>
    </If>
  );
}
