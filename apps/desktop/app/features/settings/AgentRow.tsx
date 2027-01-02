import { t } from "nsh/i18n";
import { effect, platform, signal, Text, View, Clipboard, openUrl } from "nsh";
import { Button as BaseButton, Collapsible } from "nsh/base";
import { Agents, type AgentRow as Agent } from "peno/native";
import { Button, Icon, IconButton, icons, Select, Switch, TextField, HelpText } from "../../ui";

const DEFAULT = "__default__";

function errorMessage(code: string): string {
  switch (code) {
    case "nodeMissing":
      return t("install_node_js_and_npm_then_retry_or_use_the_in_88e158");
    case "nodeVersion":
      return t("this_package_requires_a_different_node_js_versio_3315cb");
    case "verification":
      return t("the_download_could_not_be_verified_nothing_was_i_192fb3");
    case "network":
      return t("download_failed_check_your_connection_or_proxy_a_7cb82c");
    case "permission":
      return t("check_write_permissions_for_your_user_directory__0b6156");
    case "conflict":
      return t("a_file_already_exists_at_the_install_location_ch_36191a");
    case "notDetected":
      return t("installed_but_not_detected_expand_the_row_and_en_7f8f0d");
    case "rescan":
      return t("could_not_verify_installation_check_the_peno_ser_33c206");
    default:
      return t("could_not_install_the_command_retry_or_follow_th_072ce8");
  }
}

const busy = (agent: Agent) =>
  agent.phase === "installing" || agent.phase === "cancelling" || agent.phase === "detecting";

const unverified = (agent: Agent) => agent.error === "notDetected" || agent.error === "rescan";

function statusLabel(agent: Agent): string {
  if (agent.phase === "installing") return t("installing_e742b9");
  if (agent.phase === "cancelling") return t("cancelling_aaa701");
  if (agent.phase === "detecting") return t("detecting_d56da9");
  if (!agent.available) {
    if (agent.phase !== "failed") return t("not_detected_2f54fa");
    return unverified(agent) ? t("not_verified_96566c") : t("install_failed_b59afb");
  }
  if (!agent.enabled) return t("disabled_05f946");
  return agent.custom ? t("custom_aeacd8") : t("detected_3cec89");
}

function statusClass(agent: Agent): string {
  if (!agent.available && agent.phase === "failed") return "text-destructive";
  return agent.enabled && !busy(agent) ? "text-success" : "text-muted-foreground";
}

/** Opens the official install guide, or offers to copy its URL when it cannot open. */
function GuideButton(props: { agent: Agent }) {
  const failed = signal(false);
  const label = () => (failed() ? t("copy_url_5e3ef3") : t("install_guide_987b3e"));
  const press = async () => {
    const url = props.agent.installGuide;
    if (failed()) failed.set((await Clipboard.writeText(url)) === "failed");
    else failed.set(!(await openUrl(url).catch(() => ({ opened: false }))).opened);
  };
  return (
    <Button
      testID={`agent-guide-${props.agent.kind}`}
      variant="ghost"
      size="sm"
      accessibilityLabel={`${props.agent.name} ${label()}`}
      onPress={() => void press()}
    >
      {label()}
    </Button>
  );
}

function InstallAction(props: { agent: Agent }) {
  const label = () => {
    const { phase } = props.agent;
    if (phase === "installing" || phase === "cancelling") return t("cancel_bd576c");
    if (phase === "detecting" || (phase === "failed" && unverified(props.agent))) return t("rescan_f50771");
    return phase === "failed" ? t("retry_56a418") : t("install_7c3521");
  };
  return (
    <If when={props.agent.canInstall} else={<GuideButton agent={props.agent} />}>
      <Button
        testID={`agent-install-${props.agent.kind}`}
        variant={busy(props.agent) ? "ghost" : "outline"}
        size="sm"
        icon={props.agent.phase === "idle" ? icons.download : undefined}
        disabled={props.agent.phase === "cancelling" || props.agent.phase === "detecting"}
        accessibilityLabel={`${label()} ${props.agent.name}`}
        onPress={() =>
          props.agent.phase === "installing"
            ? Agents.cancelInstall(props.agent.kind)
            : Agents.install(props.agent.kind)
        }
      >
        {label()}
      </Button>
    </If>
  );
}

function SignInHint(props: { agent: Agent }) {
  const copied = signal(false);
  const instructions = () =>
    platform.os === "windows"
      ? t("to_sign_in_run_in_powershell_640d93")
      : t("to_sign_in_run_in_terminal_551945");
  const copy = async () => copied.set((await Clipboard.writeText(props.agent.signInCommand)) !== "failed");
  return (
    <View class="w-full flex-row items-center gap-2 pb-2 pl-10">
      <Text testID={`agent-login-${props.agent.kind}`} class="min-w-0 flex-1 text-xs text-muted-foreground select-text">
        {`${instructions()} ${props.agent.signInCommand}`}
      </Text>
      <Button variant="outline" size="sm" onPress={() => void copy()}>
        {copied() ? t("copied_2e84b8") : t("copy_command_1939fa")}
      </Button>
      <IconButton
        testID={`agent-login-dismiss-${props.agent.kind}`}
        label={t("dismiss_sign_in_instructions_fac05e")}
        icon={icons.close}
        onPress={() => Agents.dismissSignIn(props.agent.kind)}
      />
    </View>
  );
}

function FieldName(props: { children: string }) {
  return <Text class="w-32 text-sm font-medium text-foreground">{props.children}</Text>;
}

/** Saves on every keystroke; the draft ignores late echoes of its own edits. */
function LaunchInput(props: { testID: string; label: string; value: string; placeholder: string; onChange: (value: string) => void }) {
  const draft = signal(props.value);
  let pending: string[] = [];
  let seen = props.value;
  effect(() => {
    const saved = props.value;
    // Other state changes rerun this too; only a new saved value may replace the draft.
    if (saved === seen) return;
    seen = saved;
    const echo = pending.indexOf(saved);
    if (echo >= 0) pending = pending.slice(echo + 1);
    else draft.set(saved);
  });
  return (
    <TextField
      testID={props.testID}
      label={props.label}
      value={draft()}
      placeholder={props.placeholder}
      onChange={(value) => {
        draft.set(value);
        pending.push(value);
        props.onChange(value);
      }}
    />
  );
}

type Field = "command" | "args" | "env" | "effort";

function LaunchField(props: { agent: Agent; field: Field }) {
  const label = () =>
    ({
      command: t("command_aa1c16"),
      args: t("arguments_14eec4"),
      env: t("environment_328f58"),
      effort: t("thinking_level_6bbc6f"),
    })[props.field];
  const value = () =>
    ({ command: props.agent.command, args: props.agent.arguments, env: props.agent.env, effort: props.agent.effort })[
      props.field
    ];
  const placeholder = () =>
    ({
      command: props.agent.detectedCommand,
      args: t("no_extra_arguments_cf3978"),
      env: t("no_environment_override_ca4a75"),
      effort: "",
    })[props.field];
  const save = (next: string) => Agents.setLaunch(props.agent.kind, props.field, next);
  const id = () => `agent-launch-${props.field}-${props.agent.kind}`;
  return (
    <View class="w-full flex-row items-center gap-3">
      <FieldName>{label()}</FieldName>
      <View class="min-w-0 flex-1">
        <If
          when={props.field === "effort"}
          else={
            <LaunchInput
              testID={id()}
              label={`${label()} ${props.agent.name}`}
              value={value()}
              placeholder={placeholder()}
              onChange={save}
            />
          }
        >
          <Select
            testID={id()}
            label={`${label()} ${props.agent.name}: ${props.agent.effortLabel}`}
            value={props.agent.effort || DEFAULT}
            display={props.agent.effortLabel}
            options={[{ value: DEFAULT, label: t("default_c6bdc5") }, ...props.agent.effortOptions]}
            optionTestID={(option) =>
              `agent-launch-effort-option-${props.agent.kind}-${option === DEFAULT ? "default" : option}`
            }
            emptyText={t("no_thinking_levels_available_56ae1a")}
            onChange={(next) => save(next === DEFAULT ? "" : next)}
          />
        </If>
      </View>
      <View class="w-[62px] items-end">
        <If when={value().trim() !== ""}>
          <Button
            testID={`agent-launch-${props.field}-reset-${props.agent.kind}`}
            variant="ghost"
            accessibilityLabel={`${t("reset_efa102")} ${props.agent.name} ${label()}`}
            onPress={() => save("")}
          >
            {t("reset_efa102")}
          </Button>
        </If>
      </View>
    </View>
  );
}

function ModelCatalog(props: { agent: Agent }) {
  const status = () => {
    const agent = props.agent;
    if (agent.modelsLoading) return t("refreshing_models_01e77f");
    if (agent.modelError) return `${t("refresh_failed_47dd34")} · ${agent.modelCount}: ${agent.modelError}`;
    if (agent.modelsLoaded) return `${agent.modelCount} ${t("models_available_329b90")}`;
    return t("models_not_loaded_e10c45");
  };
  const action = () =>
    props.agent.modelsLoading ? t("refreshing_models_01e77f") : t("refresh_models_e97e14");
  return (
    <View class="w-full flex-row items-center gap-3">
      <FieldName>{t("model_catalog_31045f")}</FieldName>
      <Text
        testID={`agent-models-status-${props.agent.kind}`}
        class={`truncate min-w-0 flex-1 text-sm ${props.agent.modelError ? "text-destructive" : "text-muted-foreground"}`}
      >
        {status()}
      </Text>
      <If when={props.agent.available}>
        <IconButton
          testID={`agent-models-refresh-${props.agent.kind}`}
          label={`${action()} ${props.agent.name}`}
          icon={icons.refresh}
          tooltip
          spinning={props.agent.modelsLoading}
          disabled={props.agent.modelsLoading}
          onPress={() => Agents.refreshModels(props.agent.kind)}
        />
      </If>
    </View>
  );
}

function LaunchPanel(props: { agent: Agent }) {
  return (
    <View class="mt-0.5 mb-[9px] w-full gap-[18px] rounded-[13px] bg-settings-nav-bg p-5">
      <LaunchField agent={props.agent} field="command" />
      <If when={props.agent.available}>
        <LaunchField agent={props.agent} field="args" />
        <LaunchField agent={props.agent} field="env" />
        <If when={props.agent.effortOptions.length > 0}>
          <LaunchField agent={props.agent} field="effort" />
        </If>
      </If>
      <ModelCatalog agent={props.agent} />
      <If when={!props.agent.available}>
        <View class="w-full gap-2">
          <HelpText>
            {t("already_installed_enter_the_full_path_to_the_exe_ac5e64")}
          </HelpText>
          <If when={props.agent.installSource}>
            {(source) => (
              <View class="w-full flex-row items-center gap-2">
                <Text class="min-w-0 flex-1 text-xs text-muted-foreground select-text">
                  {`${source()} → ${props.agent.installPath}`}
                </Text>
                <If when={props.agent.phase !== "failed"}>
                  <GuideButton agent={props.agent} />
                </If>
              </View>
            )}
          </If>
        </View>
      </If>
    </View>
  );
}

export function AgentRow(props: { agent: Agent }) {
  const open = signal(false);
  effect(() => {
    if (open() && props.agent.available) Agents.ensureModels(props.agent.kind);
  });
  const toggle = () => open.set(!open());
  const label = () =>
    `${open() ? t("hide_037247") : t("show_56493f")} ${props.agent.name}, ${statusLabel(props.agent)}`;
  return (
    <View testID={`agent-row-${props.agent.kind}`} class="w-full border-t border-border">
      <Collapsible open={open()} reveal content={<LaunchPanel agent={props.agent} />}>
        <View
          testID={`agent-header-${props.agent.kind}`}
          class="relative w-full flex-row items-center rounded-lg transition-colors motion-reduce:transition-none hover:bg-muted"
        >
          <BaseButton
            testID={`agent-launch-${props.agent.kind}`}
            accessibilityLabel={label()}
            expanded={open()}
            onPress={toggle}
            class="min-h-[43px] w-full flex-row items-center rounded-lg pr-[148px] active:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
          >
            <View class="w-[63%] flex-row items-center gap-3 pr-3">
              <View class="w-7 items-center">
                <Icon svg={props.agent.icon} size={19} />
              </View>
              <Text class="text-sm font-medium text-foreground">{props.agent.name}</Text>
              <If when={props.agent.version}>
                {(version) => (
                  <Text
                    testID={`agent-version-${props.agent.kind}`}
                    class="truncate min-w-0 flex-1 text-xs text-muted-foreground"
                  >
                    {version()}
                  </Text>
                )}
              </If>
            </View>
            <If when={busy(props.agent)}>
              <View class="mr-1 animate-spin motion-reduce:animate-none">
                <Icon svg={icons.refresh} size={14} tone="brand-accent" />
              </View>
            </If>
            <Text
              role="status"
              accessibilityLiveRegion="polite"
              class={`min-w-0 flex-1 text-[13px] ${statusClass(props.agent)}`}
            >
              {statusLabel(props.agent)}
            </Text>
            <View
              testID={`agent-chevron-${props.agent.kind}`}
              class={`absolute right-0 size-7 items-center justify-center transition-transform motion-reduce:transition-none ${open() ? "rotate-90" : "rotate-0"}`}
            >
              <Icon svg={icons.chevronRight} size={15} tone="muted-foreground" />
            </View>
          </BaseButton>
          {/* The trailing action stays outside the disclosure's hit target. */}
          <View class="absolute right-[52px]">
            <If when={props.agent.available && !busy(props.agent)} else={<InstallAction agent={props.agent} />}>
              <Switch
                testID={`agent-toggle-${props.agent.kind}`}
                label={`${props.agent.enabled ? t("disable_a64e4c") : t("enable_14b3b9")} ${props.agent.name}`}
                checked={props.agent.enabled}
                onChange={(next) => Agents.setEnabled(props.agent.kind, next)}
              />
            </If>
          </View>
        </View>
      </Collapsible>
      <If when={!props.agent.available && props.agent.phase === "failed"}>
        <View class="w-full flex-row items-center gap-2 pb-2 pl-10">
          <Text
            testID={`agent-install-error-${props.agent.kind}`}
            role="alert"
            accessibilityLiveRegion="assertive"
            class="min-w-0 flex-1 text-xs text-destructive"
          >
            {errorMessage(props.agent.error ?? "failed")}
          </Text>
          <GuideButton agent={props.agent} />
        </View>
      </If>
      <If when={props.agent.available && !props.agent.custom && props.agent.phase === "installed"}>
        <SignInHint agent={props.agent} />
      </If>
    </View>
  );
}
