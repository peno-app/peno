import { effect, platform, signal, Text, View, Clipboard, openUrl } from "nsh";
import { Button as BaseButton, Collapsible } from "nsh/base";
import { Agents, type AgentRow as Agent } from "peno/native";
import { tr } from "../../lib/i18n";
import { Button, Icon, IconButton, icons, Select, Switch, TextField, HelpText } from "../../ui";

const DEFAULT = "__default__";

function errorMessage(code: string): string {
  switch (code) {
    case "nodeMissing":
      return tr("Install Node.js and npm, then retry or use the install guide.", "未找到 Node.js 或 npm，请安装后重试，或查看安装指南。");
    case "nodeVersion":
      return tr("This package requires a different Node.js version. Check the install guide.", "Node.js 版本不兼容，请按安装指南更新后重试。");
    case "verification":
      return tr("The download could not be verified. Nothing was installed. Retry or use the official guide.", "安装包校验失败，未安装。请重试或查看官方安装指南。");
    case "network":
      return tr("Download failed. Check your connection or proxy and retry.", "下载失败，请检查网络或代理后重试。");
    case "permission":
      return tr("Check write permissions for your user directory or install manually.", "请检查用户目录的写入权限，或按指南手动安装。");
    case "conflict":
      return tr("A file already exists at the install location. Check the command path.", "安装位置已有同名文件，未覆盖。请检查启动命令路径。");
    case "notDetected":
      return tr("Installed but not detected. Expand the row and enter the full command path.", "已安装但未检测到，请展开此行填写完整的启动命令路径。");
    case "rescan":
      return tr("Could not verify installation. Check the Peno service and rescan.", "无法确认安装结果，请检查 Peno 后台服务并重新扫描。");
    default:
      return tr("Could not install the command. Retry or follow the install guide.", "命令行工具安装失败，请重试或查看安装指南。");
  }
}

const busy = (agent: Agent) =>
  agent.phase === "installing" || agent.phase === "cancelling" || agent.phase === "detecting";

const unverified = (agent: Agent) => agent.error === "notDetected" || agent.error === "rescan";

function statusLabel(agent: Agent): string {
  if (agent.phase === "installing") return tr("Installing…", "安装中…");
  if (agent.phase === "cancelling") return tr("Cancelling…", "取消中…");
  if (agent.phase === "detecting") return tr("Detecting…", "检测中…");
  if (!agent.available) {
    if (agent.phase !== "failed") return tr("Not detected", "未检测到");
    return unverified(agent) ? tr("Not verified", "待检测") : tr("Install failed", "安装失败");
  }
  if (!agent.enabled) return tr("Disabled", "已停用");
  return agent.custom ? tr("Custom", "自定义") : tr("Detected", "已检测");
}

function statusClass(agent: Agent): string {
  if (!agent.available && agent.phase === "failed") return "text-destructive";
  return agent.enabled && !busy(agent) ? "text-success" : "text-muted-foreground";
}

/** Opens the official install guide, or offers to copy its URL when it cannot open. */
function GuideButton(props: { agent: Agent }) {
  const failed = signal(false);
  const label = () => (failed() ? tr("Copy URL", "复制网址") : tr("Install guide", "安装指南"));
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
    if (phase === "installing" || phase === "cancelling") return tr("Cancel", "取消");
    if (phase === "detecting" || (phase === "failed" && unverified(props.agent))) return tr("Rescan", "重新扫描");
    return phase === "failed" ? tr("Retry", "重试") : tr("Install", "安装");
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
      ? tr("To sign in, run in PowerShell:", "如需登录，请在 PowerShell 中运行：")
      : tr("To sign in, run in Terminal:", "如需登录，请在终端运行：");
  const copy = async () => copied.set((await Clipboard.writeText(props.agent.signInCommand)) !== "failed");
  return (
    <View class="w-full flex-row items-center gap-2 pb-2 pl-10">
      <Text testID={`agent-login-${props.agent.kind}`} class="min-w-0 flex-1 text-xs text-muted-foreground select-text">
        {`${instructions()} ${props.agent.signInCommand}`}
      </Text>
      <Button variant="outline" size="sm" onPress={() => void copy()}>
        {copied() ? tr("Copied", "已复制") : tr("Copy command", "复制命令")}
      </Button>
      <IconButton
        testID={`agent-login-dismiss-${props.agent.kind}`}
        label={tr("Dismiss sign-in instructions", "关闭登录提示")}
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
      command: tr("Command", "启动命令"),
      args: tr("Arguments", "启动参数"),
      env: tr("Environment", "环境变量"),
      effort: tr("Thinking level", "思考程度"),
    })[props.field];
  const value = () =>
    ({ command: props.agent.command, args: props.agent.arguments, env: props.agent.env, effort: props.agent.effort })[
      props.field
    ];
  const placeholder = () =>
    ({
      command: props.agent.detectedCommand,
      args: tr("No extra arguments", "无额外参数"),
      env: tr("No environment override", "无环境变量覆盖"),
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
            options={[{ value: DEFAULT, label: tr("Default", "默认") }, ...props.agent.effortOptions]}
            optionTestID={(option) =>
              `agent-launch-effort-option-${props.agent.kind}-${option === DEFAULT ? "default" : option}`
            }
            emptyText={tr("No thinking levels available.", "暂无可选思考程度。")}
            onChange={(next) => save(next === DEFAULT ? "" : next)}
          />
        </If>
      </View>
      <View class="w-[62px] items-end">
        <If when={value().trim() !== ""}>
          <Button
            testID={`agent-launch-${props.field}-reset-${props.agent.kind}`}
            variant="ghost"
            accessibilityLabel={`${tr("Reset", "重置")} ${props.agent.name} ${label()}`}
            onPress={() => save("")}
          >
            {tr("Reset", "重置")}
          </Button>
        </If>
      </View>
    </View>
  );
}

function ModelCatalog(props: { agent: Agent }) {
  const status = () => {
    const agent = props.agent;
    if (agent.modelsLoading) return tr("Refreshing models…", "正在刷新模型…");
    if (agent.modelError) return `${tr("Refresh failed", "刷新失败")} · ${agent.modelCount}: ${agent.modelError}`;
    if (agent.modelsLoaded) return `${agent.modelCount} ${tr("models available", "个可用模型")}`;
    return tr("Models not loaded", "模型尚未加载");
  };
  const action = () =>
    props.agent.modelsLoading ? tr("Refreshing models…", "正在刷新模型…") : tr("Refresh models", "刷新模型");
  return (
    <View class="w-full flex-row items-center gap-3">
      <FieldName>{tr("Model catalog", "模型列表")}</FieldName>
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
            {tr(
              "Already installed? Enter the full path to the executable above.",
              "如果已安装，请在上方填写完整的可执行文件路径。",
            )}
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
    `${open() ? tr("Hide", "收起") : tr("Show", "展开")} ${props.agent.name}, ${statusLabel(props.agent)}`;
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
                label={`${props.agent.enabled ? tr("Disable", "停用") : tr("Enable", "启用")} ${props.agent.name}`}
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
