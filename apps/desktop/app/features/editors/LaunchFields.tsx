import { computed, effect, View } from "nsh";
import { Models, type Launch, type WorkspaceChoice } from "peno/native";
import { tr } from "../../lib/i18n";
import { icons, Select } from "../../ui";
import { ModelPicker, PickerTrigger } from "../picker/ModelPicker";
import { catalogs } from "../picker/store";
import { Field } from "./parts";

const STANDALONE = "__standalone__";
const DEFAULT = "__default__";

const folderName = (path: string) => path.split(/[/\\]/).filter(Boolean).pop() ?? path;

/** Workspace, agent, model, thinking level and permissions of a launch. */
export function LaunchFields(props: {
  prefix: "bot" | "automation";
  value: Launch;
  workspaces: WorkspaceChoice[];
  onChange: (next: Launch) => void;
}) {
  const standalone = () => props.prefix === "bot";
  const agentKind = computed(() => props.value.agent);
  const modelKey = computed(() => props.value.model);
  const agent = () => catalogs()?.agents.find((entry) => entry.kind === agentKind());
  const row = () => (modelKey() === "" ? agent()?.fallback : agent()?.models.find((model) => model.key === modelKey()));
  const set = (patch: Partial<Launch>) => props.onChange({ ...props.value, ...patch });

  effect(() => {
    if (standalone()) Models.ensure(agentKind());
    if (modelKey() !== "") Models.ensureThinking(agentKind(), modelKey());
  });
  // A level the model does not offer is dropped once its levels are known.
  effect(() => {
    const current = row();
    const effort = props.value.effort;
    if (effort !== "" && current?.levelsKnown && !current.levels.some((level) => level.value === effort)) {
      set({ effort: "" });
    }
  });

  const selectAgent = (kind: string) => {
    Models.ensure(kind);
    const next = catalogs()?.agents.find((entry) => entry.kind === kind);
    const supported = next?.permissionModes.some((mode) => mode.value === props.value.permission);
    set({
      agent: kind,
      model: "",
      modelName: "",
      effort: "",
      permission: supported ? props.value.permission : (next?.defaultPermission ?? props.value.permission),
    });
  };
  const selectModel = (kind: string, key: string) => {
    if (kind !== props.value.agent) selectAgent(kind);
    if (key === props.value.model) return;
    // Never carry a hidden level onto a model whose levels are still unknown.
    const model = catalogs()
      ?.agents.find((entry) => entry.kind === kind)
      ?.models.find((entry) => entry.key === key);
    const kept = model?.levels.some((level) => level.value === props.value.effort);
    set({ model: key, modelName: model?.name ?? "", effort: kept ? props.value.effort : "" });
  };

  const workspaceOptions = () => [
    ...(standalone()
      ? [{ value: STANDALONE, label: tr("None (standalone)", "无（独立运行）"), description: tr("Runs in the bot's own home folder.", "在 Bot 自己的主目录中运行。") }]
      : []),
    ...props.workspaces.map((workspace) => ({ value: workspace.path, label: workspace.name, description: workspace.path })),
  ];
  const workspaceLabel = () => {
    const path = props.value.workspace;
    if (path !== "") return props.workspaces.find((entry) => entry.path === path)?.name ?? folderName(path);
    return standalone() ? tr("None (standalone)", "无（独立运行）") : tr("Select a workspace", "选择工作区");
  };
  const modelLabel = () =>
    modelKey() === "" ? tr("Default", "默认") : (row()?.name ?? (props.value.modelName || modelKey()));
  const levels = () => row()?.levels ?? [];
  const levelLabel = () =>
    levels().find((level) => level.value === props.value.effort)?.label ??
    (props.value.effort === "" ? tr("Default", "默认") : props.value.effort);
  const ids = {
    agentPrefix: `${props.prefix}-agent-option-`,
    modelPrefix: `${props.prefix}-model-option-`,
    defaultModel: `${props.prefix}-model-option-default`,
    multiplierPrefix: `${props.prefix}-model-multiplier-`,
  };
  return (
    <View class="w-full gap-4">
      <View class="w-full flex-row flex-wrap gap-5">
        <Field label={standalone() ? tr("Workspace (optional)", "工作区（可选）") : tr("Workspace", "工作区")} class="min-w-[224px] flex-1">
          <Select
            testID={`${props.prefix}-workspace`}
            label={tr("Workspace", "工作区")}
            value={props.value.workspace === "" && standalone() ? STANDALONE : props.value.workspace}
            display={workspaceLabel()}
            icon={icons.folderOpen}
            options={workspaceOptions()}
            optionTestID={(value) =>
              `${props.prefix}-workspace-option-${workspaceOptions().findIndex((option) => option.value === value)}`
            }
            emptyText={tr("No workspaces available.", "暂无可选工作区。")}
            onChange={(value) => set({ workspace: value === STANDALONE ? "" : value })}
          />
        </Field>
        <Field label={tr("Agent", "智能体")} class="min-w-[224px] flex-1">
          <ModelPicker
            mode="form"
            ids={ids}
            agent={agentKind()}
            model={modelKey()}
            onAgent={selectAgent}
            onModel={selectModel}
            trigger={
              <PickerTrigger
                testID={`${props.prefix}-agent`}
                label={tr("Agent", "智能体")}
                text={agent()?.name ?? "—"}
                icon={agent()?.icon}
              />
            }
          />
        </Field>
      </View>
      <View class="w-full flex-row flex-wrap gap-5">
        <Field label={tr("Model", "模型")} class="min-w-[224px] flex-1">
          <ModelPicker
            mode="form"
            ids={ids}
            agent={agentKind()}
            model={modelKey()}
            onAgent={selectAgent}
            onModel={selectModel}
            trigger={<PickerTrigger testID={`${props.prefix}-model`} label={tr("Model", "模型")} text={modelLabel()} />}
          />
        </Field>
        <If when={levels().length > 0}>
          <Field label={tr("Thinking level", "思考程度")} class="min-w-[224px] flex-1">
            <Select
              testID={`${props.prefix}-effort`}
              label={tr("Thinking level", "思考程度")}
              value={props.value.effort || DEFAULT}
              display={levelLabel()}
              options={[{ value: DEFAULT, label: tr("Default", "默认") }, ...levels()]}
              optionTestID={(value) => `${props.prefix}-effort-option-${value === DEFAULT ? "default" : value}`}
              emptyText={tr("No thinking levels available.", "暂无可选思考程度。")}
              onChange={(value) => set({ effort: value === DEFAULT ? "" : value })}
            />
          </Field>
        </If>
      </View>
      <Field label={tr("Permissions", "权限")}>
        <Select
          testID={`${props.prefix}-permission`}
          label={tr("Permissions", "权限")}
          value={props.value.permission}
          icon={icons.shield}
          options={agent()?.permissionModes ?? []}
          optionTestID={(value) => `${props.prefix}-permission-option-${value}`}
          emptyText={tr("No permission modes available.", "暂无可选权限模式。")}
          onChange={(permission) => set({ permission })}
        />
      </Field>
    </View>
  );
}
