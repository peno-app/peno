import { effect } from "nsh";
import { Models, type DefaultChoice } from "peno/native";
import { tr } from "../../lib/i18n";
import { live } from "../../lib/live";
import { ModelPicker, PickerTrigger } from "./ModelPicker";
import { catalogs } from "./store";

const choice = live<DefaultChoice>(() => Models.defaultChoice());

const ids = {
  agentPrefix: "default-agent-",
  modelPrefix: "default-model-option-",
  defaultModel: "default-model-default",
  multiplierPrefix: "default-model-multiplier-",
};

/** Agent, model and thinking level of new sessions, as one select. */
export function DefaultConfigSelect() {
  effect(() => {
    const current = choice();
    if (!current?.hasAgent) return;
    Models.ensure(current.agent);
    if (current.model !== "") Models.ensureThinking(current.agent, current.model);
  });
  const icon = () => {
    if (!choice()?.hasAgent) return undefined;
    return catalogs()?.agents.find((agent) => agent.kind === choice()?.agent)?.icon;
  };
  return (
    <ModelPicker
      mode="defaults"
      ids={ids}
      agent={choice()?.agent ?? ""}
      model={choice()?.model ?? ""}
      onAgent={(kind) => Models.setDefaultAgent(kind)}
      onModel={(kind, model) => Models.setDefaultModel(kind, model)}
      onThinking={(kind, model, level) => Models.setDefaultThinking(kind, model, level)}
      trigger={
        <PickerTrigger
          testID="default-config-select"
          label={tr("Default configuration", "默认配置")}
          text={choice()?.label ?? ""}
          icon={icon()}
        />
      }
    />
  );
}
