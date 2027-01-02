import { Text, View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Composer, SessionPicker, type ComposerState, type SessionPickerState } from "peno/native";
import { live } from "../../lib/live";
import { Icon, icons } from "../../ui";
import { ModelPicker } from "../picker/ModelPicker";

const state = live<SessionPickerState>(() => SessionPicker.state());
const composer = live<ComposerState>(() => Composer.state());

const ids = {
  agentPrefix: "agent-option-",
  modelPrefix: "model-option-",
  defaultModel: "model-option-default",
  multiplierPrefix: "model-multiplier-",
};

/** The composer's combined agent, model and thinking selector. */
export function SessionConfigPicker(): JSX.Element {
  const current = () => state();
  const agent = () => current()?.agents.find((entry) => entry.kind === current()?.agent);
  const open = () => composer()?.pickerOpen ?? false;
  const trigger = (
    <BaseButton
      testID="session-config-picker"
      accessibilityLabel={current()?.accessibleLabel ?? ""}
      expanded={open()}
      class={`h-8 min-w-0 max-w-[280px] flex-row items-center gap-2 rounded-[9px] border px-2.5 transition-colors motion-reduce:transition-none active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring ${
        open()
          ? "border-border/45 bg-accent hover:bg-accent"
          : "border-transparent hover:border-border/45 hover:bg-foreground/5"
      }`}
    >
      <If when={agent()}>
        {(entry) => <Icon svg={entry().icon} size={18} />}
      </If>
      <Text class="min-w-0 flex-1 truncate text-[13px] font-medium text-foreground">
        {current()?.label ?? ""}
      </Text>
      <View class="shrink-0 text-muted-foreground">
        <Icon svg={icons.chevronDown} size={14} tone="muted-foreground" />
      </View>
    </BaseButton>
  );
  return (
    <View class="min-w-0 shrink">
      <ModelPicker
        mode="session"
        ids={ids}
        agent={current()?.agent ?? ""}
        model={current()?.model ?? ""}
        started={current()?.started ?? false}
        controlledOpen={composer()?.pickerOpen ?? false}
        onOpenChange={(open) => (open ? Composer.openPicker() : Composer.closePicker())}
        trigger={trigger}
        onAgent={(kind) => SessionPicker.selectAgent(kind)}
        onModel={(kind, model) => SessionPicker.selectModel(kind, model)}
        onThinking={(kind, model, level) => SessionPicker.selectThinking(kind, model, level)}
      />
    </View>
  );
}
