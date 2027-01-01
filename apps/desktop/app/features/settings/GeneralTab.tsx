import { t } from "nsh/i18n";
import { Text, View } from "nsh";
import {
  Card,
  icons,
  Segmented,
  Select,
  Switch,
  FieldLabel,
  SectionDescription,
  SectionTitle,
} from "../../ui";
import { Settings, type SettingsState } from "./store";

const interfaceLanguages = () => [
  { value: "auto", label: t("system_default_4d8e6c") },
  { value: "en", label: "English" },
  { value: "zh", label: "简体中文" },
];

function SettingName(props: { children: string }) {
  return (
    <Text class="min-w-0 flex-1 text-[15px] leading-[22px] font-medium text-foreground">{props.children}</Text>
  );
}

export function GeneralTab(props: { state: SettingsState }) {
  const titles = () => t("refine_session_titles_with_ai_2ed413");
  const followUps = () => t("follow_ups_while_working_58f5fc");
  return (
    <View class="w-full gap-4 pt-[31px]">
      <SectionTitle>{t("language_and_speech_167010")}</SectionTitle>
      <Card class="px-[19px]">
        <View class="min-h-[77px] flex-row items-center gap-4">
          <SettingName>{t("interface_language_6e603f")}</SettingName>
          <View class="w-[201px] shrink-0">
            <Select
              testID="language-select"
              label={t("interface_language_6e603f")}
              value={props.state.language}
              options={interfaceLanguages()}
              optionTestID={(value) => `language-${value}`}
              emptyText={t("no_languages_available_f1b3cc")}
              onChange={(value) => Settings.setLanguage(value)}
            />
          </View>
        </View>
        <View class="h-px bg-border" />
        <View class="min-h-[77px] flex-row items-center gap-4">
          <SettingName>{t("speech_recognition_language_814307")}</SettingName>
          <View class="w-[201px] shrink-0">
            <Select
              testID="speech-language-select"
              label={t("speech_recognition_language_814307")}
              value={props.state.speechLanguage}
              options={props.state.speechOptions}
              optionTestID={(value) => `speech-lang-option-${value}`}
              emptyText={t("no_languages_available_f1b3cc")}
              onChange={(value) => Settings.setSpeechLanguage(value)}
            />
          </View>
        </View>
      </Card>
      <View class="pt-[22px]">
        <SectionTitle>{t("sessions_9549f4")}</SectionTitle>
      </View>
      <Card class="min-h-[112px] gap-3 px-[19px] pt-5 pb-4">
        <View class="flex-row items-center gap-4">
          <SettingName>{titles()}</SettingName>
          <Switch
            testID="setting-auto-title-summary"
            label={titles()}
            checked={props.state.autoTitleSummary}
            onChange={(next) => Settings.setAutoTitleSummary(next)}
          />
        </View>
        <View class="max-w-[485px]">
          <SectionDescription>
            {t("use_the_first_exchange_to_suggest_a_short_search_761686")}
          </SectionDescription>
        </View>
      </Card>
      <Card class="gap-3 px-[19px] pt-5 pb-4">
        <FieldLabel>{followUps()}</FieldLabel>
        <SectionDescription>
          {t("queue_waits_for_the_next_turn_steer_adds_your_me_57602e")}
        </SectionDescription>
        <Segmented
          label={followUps()}
          value={props.state.followUp}
          onChange={(value) => Settings.setFollowUp(value)}
          options={[
            { value: "queue", testID: "follow-up-queue", label: t("queue_8142e2"), icon: icons.queue },
            { value: "steer", testID: "follow-up-steer", label: t("steer_ee90ac"), icon: icons.steer },
          ]}
        />
      </Card>
    </View>
  );
}
