import { Image, Scroll, Text, View } from "nsh";
import { Radio, RadioGroup, Sheet } from "nsh/base";
import { Devices, type DevicesState } from "peno-mobile/native";
import { floatingGlass } from "../../lib/glass";
import { INK_TONE, iconData } from "../../lib/icons";
import { t } from "nsh/i18n";
import { live } from "../../lib/live";

const state = live<DevicesState>(() => Devices.state());

const SHEET =
  "bg-card rounded-t-[26px] pl-[calc(env(safe-area-inset-left)+18px)] pr-[calc(env(safe-area-inset-right)+18px)] pt-1 pb-[calc(env(safe-area-inset-bottom)+12px)]";

/** The speech-recognition language sheet over the Rust speech preferences. */
export function VoiceLanguageSheetScreen() {
  const current = () => state();
  const title = () => current()?.voiceLanguageTitle ?? t("speech_language_4a7f30");
  return (
    <Sheet
      testID="voice-lang-menu"
      open={current()?.voiceLanguageSheetOpen === true}
      accessibilityLabel={title()}
      popupClass={SHEET}
      popupStyle={floatingGlass()}
      backdropClass="bg-viewer/46"
      onOpenChange={(event) => void Devices.setVoiceLanguageSheetOpen(event.open)}
    >
      <View class="w-full">
        <View class="w-full items-center py-[10px]" accessibilityElementsHidden={true}>
          <View class="h-[5px] w-10 rounded-full bg-border" />
        </View>
        <View class="w-full min-h-[48px] flex-row items-center gap-2 pb-3 pl-[2px]">
          <Text role="header" class="min-w-0 flex-1 truncate text-[19px] font-semibold text-foreground">
            {title()}
          </Text>
          <View
            testID="voice-lang-close"
            role="button"
            accessibilityLabel={current()?.voiceLanguageCloseLabel ?? t("close_59a26f")}
            onPress={() => void Devices.setVoiceLanguageSheetOpen(false)}
            class="size-[34px] items-center justify-center rounded-full bg-muted active:opacity-80"
          >
            <Image src={iconData("close", INK_TONE)} accessible={false} class="size-[17px]" />
          </View>
        </View>
        <Scroll class="w-full shrink">
          <RadioGroup accessibilityLabel={title()}>
            <Each of={current()?.voiceLanguageOptions ?? []}>
              {(option) => (
                <Radio
                  testID={option().testId}
                  checked={option().selected}
                  accessibilityLabel={option().label}
                  onChange={() => void Devices.setVoiceLanguage(option().code)}
                  class="w-full min-h-[64px] flex-row items-center gap-3 rounded-[14px] px-4 py-3 active:bg-muted"
                  classList={{ "bg-accent": option().selected }}
                >
                  <View class="min-w-0 flex-1 gap-1">
                    <Text class="text-base text-foreground">{option().label}</Text>
                    <If when={option().systemTag}>
                      {(tag) => (
                        <Text class="text-sm text-muted-foreground">{tag()}</Text>
                      )}
                    </If>
                  </View>
                  <If when={option().selected}>
                    {() => (
                      <Image
                        src={iconData("check", INK_TONE)}
                        accessible={false}
                        class="size-5 shrink-0"
                      />
                    )}
                  </If>
                </Radio>
              )}
            </Each>
          </RadioGroup>
        </Scroll>
      </View>
    </Sheet>
  );
}
