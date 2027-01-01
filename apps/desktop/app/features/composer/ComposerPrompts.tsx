import { Scroll, signal, Text, View } from "nsh";
import { Button as BaseButton } from "nsh/base";
import {
  Composer as ComposerBridge,
  type ComposerState,
  type PermissionPrompt,
} from "peno/native";
import { tr } from "../../lib/i18n";
import { live } from "../../lib/live";
import { Button, Icon, icons } from "../../ui";

const composer = live<ComposerState>(() => ComposerBridge.state());

const SHIELD_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/><path d="M12 8v4"/><circle cx="12" cy="16" r="0.5" fill="currentColor"/></svg>';
const EYE_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M2 12Q12-4 22 12 12 28 2 12ZM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0"/></svg>';
const CHECK_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>';

/** Shown when the active agent is unavailable for a finished session. */
export function ComposerReadOnlyCard() {
  const state = () => composer();
  return (
    <View
      testID="composer-read-only"
      class="mb-10 min-h-[88px] w-full flex-row items-center gap-4 rounded-2xl bg-surface-subtle px-5 py-4"
    >
      <Icon svg={EYE_ICON} size={22} tone="muted-foreground" />
      <View class="min-w-0 flex-1 flex-col gap-1">
        <Text class="text-[15px] font-medium text-foreground">
          {tr(
            `${state()?.readOnlyName ?? ""} is unavailable`,
            `${state()?.readOnlyName ?? ""} 不可用`,
          )}
        </Text>
        <Text class="text-sm text-muted-foreground">
          {tr(
            "You can still read this session. Enable the agent to send a message.",
            "你仍可阅读此会话。启用智能体后即可发送消息。",
          )}
        </Text>
      </View>
      <Button
        testID="composer-open-agents"
        variant="outline"
        onPress={() => ComposerBridge.openAgents()}
      >
        {tr("Open agents…", "打开智能体设置…")}
      </Button>
    </View>
  );
}

function OptionIndicator(props: { multi: boolean; selected: boolean }) {
  return (
    <View
      class={`size-[18px] flex-none items-center justify-center border ${
        props.selected ? "border-primary bg-primary" : "border-input bg-transparent"
      } ${props.multi ? "rounded-[5px]" : "rounded-full"}`}
    >
      <If when={props.selected}>
        <If
          when={props.multi}
          else={<View class="size-1.5 rounded-full bg-primary-foreground" />}
        >
          <Icon svg={CHECK_ICON} size={12} tone="primary-foreground" />
        </If>
      </If>
    </View>
  );
}

function QuestionPrompt(props: { prompt: PermissionPrompt }) {
  const selectedKey = signal("");
  const selected = signal<string[]>([]);
  const prompt = () => props.prompt;
  const isSelected = (id: string) =>
    selectedKey() === prompt().key && selected().includes(id);
  const press = (id: string, multi: boolean) => {
    if (!multi) {
      ComposerBridge.respondPermission("select", [id]);
      return;
    }
    if (selectedKey() !== prompt().key) {
      selectedKey.set(prompt().key);
      selected.set([id]);
      return;
    }
    const current = selected();
    selected.set(
      current.includes(id) ? current.filter((value) => value !== id) : [...current, id],
    );
  };
  const submitCount = () =>
    selectedKey() === prompt().key ? selected().length : 0;
  return (
    <View class="w-full flex-col gap-2.5">
      <If
        when={
          (prompt().header !== null && prompt().header !== "") ||
          prompt().questionTotal > 1
        }
      >
        <View class="w-full flex-row items-center gap-2">
          <Text class="min-w-0 flex-1 truncate text-[11px] font-semibold text-muted-foreground">
            {prompt().header ?? ""}
          </Text>
          <If when={prompt().questionTotal > 1}>
            <Text class="flex-none rounded-full bg-muted px-1.5 py-px text-[11px] font-medium text-muted-foreground">
              {`${prompt().questionIndex + 1} / ${prompt().questionTotal}`}
            </Text>
          </If>
        </View>
      </If>
      <Text class="w-full text-[14.5px] font-semibold leading-[21px] text-foreground">
        {prompt().summary}
      </Text>
      <Scroll class="max-h-[360px] w-full">
        <View class="w-full flex-col gap-1.5">
          <Each of={prompt().options} key={(option) => option.id}>
            {(option, index) => (
              <BaseButton
                testID={`permission-choice-${index()}`}
                accessibilityLabel={option().name}
                role={prompt().multiSelect ? "checkbox" : "radio"}
                accessibilityState={{
                  checked: isSelected(option().id),
                }}
                class={`w-full flex-row items-center gap-2.5 rounded-[10px] border px-3 py-2.5 transition-colors motion-reduce:transition-none active:opacity-90 focus-visible:outline-2 focus-visible:outline-ring ${
                  isSelected(option().id)
                    ? "border-accent-line bg-secondary"
                    : "border-border bg-card hover:border-input hover:bg-muted"
                }`}
                onPress={() => press(option().id, prompt().multiSelect)}
              >
                <OptionIndicator
                  multi={prompt().multiSelect}
                  selected={isSelected(option().id)}
                />
                <View class="min-w-0 flex-1 flex-col gap-0.5">
                  <Text class="w-full text-[13px] font-medium leading-[18px] text-foreground">
                    {option().name}
                  </Text>
                  <If when={option().description !== null}>
                    <Text class="w-full text-xs leading-[17px] text-muted-foreground">
                      {option().description ?? ""}
                    </Text>
                  </If>
                </View>
              </BaseButton>
            )}
          </Each>
        </View>
      </Scroll>
      <If
        when={prompt().multiSelect}
        else={
          <If when={!prompt().hasReject}>
            <View class="w-full flex-row items-center gap-2">
              <View class="flex-1" />
              <Button
                testID="permission-choice-deny"
                variant="danger"
                onPress={() => ComposerBridge.respondPermission("deny", [])}
              >
                {tr("Deny", "拒绝")}
              </Button>
            </View>
          </If>
        }
      >
        <View class="w-full flex-row items-center gap-2">
          <If when={!prompt().hasReject}>
            <Button
              testID="permission-choice-deny"
              variant="danger"
              onPress={() => ComposerBridge.respondPermission("deny", [])}
            >
              {tr("Deny", "拒绝")}
            </Button>
          </If>
          <View class="flex-1" />
          <Button
            testID="permission-choice-submit"
            variant="primary"
            disabled={submitCount() === 0}
            onPress={() => {
              if (submitCount() === 0) return;
              ComposerBridge.respondPermission("select", selected());
              selectedKey.set("");
              selected.set([]);
            }}
          >
            {submitCount() > 0
              ? `${tr("Submit", "提交")} (${submitCount()})`
              : tr("Submit", "提交")}
          </Button>
        </View>
      </If>
    </View>
  );
}

function ApprovalPrompt(props: { prompt: PermissionPrompt }) {
  const prompt = () => props.prompt;
  return (
    <View class="w-full flex-col gap-3">
      <View class="min-h-[46px] w-full flex-row items-center gap-3 rounded-[10px] bg-surface-subtle px-4 py-3">
        <Icon svg={icons.terminal} size={17} tone="muted-foreground" />
        <Text class="max-w-[25%] truncate font-mono text-[13px] text-muted-foreground">
          {prompt().toolName}
        </Text>
        <Scroll class="max-h-[100px] flex-1">
          <Text
            testID="permission-request-details"
            class="w-full select-text font-mono text-sm leading-[21px] text-foreground"
          >
            {prompt().detail}
          </Text>
        </Scroll>
      </View>
      <View class="w-full flex-row items-center gap-2">
        <Button
          testID="permission-deny"
          variant="danger"
          onPress={() => ComposerBridge.respondPermission("deny", [])}
        >
          {tr("Deny", "拒绝")}
        </Button>
        <View class="flex-1" />
        <Button
          testID="permission-allow-session"
          variant="outline"
          accessibilityLabel={tr("Always Allow for Session", "本次会话始终允许")}
          onPress={() => ComposerBridge.respondPermission("allow-session", [])}
        >
          {tr("Allow for session", "本次会话始终允许")}
        </Button>
        <Button
          testID="permission-allow-once"
          variant="primary"
          accessibilityLabel={tr("Allow Once", "允许一次")}
          onPress={() => ComposerBridge.respondPermission("allow-once", [])}
        >
          {tr("Allow once", "允许一次")}
        </Button>
      </View>
    </View>
  );
}

/** Pending approval or question prompt above the composer. */
export function ComposerPermissionBar() {
  const prompt = () => composer()?.permission;
  return (
    <If when={prompt() !== undefined && prompt() !== null}>
      <View
        testID="permission-bar"
        role="alert"
        accessibilityLabel={
          prompt()?.kind === "question"
            ? tr("Agent question", "智能体提问")
            : tr("Approval required", "需要审批")
        }
        accessibilityLiveRegion="assertive"
        class="w-full flex-col gap-5 rounded-[18px] border border-accent-line bg-card p-5"
      >
        <View class="w-full flex-row items-center gap-3">
          <View class="size-9 flex-none items-center justify-center rounded-lg bg-secondary text-accent-ink">
            <Icon svg={SHIELD_ICON} size={20} tone="accent-ink" />
          </View>
          <Text class="min-w-0 flex-1 text-[17px] font-semibold text-foreground">
            {prompt()?.title ?? ""}
          </Text>
          <Text class="max-w-[28%] truncate text-[13px] text-muted-foreground">
            {prompt()?.context ?? ""}
          </Text>
        </View>
        <If
          when={prompt()?.kind === "question"}
          else={<ApprovalPrompt prompt={prompt()!} />}
        >
          <QuestionPrompt prompt={prompt()!} />
        </If>
      </View>
    </If>
  );
}
