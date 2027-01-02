import { t } from "nsh/i18n";
import { Image, signal, Text, View } from "nsh";
import { Input, Radio, RadioGroup } from "nsh/base";
import { Editors, type BotDialog as State, type BotForm, type Launch } from "peno/native";
import { live } from "../../lib/live";
import { Button } from "../../ui";
import { LaunchFields } from "./LaunchFields";
import { EditorDialog, Field, INPUT, Section } from "./parts";

const dialog = live<State>(() => Editors.botDialog());

function Document(props: {
  testID: string;
  filename: string;
  value: string;
  limit: number;
  hint: string;
  onChange: (value: string) => void;
}) {
  const focused = signal(false);
  const count = () => [...props.value].length;
  const long = () => count() > props.limit;
  return (
    <View class="w-full gap-1">
      <View class="w-full flex-row flex-wrap items-center gap-3">
        <View class="w-[120px] gap-1">
          <Text class="font-mono text-[13px] text-muted-foreground">{props.filename}</Text>
          <If when={!long()}>
            <Text testID={`${props.testID}-count`} class="text-xs tabular-nums text-muted-foreground">{`${count()} / ${props.limit}`}</Text>
          </If>
        </View>
        <Input
          testID={props.testID}
          accessibilityLabel={props.filename}
          multiline
          value={props.value}
          placeholder={props.hint}
          autoCorrect={false}
          autoCapitalize="none"
          onChange={({ value }) => props.onChange(value)}
          onFocus={() => focused.set(true)}
          onBlur={() => focused.set(false)}
          class={`${INPUT} min-w-[224px] flex-1 py-2`}
          style={{ height: focused() ? 140 : 48 }}
        />
      </View>
      <If when={long()}>
        <Text testID={`${props.testID}-count`} role="alert" class="text-xs text-destructive">
          {`${count()} / ${props.limit} — ${t("only_the_first_16_000_characters_are_sent_309297")}`}
        </Text>
      </If>
    </View>
  );
}

function Editor(props: { initial: BotForm }) {
  const form = signal<BotForm>(props.initial);
  const notice = signal<string | undefined>(undefined);
  const set = (patch: Partial<BotForm>) => form.set({ ...form(), ...patch });
  const create = props.initial.id === undefined || props.initial.id === null;
  const save = async () => {
    const result = await Editors.saveBot(form());
    if (result.error) notice.set(result.error);
  };
  return (
    <EditorDialog
      testID="bot-settings"
      overlayID="bot-settings-dialog"
      dismissID="bot-settings-dismiss"
      prefix="bot"
      noticeID="bot-settings-notice"
      title={create ? t("new_bot_55e047") : t("bot_settings_72d97e")}
      create={create}
      enabled={form().enabled}
      notice={notice()}
      onDismissNotice={() => notice.set(undefined)}
      onEnabled={(enabled) => set({ enabled })}
      onClose={() => Editors.closeBot()}
      onSave={() => void save()}
      extra={
        <If when={!create}>
          <Button testID="bot-delete" variant="danger" accessibilityLabel={t("delete_bot_8a1076")} onPress={() => Editors.deleteBot(props.initial.id ?? 0)}>
            {t("delete_53d772")}
          </Button>
        </If>
      }
    >
      <View class="w-full flex-row flex-wrap items-start gap-5">
        <Field label={t("avatar_7fa68e")}>
          <RadioGroup axis="horizontal" accessibilityLabel={t("avatar_7fa68e")} class="flex-row items-center gap-3">
            <Each of={props.initial.avatars} key={(avatar) => avatar.id}>
              {(avatar) => (
                <Radio
                  testID={`bot-avatar-${avatar().id}`}
                  accessibilityLabel={`${t("avatar_7fa68e")}: ${avatar().name}`}
                  checked={form().avatar === avatar().id}
                  onChange={({ checked }) => checked && set({ avatar: avatar().id })}
                  class={`size-[46px] items-center justify-center rounded-[14px] border-2 transition-colors motion-reduce:transition-none hover:bg-muted active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring ${
                    form().avatar === avatar().id ? "border-ring" : "border-transparent"
                  }`}
                  style={{ borderCurve: "continuous" }}
                >
                  <Image src={`data:image/svg+xml;utf8,${encodeURIComponent(avatar().svg)}`} accessible={false} class="size-[38px]" />
                </Radio>
              )}
            </Each>
          </RadioGroup>
        </Field>
        <Field label={t("name_4406f4")} class="min-w-[224px] flex-1">
          <Input
            testID="bot-name"
            accessibilityLabel={t("name_4406f4")}
            autoFocus={create}
            value={form().name}
            placeholder="Scout"
            autoCorrect={false}
            autoCapitalize="none"
            onChange={({ value }) => set({ name: value })}
            class={INPUT}
          />
        </Field>
      </View>
      <Field label={t("summary_fe56d8")}>
        <Input
          testID="bot-summary"
          accessibilityLabel={t("summary_fe56d8")}
          value={form().summary}
          placeholder={t("what_this_bot_is_for_in_one_sentence_91a6ad")}
          autoCorrect={false}
          autoCapitalize="none"
          onChange={({ value }) => set({ summary: value })}
          class={INPUT}
        />
      </Field>
      <LaunchFields prefix="bot" value={form().launch} workspaces={form().workspaces} onChange={(launch: Launch) => set({ launch })} />
      <Section title={t("persona_and_memory_d57f6f")} note={t("sent_with_every_message_8a8601")}>
        <Document
          testID="bot-soul"
          filename="SOUL.md"
          value={form().soul}
          limit={form().docLimit}
          hint={t("what_this_bot_is_for_and_how_it_should_work_d0996b")}
          onChange={(soul) => set({ soul })}
        />
        <Document
          testID="bot-memory"
          filename="MEMORY.md"
          value={form().memory}
          limit={form().docLimit}
          hint={t("durable_facts_and_preferences_for_this_bot_259745")}
          onChange={(memory) => set({ memory })}
        />
      </Section>
    </EditorDialog>
  );
}

export function BotDialog() {
  return <If when={dialog()?.form}>{(form) => <Editor initial={form()} />}</If>;
}
