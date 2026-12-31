import { Text, View } from "nsh";
import { tr } from "../../lib/i18n";
import { Card } from "../../ui/Card";
import { icons } from "../../ui/icons";
import { Segmented } from "../../ui/Segmented";
import { Select } from "../../ui/Select";
import { Switch } from "../../ui/Switch";
import { FieldLabel, SectionDescription, SectionTitle } from "../../ui/typography";
import { Settings, type SettingsState } from "./store";

const interfaceLanguages = () => [
  { value: "auto", label: tr("System default", "跟随系统") },
  { value: "en", label: "English" },
  { value: "zh", label: "简体中文" },
];

function SettingName(props: { children: string }) {
  return (
    <Text class="min-w-0 flex-1 text-[15px] leading-[22px] font-medium text-foreground">{props.children}</Text>
  );
}

export function GeneralTab(props: { state: SettingsState }) {
  const titles = () => tr("Refine session titles with AI", "使用 AI 精炼会话标题");
  const followUps = () => tr("Follow-ups while working", "运行中继续发送");
  return (
    <View class="w-full gap-4 pt-[31px]">
      <SectionTitle>{tr("Language and speech", "语言与语音")}</SectionTitle>
      <Card class="px-[19px]">
        <View class="min-h-[77px] flex-row items-center gap-4">
          <SettingName>{tr("Interface language", "界面语言")}</SettingName>
          <View class="w-[201px] shrink-0">
            <Select
              testID="language-select"
              label={tr("Interface language", "界面语言")}
              value={props.state.language}
              options={interfaceLanguages()}
              optionTestID={(value) => `language-${value}`}
              emptyText={tr("No languages available", "暂无可用语言")}
              onChange={(value) => Settings.setLanguage(value)}
            />
          </View>
        </View>
        <View class="h-px bg-border" />
        <View class="min-h-[77px] flex-row items-center gap-4">
          <SettingName>{tr("Speech recognition language", "语音识别语言")}</SettingName>
          <View class="w-[201px] shrink-0">
            <Select
              testID="speech-language-select"
              label={tr("Speech recognition language", "语音识别语言")}
              value={props.state.speechLanguage}
              options={props.state.speechOptions}
              optionTestID={(value) => `speech-lang-option-${value}`}
              emptyText={tr("No languages available", "暂无可用语言")}
              onChange={(value) => Settings.setSpeechLanguage(value)}
            />
          </View>
        </View>
      </Card>
      <View class="pt-[22px]">
        <SectionTitle>{tr("Sessions", "会话")}</SectionTitle>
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
            {tr(
              "Use the first exchange to suggest a short, searchable name for each new conversation.",
              "根据首轮对话，为每个新会话生成简短、便于搜索的标题。",
            )}
          </SectionDescription>
        </View>
      </Card>
      <Card class="gap-3 px-[19px] pt-5 pb-4">
        <FieldLabel>{followUps()}</FieldLabel>
        <SectionDescription>
          {tr(
            "Queue waits for the next turn. Steer adds your message to the current turn when supported. In Claude Code, it interrupts the reply and starts a new turn.",
            "排队会等待当前回合结束后再发送。插入会尝试将消息加入当前回合（仅部分智能体支持）。在 Claude Code 中，插入会中断当前回复并开始新一轮。",
          )}
        </SectionDescription>
        <Segmented
          label={followUps()}
          value={props.state.followUp}
          onChange={(value) => Settings.setFollowUp(value)}
          options={[
            { value: "queue", testID: "follow-up-queue", label: tr("Queue", "排队"), icon: icons.queue },
            { value: "steer", testID: "follow-up-steer", label: tr("Steer", "插入"), icon: icons.steer },
          ]}
        />
      </Card>
    </View>
  );
}
