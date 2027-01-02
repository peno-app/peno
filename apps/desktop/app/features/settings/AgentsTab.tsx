import { t } from "nsh/i18n";
import { Text, View } from "nsh";
import { Agents, type AgentsState } from "peno/native";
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
  const permission = () => t("default_permissions_23af81");
  const reuse = () => t("reuse_last_selection_37da9d");
  const configurable = () => props.state.hasAgent && props.state.permissions.length > 0;
  const display = () => {
    if (configurable()) return undefined;
    return props.state.hasAgent ? t("not_configurable_3fb988") : t("none_807213");
  };
  return (
    <View class="mt-2.5 gap-3" style={{ opacity: props.state.hasAgent ? 1 : 0.55 }}>
      <View class="w-full flex-row items-center gap-2">
        <FieldName>{t("default_configuration_2b670c")}</FieldName>
        <View class="min-w-0 flex-1">
          <DefaultConfigSelect />
        </View>
      </View>
      <View class="w-full flex-row items-center gap-2">
        <FieldName>{permission()}</FieldName>
        <View class="min-w-0 flex-1">
          <Select
            testID="default-permission-select"
            label={t("default_permission_mode_for_new_sessions_a4680e")}
            value={props.state.permission}
            display={display()}
            icon={icons.shield}
            disabled={!configurable()}
            options={props.state.permissions}
            optionTestID={(value) => `default-permission-option-${value}`}
            emptyText={t("no_permission_modes_available_8a564e")}
            onChange={(mode) => Agents.setPermissionMode(props.state.defaultAgent, mode)}
          />
        </View>
      </View>
      <View class="flex-row items-center gap-2">
        <FieldName>{reuse()}</FieldName>
        <View class="min-w-0 flex-1 flex-row items-center gap-3">
          <Text class="min-w-0 flex-1 text-[13px] leading-[19px] text-muted-foreground">
            {t("new_sessions_reuse_the_last_agent_model_and_perm_3e1cdd")}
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
      return t("no_local_agents_detected_install_one_to_start_a__44613c");
    }
    if (!props.state.hasAgent) return t("enable_an_agent_below_to_start_a_session_d7284f");
    return t("new_installs_are_enabled_automatically_already_i_5b1f4b");
  };
  return (
    <View class="w-full pt-6">
      <SectionTitle>{t("new_sessions_7c1dce")}</SectionTitle>
      <Defaults state={props.state} />
      <View class="mt-[30px] mb-2 flex-row items-center justify-between">
        <SectionTitle>{t("local_agents_85695a")}</SectionTitle>
        <Button testID="agents-refresh" variant="outline" icon={icons.refresh} onPress={() => Agents.rescan()}>
          {t("rescan_f50771")}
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
