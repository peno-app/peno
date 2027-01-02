import {
  Image,
  Text,
  View,
  colorScheme,
  createMotion,
  effect,
  reduceMotion,
  signal,
  type Accessor,
  type InputRef,
} from "nsh";
import { Input } from "nsh/base";
import {
  Composer,
  ComposerPills,
  ComposerPickerPanel,
  type ComposerState,
} from "peno-mobile/native";
import { t } from "nsh/i18n";
import { floatingGlass, liquidGlass } from "../../lib/glass";
import { live } from "../../lib/live";
import {
  BUTTON_TONE,
  INK_TONE,
  MUTED_TONE,
  iconData,
} from "../../lib/icons";

const state = live<ComposerState>(() => Composer.state());

const WAVE_HEIGHTS = [6, 14, 21, 10, 17, 8];

function WaveBar(props: { height: number; index: number }) {
  const wave = createMotion();
  if (!reduceMotion()) {
    void wave.play({
      duration: 920,
      easing: "easeInOut",
      delay: props.index * 120,
      iterations: "infinite",
      keyframes: { scaleY: [0.38, 1, 0.62, 0.38] },
    });
  }
  return (
    <View
      accessible={false}
      class="w-[3px] origin-center rounded-full bg-brand"
      style={{ ...wave.style, height: props.height }}
    />
  );
}

function RecordingStatus(props: { current: Accessor<ComposerState> }) {
  return (
    <View
      testID="chat-voice-status"
      accessibilityLiveRegion="polite"
      class="min-h-8 w-full flex-row items-center gap-3"
    >
      <View accessible={false} class="flex-row items-center gap-[2px]">
        {WAVE_HEIGHTS.map((height, index) => (
          <WaveBar height={height} index={index} />
        ))}
      </View>
      <Text class="min-w-0 flex-1 text-[15px] font-medium text-accent-ink">
        {props.current().voiceStatus}
      </Text>
    </View>
  );
}

function RecordingActions(props: { current: Accessor<ComposerState> }) {
  return (
    <View class="w-full flex-row items-center justify-between pt-2">
      <View
        testID="chat-voice-cancel"
        role="button"
        accessibilityLabel={props.current().voiceCancelAccessibility}
        class="min-h-11 justify-center px-1 active:opacity-60"
        onPress={() => Composer.cancelVoice()}
      >
        <Text class="text-base font-medium text-muted-foreground">
          {props.current().voiceCancelLabel}
        </Text>
      </View>
      <View
        testID="chat-voice-finish"
        role="button"
        accessibilityLabel={props.current().voiceDoneAccessibility}
        class="min-h-11 min-w-24 items-center justify-center rounded-xl bg-primary px-4 py-2 active:opacity-80"
        onPress={() => Composer.finishVoice()}
      >
        <Text class="text-base font-medium text-primary-foreground">
          {props.current().voiceDoneLabel}
        </Text>
      </View>
    </View>
  );
}

/** The TSX draft input and composer toolbar over the Rust command bridge. */
export function ComposerScreen() {
  const current = () => state();
  const inputHeight = signal(44);
  let input: InputRef | undefined;
  let lastBlur = 0;
  let lastFocus = 0;
  let lastSelection = 0;

  effect(() => {
    const generation = current()?.blurGeneration ?? 0;
    if (generation === lastBlur) return;
    lastBlur = generation;
    input?.blur();
  });
  effect(() => {
    const generation = current()?.focusGeneration ?? 0;
    if (generation === lastFocus) return;
    lastFocus = generation;
    const caret = current()?.focusCaret;
    input?.focus();
    if (caret != null) input?.setSelection(caret);
  });
  effect(() => {
    const generation = current()?.selectionGeneration ?? 0;
    if (generation === lastSelection) return;
    lastSelection = generation;
    const caret = current()?.selectionCaret;
    if (caret != null) input?.setSelection(caret);
  });

  const action = () => current()?.action ?? "voice";
  const actionEnabled = () => current()?.actionEnabled === true;
  const actionLabel = () => {
    const s = current();
    if (!s) return t("voice_input_3c5d88");
    switch (s.action) {
      case "stop":
        return s.stopLabel;
      case "queue":
        return s.queueLabel;
      case "send":
        return s.sendLabel;
      default:
        return s.voiceLabel;
    }
  };
  const actionIcon = () => {
    switch (action()) {
      case "stop":
        return iconData("stop", BUTTON_TONE);
      case "queue":
        return iconData("listPlus", actionEnabled() ? BUTTON_TONE : MUTED_TONE);
      default:
        return iconData("arrowUp", actionEnabled() ? BUTTON_TONE : MUTED_TONE);
    }
  };
  const voiceActive = () => current()?.voiceActive === true;

  return (
    <View class="w-full gap-3">
      <ComposerPickerPanel />
      <View
        testID="chat-composer"
        class="w-full rounded-[24px] border border-border bg-surface-subtle"
        classList={{ "border-ring": voiceActive() || current()?.focused === true }}
        style={{
          ...floatingGlass(true),
          ...(liquidGlass && (voiceActive() || current()?.focused === true)
            ? {
                glassTintColor:
                  colorScheme() === "dark"
                    ? "rgba(255,159,68,0.18)"
                    : "rgba(173,85,9,0.14)",
              }
            : {}),
        }}
        ios={liquidGlass ? undefined : { backdropMaterial: "regular" }}
      >
        <If when={voiceActive()}>
          {() => <RecordingStatus current={current as Accessor<ComposerState>} />}
        </If>
        <View class="w-full gap-1">
          <View class="w-full flex-row items-center">
            <Input
              ref={input}
              testID="chat-input"
              accessibilityLabel={current()?.messageLabel ?? t("message_2c81e4")}
              placeholder={current()?.placeholder ?? "Message…"}
              value={current()?.draft ?? ""}
              multiline
              autoCapitalize="none"
              autoCorrect={false}
              submitBehavior={
                current()?.pickerVisible === true ? "submit" : "newline"
              }
              style={{
                height: voiceActive() ? 44 : inputHeight(),
                flex: 1,
                minWidth: 0,
                paddingLeft: voiceActive() ? 0 : 12,
                paddingRight: voiceActive() ? 0 : 12,
                paddingTop: 10,
                paddingBottom: 10,
                fontSize: 16,
                lineHeight: 23,
              }}
              onFocus={() => Composer.setFocused(true)}
              onBlur={() => Composer.setFocused(false)}
              onChange={({ value }) => Composer.setDraft(value)}
              onSelectionChange={({ start, end }) =>
                Composer.setCaret(start === end ? start : undefined)
              }
              onKeyPress={({ key }) => {
                if (key === "Escape" && voiceActive()) Composer.cancelVoice();
              }}
              onCompositionChange={({ composing }) =>
                Composer.setComposing(composing)
              }
              onSubmit={() => Composer.submit()}
              onContentSizeChange={({ size }) =>
                inputHeight.set(Math.min(140, Math.max(44, size.height + 20)))
              }
            />
          </View>
          <If when={!voiceActive()}>
            {() => (
              <View
                testID="chat-composer-actions"
                class="w-full flex-row items-center gap-1"
              >
                <If when={current()?.attachEnabled === true}>
                  {() => (
                    <View
                      testID="chat-attach"
                      role="button"
                      accessibilityLabel={current()?.attachLabel ?? t("attach_files_and_images_5d3a91")}
                      class="size-12 flex-none items-center justify-center rounded-full"
                      classList={{
                        "bg-muted": current()?.attachOpen === true,
                      }}
                      onPress={() => Composer.openAttach()}
                    >
                      <Image
                        src={iconData("plus", INK_TONE)}
                        class="size-[22px]"
                        accessible={false}
                      />
                    </View>
                  )}
                </If>
                <ComposerPills />
                <View
                  testID={
                    action() === "stop"
                      ? "chat-stop"
                      : action() === "voice"
                        ? "chat-voice-start"
                        : "chat-send"
                  }
                  role="button"
                  accessibilityLabel={actionLabel()}
                  accessibilityState={{ disabled: !actionEnabled() }}
                  class="size-12 flex-none items-center justify-center rounded-full"
                  onPress={() => {
                    switch (action()) {
                      case "stop":
                        Composer.stop();
                        break;
                      case "voice":
                        Composer.toggleVoice();
                        break;
                      default:
                        Composer.send();
                    }
                  }}
                >
                  <View
                    class="size-11 items-center justify-center rounded-full"
                    classList={{
                      "bg-primary": actionEnabled() && action() !== "voice",
                      "bg-muted": action() === "voice" || !actionEnabled(),
                    }}
                  >
                    <Image
                      src={
                        action() === "voice"
                          ? iconData("mic", INK_TONE)
                          : actionIcon()
                      }
                      class="size-[22px]"
                      accessible={false}
                    />
                  </View>
                </View>
              </View>
            )}
          </If>
        </View>
        <If when={voiceActive()}>
          {() => <RecordingActions current={current as Accessor<ComposerState>} />}
        </If>
      </View>
    </View>
  );
}
