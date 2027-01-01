import { Image, View, effect, signal, type InputRef } from "nsh";
import { Input } from "nsh/base";
import {
  Composer,
  ComposerPills,
  ComposerPickerPanel,
  ComposerRecordingActions,
  ComposerRecordingStatus,
  type ComposerState,
} from "peno-mobile/native";
import { t } from "nsh/i18n";
import { live } from "../../lib/live";
import {
  BUTTON_TONE,
  INK_TONE,
  MUTED_TONE,
  iconData,
} from "../../lib/icons";

const state = live<ComposerState>(() => Composer.state());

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
      >
        <ComposerRecordingStatus />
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
        <ComposerRecordingActions />
      </View>
    </View>
  );
}
