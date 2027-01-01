import { computed, effect, Scroll, signal, Text, View, windowSize, type JSX } from "nsh";
import { Button as BaseButton, HoverCard, Input, Popover, Toolbar } from "nsh/base";
import {
  Models,
  SessionPicker,
  type AgentCatalog,
  type ModelRow,
  type SessionPickerState,
} from "peno/native";
import { tr } from "../../lib/i18n";
import { live } from "../../lib/live";
import { Button, Icon, IconButton, icons } from "../../ui";
import { catalogs } from "./store";

const sessionState = live<SessionPickerState>(() => SessionPicker.state());

export type PickerIds = {
  agentPrefix: string;
  modelPrefix: string;
  defaultModel: string;
  multiplierPrefix: string;
};

/**
 * `form`: choosing an agent commits it and closes. `defaults`: the picker stays
 * open so the model and thinking level follow, and offers catalog actions.
 */
export type PickerMode = "form" | "defaults" | "session";

type PickerProps = {
  mode: PickerMode;
  ids: PickerIds;
  agent: string;
  model: string;
  onAgent: (kind: string) => void;
  onModel: (kind: string, model: string) => void;
  onThinking?: (kind: string, model: string, level: string) => void;
  trigger: JSX.Element;
  started?: boolean;
  controlledOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
};

const ROW = "min-h-9 min-w-0 flex-1 flex-row items-center gap-2 rounded-lg px-2 py-1.5 hover:bg-foreground/6 active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring";

// Past the panel's edge by 6: the scroll gutter on the right, the agent rail on the left.
const flyoutOffset = (side: "left" | "right", started: boolean) =>
  side === "left" ? (started ? 15 : 77) : 27;

const matches = (agent: AgentCatalog, query: string) =>
  agent.name.toLowerCase().includes(query) || agent.kind.includes(query);
const modelMatches = (model: ModelRow, query: string) =>
  model.name.toLowerCase().includes(query) || model.key.toLowerCase().includes(query);

function Option(props: {
  testID: string;
  label: string;
  selected: boolean;
  onPress: () => void;
}) {
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={props.label}
      accessibilityState={{ selected: props.selected }}
      onPress={() => props.onPress()}
      class={`w-full flex-row ${ROW} ${props.selected ? "bg-accent" : ""}`}
    >
      <Text class="truncate min-w-0 flex-1 text-[13px] font-medium text-foreground">{props.label}</Text>
      <View class={props.selected ? "opacity-100" : "opacity-0"}>
        <Icon svg={icons.check} tone="accent-ink" />
      </View>
    </BaseButton>
  );
}

function ModelOption(props: {
  row: ModelRow;
  kind: string;
  rowKey: string;
  testID: string;
  badgeID: string;
  selected: boolean;
  thinking: boolean;
  hovered: string | undefined;
  onHover: (key: string | undefined) => void;
  onSelect: () => void;
  onThinking: (level: string) => void;
  started?: boolean;
}) {
  const levels = () => props.thinking && props.row.thinking.state !== "unavailable";
  const prepare = () => {
    if (props.row.thinking.state === "loading") Models.ensureThinking(props.kind, props.row.key);
  };
  const label = () => `${tr("Thinking", "思考程度")}: ${props.row.thinking.summary}`;
  // The flyout opens on the side of the half of the row the pointer is in.
  const side = signal<"left" | "right">("right");
  let width = 0;
  const row = () => (
    <View
      class="w-full flex-row items-center"
      onLayout={(event) => {
        width = event.bounds.size.width;
      }}
      onMouseMove={(event) => side.set(event.position.x < width * 0.5 ? "left" : "right")}
    >
      <BaseButton
        testID={props.testID}
        accessibilityLabel={props.row.name}
        accessibilityState={{ selected: props.selected }}
        onPress={() => props.onSelect()}
        class={`${ROW} ${props.selected ? "bg-accent" : ""}`}
      >
        <Text class="truncate min-w-0 flex-1 text-[13px] font-medium text-foreground">{props.row.name}</Text>
        <If when={props.row.multiplier}>
          {(multiplier) => (
            <View testID={props.badgeID} class="shrink-0 rounded-[5px] bg-muted px-1.5">
              <Text class="text-xs text-muted-foreground">{multiplier()}</Text>
            </View>
          )}
        </If>
        {/* Room for the thinking control laid over the row. */}
        <View class={levels() ? "w-24 shrink-0" : "hidden"} />
        <View class={props.selected ? "opacity-100" : "opacity-0"}>
          <Icon svg={icons.check} tone="accent-ink" />
        </View>
      </BaseButton>
      <If when={levels()}>
        <BaseButton
          testID={`model-effort-trigger-${props.rowKey}`}
          accessibilityLabel={label()}
          onPress={() => {
            // Keyboard and touch activation have no preceding pointer move.
            side.set("right");
            props.onHover(props.rowKey);
            prepare();
          }}
          class="absolute right-8 flex-row items-center gap-0.5 rounded px-1 py-0.5 hover:bg-foreground/6 focus-visible:outline-2 focus-visible:outline-ring"
        >
          <Text class="text-[13px] text-muted-foreground">{props.row.thinking.summary}</Text>
          <Icon svg={icons.chevronRight} size={12} tone="muted-foreground" />
        </BaseButton>
      </If>
    </View>
  );
  return (
    <If when={levels()} else={row()}>
      <HoverCard
        open={props.hovered === props.rowKey}
        openDelay={props.hovered === undefined ? 140 : 30}
        closeDelay={280}
        placement={side()}
        align="start"
        offset={flyoutOffset(side(), props.started ?? false)}
        margin={8}
        onOpenChange={(event) => {
          if (event.open) {
            props.onHover(props.rowKey);
            prepare();
          } else if (props.hovered === props.rowKey) props.onHover(undefined);
        }}
        onPosition={(event) => {
          if (event.placement === "left" || event.placement === "right") {
            side.set(event.placement);
          }
        }}
        trigger={row()}
      >
        <View testID={`model-effort-menu-${props.rowKey}`} class="w-[214px] flex-col rounded-[14px] border border-border/45 bg-card p-2 shadow-md">
          <View class="w-full flex-row items-center gap-1.5 px-2 pt-1.5 pb-1">
            <Text class="shrink-0 text-sm font-semibold text-foreground">{tr("Thinking level", "思考程度")}</Text>
            <Text class="truncate min-w-0 flex-1 text-[13px] text-muted-foreground">{props.row.name}</Text>
          </View>
          <If
            when={props.row.thinking.state === "ready"}
            else={<Text class="p-2 text-xs text-muted-foreground">{tr("Loading thinking levels…", "正在加载思考程度…")}</Text>}
          >
            <Each of={props.row.thinking.options} key={(option) => option.value}>
              {(option) => (
                <Option
                  testID={`effort-option-${option().value || "default"}`}
                  label={option().label}
                  selected={props.row.thinking.selected === option().value}
                  onPress={() => props.onThinking(option().value)}
                />
              )}
            </Each>
          </If>
        </View>
      </HoverCard>
    </If>
  );
}

function Panel(props: PickerProps & { close: () => void }) {
  const query = signal("");
  const preview = signal<string | undefined>(undefined);
  const hovered = signal<string | undefined>(undefined);
  const needle = () => query().trim().toLowerCase();
  const agents = () =>
    props.mode === "session" ? sessionState()?.agents ?? [] : catalogs()?.agents ?? [];
  const height = () => Math.min(Math.max(windowSize().height * 0.36, 156), 270);
  // The current agent leads the rail.
  const rail = () => {
    const q = needle();
    const current = agents().filter((agent) => agent.kind === props.agent);
    const others = agents().filter((agent) => agent.selectable && agent.kind !== props.agent);
    return [...current, ...others].filter(
      (agent) => matches(agent, q) || agent.models.some((model) => modelMatches(model, q)),
    );
  };
  const visible = () => rail().find((agent) => agent.kind === preview()) ?? rail()[0];
  // Memos, so catalog updates that change neither leave the flyout open.
  const shownKind = computed(() => visible()?.kind);
  effect(() => {
    shownKind();
    needle();
    hovered.set(undefined);
  });
  const agent = computed(() => props.agent);
  effect(() => {
    if (props.mode === "session") SessionPicker.ensure(agent());
    else Models.ensure(agent());
  });
  const browse = (kind: string) => {
    hovered.set(undefined);
    if (props.mode === "session") {
      // The composer's agent rail previews models without switching the session.
      preview.set(kind);
      SessionPicker.ensure(kind);
      return;
    }
    props.onAgent(kind);
    if (props.mode === "form") props.close();
    else {
      preview.set(kind);
      Models.ensure(kind);
    }
  };
  const footer = () => agents().find((agent) => agent.kind === props.agent);
  return (
    <View
      testID="session-config-panel"
      class={`${props.mode === "session" && props.started ? "w-[322px]" : "w-[384px]"} rounded-2xl border border-border bg-popover p-2 shadow-md`}
    >
      <View class="m-1 min-h-[38px] flex-row items-center gap-2 rounded-lg border border-input bg-background px-3 focus-within:border-ring">
        <Icon svg={icons.search} tone="muted-foreground" />
        <Input
          testID="session-config-search"
          autoFocus
          accessibilityLabel={tr("Find agent or model", "搜索智能体或模型")}
          placeholder={tr("Find agent or model", "搜索智能体或模型")}
          value={query()}
          autoCorrect={false}
          autoCapitalize="none"
          onChange={({ value }) => query.set(value)}
          class="h-8 min-w-0 flex-1 bg-transparent text-sm text-foreground"
        />
      </View>
      <View class="mt-1 w-full flex-row gap-2">
        <If when={!props.started}>
        <Scroll testID="agent-section" class="w-[54px] shrink-0 border-r border-border" style={{ height: height() }}>
          <Toolbar axis="vertical" accessibilityLabel={tr("Agents", "智能体")} class="gap-1 py-1 pl-2">
            <Each of={rail()} key={(agent) => agent.kind}>
              {(agent) => (
                <BaseButton
                  testID={`${props.ids.agentPrefix}${agent().kind}`}
                  accessibilityLabel={agent().name}
                  accessibilityState={{ selected: visible()?.kind === agent().kind }}
                  onPress={() => browse(agent().kind)}
                  class={`size-9 items-center justify-center rounded-[10px] hover:bg-foreground/8 focus-visible:outline-2 focus-visible:outline-ring ${
                    visible()?.kind === agent().kind ? "bg-accent" : ""
                  }`}
                >
                  <Icon svg={agent().icon} size={20} />
                </BaseButton>
              )}
            </Each>
          </Toolbar>
        </Scroll>
        </If>
        <View class="min-w-0 flex-1">
          <If
            when={visible()}
            else={<Text class="p-3 text-sm text-muted-foreground">{tr("No matching agents or models", "没有匹配的智能体或模型")}</Text>}
          >
            {(current) => {
              const kind = () => current().kind;
              const active = () => kind() === props.agent;
              const models = () =>
                current().models.filter((model) => matches(current(), needle()) || modelMatches(model, needle()));
              const keyOf = (model: ModelRow) => (active() ? model.key : `${kind()}:${model.key}`);
              const choose = (model: string) => {
                props.onModel(kind(), model);
                props.close();
              };
              const think = (model: string) => (level: string) => {
                props.onThinking?.(kind(), model, level);
                hovered.set(undefined);
                props.close();
              };
              return (
                <View class="w-full" style={{ height: height() }}>
                  <View class="min-h-[38px] flex-row items-center gap-2 px-2">
                    <Text testID="session-config-agent-title" role="header" class="truncate min-w-0 flex-1 text-sm font-semibold text-foreground">
                      {current().name}
                    </Text>
                    <If when={!active() && matches(current(), needle())}>
                      <Button
                        testID="session-config-use-default"
                        variant="ghost"
                        size="sm"
                        onPress={() => {
                          props.onAgent(kind());
                          props.close();
                        }}
                      >
                        {tr("Use default", "使用默认")}
                      </Button>
                    </If>
                  </View>
                  <Scroll testID="model-section" class="min-h-0 w-full flex-1">
                    <View class="w-full pr-3">
                      <If when={props.mode !== "session"}>
                        <ModelOption
                          row={current().fallback}
                          kind={kind()}
                          rowKey="__default__"
                          testID={props.ids.defaultModel}
                          badgeID=""
                          selected={active() && props.model === ""}
                          thinking={props.mode === "defaults"}
                          hovered={hovered()}
                          onHover={(key) => hovered.set(key)}
                          onSelect={() => choose("")}
                          onThinking={think("")}
                          started={props.started}
                        />
                      </If>
                      <Each of={models()} key={(model) => model.key}>
                        {(model) => (
                          <ModelOption
                            row={model()}
                            kind={kind()}
                            rowKey={keyOf(model())}
                            testID={`${props.ids.modelPrefix}${keyOf(model())}`}
                            badgeID={`${props.ids.multiplierPrefix}${keyOf(model())}`}
                            selected={active() && props.model === model().key}
                            thinking={props.mode !== "form"}
                            hovered={hovered()}
                            onHover={(key) => hovered.set(key)}
                            onSelect={() => choose(model().key)}
                            onThinking={think(model().key)}
                            started={props.started}
                          />
                        )}
                      </Each>
                      <If when={models().length === 0}>
                        <Text class="p-2 text-sm text-muted-foreground">
                          {current().loading || !current().loaded
                            ? tr("Loading models…", "正在加载模型…")
                            : tr("No models available", "暂无可用模型")}
                        </Text>
                      </If>
                      <If when={models().length > 0 && (current().loading || !current().loaded)}>
                        <Text testID="model-refreshing" class="p-2 text-xs text-muted-foreground">
                          {tr("Refreshing…", "正在刷新…")}
                        </Text>
                      </If>
                    </View>
                  </Scroll>
                </View>
              );
            }}
          </If>
        </View>
      </View>
      <View class="my-1.5 h-px w-full bg-border/45" />
        <View class="w-full flex-row items-center gap-2 px-2">
          <Text
            testID="session-config-models-status"
            class={`truncate min-w-0 flex-1 text-xs ${footer()?.failed ? "text-destructive" : "text-muted-foreground"}`}
          >
            {footer()?.loading
              ? tr("Refreshing models…", "正在刷新模型…")
              : footer()?.failed
                ? tr("Refresh failed", "刷新失败")
                : footer()?.loaded
                  ? `${footer()?.models.length} ${tr("models", "个模型")}`
                  : ""}
          </Text>
          <IconButton
            testID="session-config-refresh-models"
            label={tr("Refresh models", "刷新模型")}
            icon={icons.refresh}
            tooltip
            spinning={footer()?.loading ?? false}
            disabled={footer()?.loading ?? false}
            onPress={() =>
              props.mode === "session"
                ? SessionPicker.refresh(props.agent)
                : Models.refresh(props.agent)
            }
          />
          <IconButton
            testID="session-config-manage-agents"
            label={tr("Manage agents…", "管理智能体…")}
            icon={icons.sliders}
            tooltip
            onPress={() => {
              props.close();
              if (props.mode === "session") SessionPicker.manageAgents();
              else Models.manageAgents();
            }}
          />
        </View>
    </View>
  );
}

/** The agent and model selection shared by Settings defaults and the dialogs. */
export function ModelPicker(props: PickerProps) {
  const localOpen = signal(false);
  const open = () => props.controlledOpen ?? localOpen();
  const setOpen = (next: boolean) => {
    if (props.controlledOpen === undefined) localOpen.set(next);
    props.onOpenChange?.(next);
  };
  return (
    <Popover
      testID="session-config-popover"
      open={open()}
      onOpenChange={(event) => setOpen(event.open)}
      placement={props.mode === "session" ? "top" : "bottom"}
      align={props.mode === "session" ? "end" : "start"}
      offset={props.mode === "session" ? 8 : 4}
      margin={8}
      class="min-w-0 w-full"
      trigger={props.trigger}
    >
      <If when={open()}>
        <Panel
          started={props.started}
          mode={props.mode}
          ids={props.ids}
          agent={props.agent}
          model={props.model}
          onAgent={props.onAgent}
          onModel={props.onModel}
          onThinking={props.onThinking}
          trigger={undefined}
          close={() => setOpen(false)}
        />
      </If>
    </Popover>
  );
}

/** The outlined trigger the form fields share. */
export function PickerTrigger(props: { testID: string; label: string; text: string; icon?: string }) {
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={`${props.label}: ${props.text}`}
      class="h-[38px] w-full min-w-0 flex-row items-center gap-2 rounded-[9px] border border-input bg-card px-3 hover:bg-muted/55 active:opacity-75 focus-visible:outline-2 focus-visible:outline-ring"
    >
      <If when={props.icon}>{(svg) => <Icon svg={svg()} size={17} tone="muted-foreground" />}</If>
      <Text class="truncate min-w-0 flex-1 text-[13.5px] font-medium text-card-foreground">{props.text}</Text>
      <Icon svg={icons.chevronDown} size={14} tone="muted-foreground" />
    </BaseButton>
  );
}
