import { t } from "nsh/i18n";
import { computed, effect, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { Editors, type AutomationForm, type Launch, type Schedule, type SchedulePreview } from "peno/native";
import { Segmented, Select } from "../../ui";
import { LaunchFields } from "./LaunchFields";
import { EditorDialog, Field, INPUT, Section } from "./parts";

const weekdays = () => [
  t("sunday_685033"),
  t("monday_eb95d2"),
  t("tuesday_fca3a6"),
  t("wednesday_c57c51"),
  t("thursday_8fa540"),
  t("friday_7b2d7e"),
  t("saturday_97af9b"),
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
        label={t("schedule_32465d")}
        value={preset()}
        onChange={setPreset}
        options={[
          { value: "hourly", testID: "automation-preset-hourly", label: t("hourly_ee3239") },
          { value: "daily", testID: "automation-preset-daily", label: t("daily_d2ad78") },
          { value: "weekdays", testID: "automation-preset-weekdays", label: t("weekdays_ace646") },
          { value: "weekly", testID: "automation-preset-weekly", label: t("weekly_66d011") },
          { value: "custom", testID: "automation-preset-custom", label: t("custom_aeacd8") },
        ]}
      />
      <View class="w-full flex-row flex-wrap items-center gap-3">
        <If
          when={preset() === "custom"}
          else={
            <View class="flex-row flex-wrap items-center gap-2">
              <Text class="text-sm font-medium text-foreground">
                {preset() === "hourly" ? t("minute_5a0260") : t("start_time_39839b")}
              </Text>
              <If when={preset() !== "hourly"}>
                <View class="flex-row items-center gap-2">
                  <Time testID="automation-hour" label={t("hour_1365e7")} value={props.value.hour} hint="09" onChange={(hour) => set({ hour })} />
                  <Text class="text-sm text-foreground">:</Text>
                </View>
              </If>
              <Time testID="automation-minute" label={t("minute_5a0260")} value={props.value.minute} hint="00" onChange={(minute) => set({ minute })} />
              <If when={preset() === "weekly"}>
                <View class="w-[146px]">
                  <Select
                    testID="automation-weekday"
                    label={t("weekday_410e15")}
                    value={`${props.value.weekday}`}
                    options={weekdays().map((label, day) => ({ value: `${day}`, label }))}
                    optionTestID={(day) => `automation-weekday-option-${day}`}
                    emptyText={t("no_weekdays_available_9ddd49")}
                    onChange={(day) => set({ weekday: Math.min(Number(day), 6) })}
                  />
                </View>
              </If>
            </View>
          }
        >
          <View class="min-w-[328px] flex-1 flex-row flex-wrap items-center gap-3">
            <Text class="text-sm font-medium text-foreground">{t("cron_expression_a2b283")}</Text>
            <Input
              testID="automation-cron"
              accessibilityLabel={t("cron_expression_a2b283")}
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
              {t("five_fields_minute_hour_day_month_weekday_9d3fa1")}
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
      title={create ? t("new_automation_527061") : t("edit_automation_cdf578")}
      create={create}
      enabled={form().enabled}
      notice={notice()}
      onDismissNotice={() => notice.set(undefined)}
      onEnabled={(enabled) => set({ enabled })}
      onClose={props.onClose}
      onSave={() => void save()}
    >
      <Field label={t("name_4406f4")}>
        <Input
          testID="automation-name"
          accessibilityLabel={t("name_4406f4")}
          autoFocus={create}
          value={form().name}
          placeholder={t("nightly_dependency_check_899161")}
          autoCorrect={false}
          autoCapitalize="none"
          onChange={({ value }) => set({ name: value })}
          class={INPUT}
        />
      </Field>
      <Field label={t("prompt_ccce72")}>
        <Input
          testID="automation-prompt"
          accessibilityLabel={t("prompt_ccce72")}
          multiline
          value={form().prompt}
          placeholder={t("describe_what_the_agent_should_do_c92c88")}
          autoCorrect={false}
          autoCapitalize="none"
          onChange={({ value }) => set({ prompt: value })}
          class={`${INPUT} h-16 py-2`}
        />
      </Field>
      <LaunchFields prefix="automation" value={form().launch} workspaces={form().workspaces} onChange={(launch: Launch) => set({ launch })} />
      <Section title={t("schedule_32465d")} note={form().schedule.timezone}>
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
