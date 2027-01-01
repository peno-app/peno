import { Text, View } from "nsh";
import { Agents, type AgentsState } from "peno/native";
import { tr } from "../../lib/i18n";
import { live } from "../../lib/live";
import { Button, icons, Select, Switch, FieldLabel, SectionTitle } from "../../ui";
import { DefaultConfigSelect } from "../picker/DefaultConfigSelect";
import { AgentRow } from "./AgentRow";

const agents = live<AgentsState>(() => Agents.state());

function FieldName(props: { children: string }) {
  return (
    <View class="w-[132px]">
      <FieldLabel>{props.children}</FieldLabel>
    </View>
  );
}

function Defaults(props: { state: AgentsState }) {
  const permission = () => tr("Default permissions", "默认权限方式");
  const reuse = () => tr("Reuse last selection", "沿用上次选择");
  const configurable = () => props.state.hasAgent && props.state.permissions.length > 0;
  const display = () => {
    if (configurable()) return undefined;
    return props.state.hasAgent ? tr("Not configurable", "不可配置") : tr("None", "暂无可用");
  };
  return (
    <View class="mt-2.5 gap-3" style={{ opacity: props.state.hasAgent ? 1 : 0.55 }}>
      <View class="w-full flex-row items-center gap-2">
        <FieldName>{tr("Default configuration", "默认配置")}</FieldName>
        <View class="min-w-0 flex-1">
          <DefaultConfigSelect />
        </View>
      </View>
      <View class="w-full flex-row items-center gap-2">
        <FieldName>{permission()}</FieldName>
        <View class="min-w-0 flex-1">
          <Select
            testID="default-permission-select"
            label={tr("Default Permission Mode for New Sessions", "新会话默认权限方式")}
            value={props.state.permission}
            display={display()}
            icon={icons.shield}
            disabled={!configurable()}
            options={props.state.permissions}
            optionTestID={(value) => `default-permission-option-${value}`}
            emptyText={tr("No permission modes available.", "暂无可选权限方式。")}
            onChange={(mode) => Agents.setPermissionMode(props.state.defaultAgent, mode)}
          />
        </View>
      </View>
      <View class="flex-row items-center gap-2">
        <FieldName>{reuse()}</FieldName>
        <View class="min-w-0 flex-1 flex-row items-center gap-3">
          <Text class="min-w-0 flex-1 text-[13px] leading-[19px] text-muted-foreground">
            {tr(
              "New sessions reuse the last agent, model and permissions chosen in this workspace, then the last choice overall. Turn off to always use the defaults above.",
              "新会话沿用此工作区上次选择的智能体、模型与权限，其次沿用全局上次选择。关闭后将始终使用上方默认配置。",
            )}
          </Text>
          <Switch
            testID="setting-remember-last-used"
            label={reuse()}
            checked={props.state.rememberLastUsed}
            onChange={(next) => Agents.setRememberLastUsed(next)}
          />
        </View>
      </View>
    </View>
  );
}

function Panel(props: { state: AgentsState }) {
  const hint = () => {
    if (!props.state.hasCommand) {
      return tr(
        "No local agents detected. Install one to start a session, or expand a row to set an existing command.",
        "尚未检测到本地智能体。安装一个即可开始新会话，或展开对应行填写已有的启动命令。",
      );
    }
    if (!props.state.hasAgent) return tr("Enable an agent below to start a session.", "请先启用一个智能体，再开始新会话。");
    return tr(
      "New installs are enabled automatically. Already installed? Expand a row to set the command.",
      "首次安装后自动启用。已安装但未检测到？展开对应行，填写启动命令。",
    );
  };
  return (
    <View class="w-full pt-6">
      <SectionTitle>{tr("New sessions", "新会话")}</SectionTitle>
      <Defaults state={props.state} />
      <View class="mt-[30px] mb-2 flex-row items-center justify-between">
        <SectionTitle>{tr("Local Agents", "本地智能体")}</SectionTitle>
        <Button testID="agents-refresh" variant="outline" icon={icons.refresh} onPress={() => Agents.rescan()}>
          {tr("Rescan", "重新扫描")}
        </Button>
      </View>
      <If when={!props.state.hasAgent || !props.state.allCommands}>
        <Text testID="agents-install-hint" class="mb-3 text-[13px] leading-[19px] text-muted-foreground">
          {hint()}
        </Text>
      </If>
      <Each of={props.state.agents} key={(agent) => agent.kind}>
        {(agent) => <AgentRow agent={agent()} />}
      </Each>
    </View>
  );
}

export function AgentsTab() {
  return <If when={agents()}>{(state) => <Panel state={state()} />}</If>;
}
