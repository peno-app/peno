import { computed, effect, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { Editors, type AutomationForm, type Launch, type Schedule, type SchedulePreview } from "peno/native";
import { tr } from "../../lib/i18n";
import { Segmented, Select } from "../../ui";
import { LaunchFields } from "./LaunchFields";
import { EditorDialog, Field, INPUT, Section } from "./parts";

const weekdays = () => [
  tr("Sunday", "周日"),
  tr("Monday", "周一"),
  tr("Tuesday", "周二"),
  tr("Wednesday", "周三"),
  tr("Thursday", "周四"),
  tr("Friday", "周五"),
  tr("Saturday", "周六"),
];

function Time(props: { testID: string; label: string; value: string; hint: string; onChange: (value: string) => void }) {
  return (
    <Input
      testID={props.testID}
      accessibilityLabel={props.label}
      value={props.value}
      placeholder={props.hint}
      autoCorrect={false}
      autoCapitalize="none"
      onChange={({ value }) => props.onChange(value)}
      class={`${INPUT} w-14 font-mono`}
    />
  );
}

function ScheduleFields(props: { value: Schedule; onChange: (next: Schedule) => void }) {
  const preview = signal<SchedulePreview | undefined>(undefined);
  // Only the fields that change the meaning re-ask; the latest answer wins.
  const key = computed(() => {
    const { preset, hour, minute, weekday, cron } = props.value;
    return [preset, hour, minute, weekday, cron].join("\u0000");
  });
  let asked = 0;
  effect(() => {
    key();
    const request = ++asked;
    void Editors.previewSchedule(props.value).then((result) => {
      if (request === asked) preview.set(result);
    });
  });
  const set = (patch: Partial<Schedule>) => props.onChange({ ...props.value, ...patch });
  const preset = () => props.value.preset;
  const setPreset = (next: string) => {
    if (next === preset()) return;
    const cron = next === "custom" ? (preview()?.cron ?? props.value.cron) : props.value.cron;
    set({ preset: next, cron });
  };
  return (
    <>
      <Segmented
        label={tr("Schedule", "调度")}
        value={preset()}
        onChange={setPreset}
        options={[
          { value: "hourly", testID: "automation-preset-hourly", label: tr("Hourly", "每小时") },
          { value: "daily", testID: "automation-preset-daily", label: tr("Daily", "每天") },
          { value: "weekdays", testID: "automation-preset-weekdays", label: tr("Weekdays", "工作日") },
          { value: "weekly", testID: "automation-preset-weekly", label: tr("Weekly", "每周") },
          { value: "custom", testID: "automation-preset-custom", label: tr("Custom", "自定义") },
        ]}
      />
      <View class="w-full flex-row flex-wrap items-center gap-3">
        <If
          when={preset() === "custom"}
          else={
            <View class="flex-row flex-wrap items-center gap-2">
              <Text class="text-sm font-medium text-foreground">
                {preset() === "hourly" ? tr("Minute", "分钟") : tr("Start time", "开始时间")}
              </Text>
              <If when={preset() !== "hourly"}>
                <View class="flex-row items-center gap-2">
                  <Time testID="automation-hour" label={tr("Hour", "小时")} value={props.value.hour} hint="09" onChange={(hour) => set({ hour })} />
                  <Text class="text-sm text-foreground">:</Text>
                </View>
              </If>
              <Time testID="automation-minute" label={tr("Minute", "分钟")} value={props.value.minute} hint="00" onChange={(minute) => set({ minute })} />
              <If when={preset() === "weekly"}>
                <View class="w-[146px]">
                  <Select
                    testID="automation-weekday"
                    label={tr("Weekday", "星期")}
                    value={`${props.value.weekday}`}
                    options={weekdays().map((label, day) => ({ value: `${day}`, label }))}
                    optionTestID={(day) => `automation-weekday-option-${day}`}
                    emptyText={tr("No weekdays available.", "暂无可选星期。")}
                    onChange={(day) => set({ weekday: Math.min(Number(day), 6) })}
                  />
                </View>
              </If>
            </View>
          }
        >
          <View class="min-w-[328px] flex-1 flex-row flex-wrap items-center gap-3">
            <Text class="text-sm font-medium text-foreground">{tr("Cron expression", "Cron 表达式")}</Text>
            <Input
              testID="automation-cron"
              accessibilityLabel={tr("Cron expression", "Cron 表达式")}
              value={props.value.cron}
              placeholder="0 9 * * *"
              autoCorrect={false}
              autoCapitalize="none"
              onChange={({ value }) => set({ cron: value })}
              class={`${INPUT} min-w-[144px] flex-1 font-mono`}
            />
          </View>
        </If>
        <View class="min-w-0 grow basis-[220px] gap-1">
          <Text testID="automation-schedule-preview" class="text-[13px] text-muted-foreground">{preview()?.text ?? ""}</Text>
          <If when={preset() === "custom"}>
            <Text class="text-xs text-muted-foreground">
              {tr("Five fields: minute hour day month weekday.", "共五段：分钟 小时 日 月 星期。")}
            </Text>
          </If>
        </View>
      </View>
    </>
  );
}

function Editor(props: { initial: AutomationForm; onClose: () => void }) {
  const form = signal<AutomationForm>(props.initial);
  const notice = signal<string | undefined>(undefined);
  const set = (patch: Partial<AutomationForm>) => form.set({ ...form(), ...patch });
  const create = props.initial.id === undefined || props.initial.id === null;
  const save = async () => {
    const result = await Editors.saveAutomation(form());
    if (result.saved) props.onClose();
    else if (result.error) notice.set(result.error);
  };
  return (
    <EditorDialog
      testID="automation-editor"
      overlayID="automation-editor-overlay"
      dismissID="automation-editor-close"
      prefix="automation"
      noticeID="automations-notice"
      title={create ? tr("New Automation", "新建定时任务") : tr("Edit Automation", "编辑定时任务")}
      create={create}
      enabled={form().enabled}
      notice={notice()}
      onDismissNotice={() => notice.set(undefined)}
      onEnabled={(enabled) => set({ enabled })}
      onClose={props.onClose}
      onSave={() => void save()}
    >
      <Field label={tr("Name", "名称")}>
        <Input
          testID="automation-name"
          accessibilityLabel={tr("Name", "名称")}
          autoFocus={create}
          value={form().name}
          placeholder={tr("Nightly dependency check", "每晚依赖检查")}
          autoCorrect={false}
          autoCapitalize="none"
          onChange={({ value }) => set({ name: value })}
          class={INPUT}
        />
      </Field>
      <Field label={tr("Prompt", "提示词")}>
        <Input
          testID="automation-prompt"
          accessibilityLabel={tr("Prompt", "提示词")}
          multiline
          value={form().prompt}
          placeholder={tr("Describe what the agent should do…", "描述智能体需要做什么…")}
          autoCorrect={false}
          autoCapitalize="none"
          onChange={({ value }) => set({ prompt: value })}
          class={`${INPUT} h-16 py-2`}
        />
      </Field>
      <LaunchFields prefix="automation" value={form().launch} workspaces={form().workspaces} onChange={(launch: Launch) => set({ launch })} />
      <Section title={tr("Schedule", "调度")} note={form().schedule.timezone}>
        <ScheduleFields value={form().schedule} onChange={(schedule) => set({ schedule })} />
      </Section>
    </EditorDialog>
  );
}

/** Creates an automation, or edits the one with `automation` as its id. */
export function AutomationDialog(props: { automation?: number; onClose: () => void }) {
  const initial = signal<AutomationForm | undefined>(undefined);
  void Editors.automationForm(props.automation ?? null).then((form) => initial.set(form));
  return <If when={initial()}>{(form) => <Editor initial={form()} onClose={props.onClose} />}</If>;
}
