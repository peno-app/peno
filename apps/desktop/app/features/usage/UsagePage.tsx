import { effect, fontScale, Image, Scroll, signal, Text, token, View, windowSize, type ScrollRef } from "nsh";
import { Button as BaseButton, Popover, Progress } from "nsh/base";
import { titleBar } from "nsh/desktop";
import { Usage, type UsageCard, type UsageState, type UsageWindow } from "peno/native";
import { tr } from "../../lib/i18n";
import { live } from "../../lib/live";
import { Button, Icon, IconButton, icons, Switch } from "../../ui";

const usage = live<UsageState>(() => Usage.state());

/** Toolbar actions keep their accessible label when a narrow header hides the text. */
function ToolbarAction(props: {
  testID: string;
  icon: string;
  label: string;
  accessibilityLabel?: string;
  compact?: boolean;
  primary?: boolean;
  disabled?: boolean;
  busy?: boolean;
  expanded?: boolean;
  spinning?: boolean;
  onPress?: () => void;
}) {
  const tone = () => {
    if (props.primary) return "border-transparent bg-primary hover:opacity-90";
    if (props.expanded) return "border-transparent bg-accent";
    return "border-input bg-card hover:bg-muted";
  };
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={props.accessibilityLabel ?? props.label}
      disabled={props.disabled ?? false}
      busy={props.busy ?? false}
      expanded={props.expanded ?? null}
      onPress={() => props.onPress?.()}
      class={`min-h-[34px] flex-row items-center justify-center gap-2 rounded-[9px] border px-3 transition-colors motion-reduce:transition-none active:opacity-75 disabled:opacity-50 focus-visible:outline-2 focus-visible:outline-ring ${tone()}`}
    >
      <View class={props.spinning ? "animate-spin motion-reduce:animate-none" : ""}>
        <Icon svg={props.icon} tone={props.primary ? "primary-foreground" : props.expanded ? "accent-ink" : "foreground"} />
      </View>
      <Text
        class={`text-[13px] font-medium ${props.compact ? "hidden" : ""} ${props.primary ? "text-primary-foreground" : props.expanded ? "text-accent-ink" : "text-foreground"}`}
      >
        {props.label}
      </Text>
    </BaseButton>
  );
}

function ProvidersPanel(props: { state: UsageState; onClose: () => void }) {
  const count = () => `${props.state.providers.filter((p) => p.enabled).length}/${props.state.providers.length}`;
  return (
    <View testID="usage-providers-panel" class="w-[326px] rounded-2xl border border-border bg-popover p-5 shadow-lg" style={{ maxWidth: Math.max(windowSize().width - 24, 0) }}>
      <View class="w-full flex-row items-center gap-2">
        <Text role="header" class="flex-1 text-base font-semibold text-foreground">{tr("Usage providers", "用量智能体")}</Text>
        <Text testID="usage-providers-count" class="text-xs tabular-nums text-muted-foreground">{count()}</Text>
        <IconButton testID="usage-providers-close" label={tr("Close", "关闭")} icon={icons.close} onPress={props.onClose} />
      </View>
      <Text class="mt-1 mb-3 text-sm text-muted-foreground">
        {tr("Show limits for signed-in agents.", "显示已登录智能体的用量限额。")}
      </Text>
      <Scroll class="w-full" style={{ maxHeight: Math.max(windowSize().height - 180, 64) }}>
        <Each of={props.state.providers} key={(item) => item.provider}>
          {(item, index) => (
            <View class="w-full flex-row items-center gap-4">
              <Icon svg={item().icon} size={20} />
              <View class={`min-w-0 min-h-[47px] flex-1 flex-row items-center gap-2 ${index() ? "border-t border-border" : ""}`}>
                <Text class="min-w-0 flex-1 text-sm font-medium text-foreground">{item().name}</Text>
                <Switch
                  testID={`usage-provider-toggle-${item().provider}`}
                  label={`${item().name} ${item().enabled ? tr("On", "已开启") : tr("Off", "已关闭")}`}
                  checked={item().enabled}
                  onChange={(next) => Usage.setProviderEnabled(item().provider, next)}
                />
              </View>
            </View>
          )}
        </Each>
      </Scroll>
    </View>
  );
}

const warning = (window: UsageWindow) => (window.percent ?? 0) >= 70;

function WindowUsage(props: { name: string; window: UsageWindow }) {
  return (
    <View class="w-full gap-1">
      <If when={props.window.percent !== null && props.window.percent !== undefined}>
        <View class="w-full flex-row items-center gap-3">
          <Progress
            value={props.window.usedPercent ?? 0}
            accessibilityLabel={`${props.name} · ${props.window.label}`}
            class="min-w-0 flex-1"
            trackClass="h-1.5 w-full rounded-full bg-muted"
            indicatorClass={`h-full rounded-full ${warning(props.window) ? "bg-brand-accent" : "bg-primary"}`}
          />
          <Text
            class={`min-w-11 text-right font-mono text-sm font-medium ${warning(props.window) ? "text-accent-ink" : "text-foreground"}`}
          >
            {`${props.window.percent}%`}
          </Text>
        </View>
      </If>
      <If when={props.window.amount || props.window.percent === null || props.window.percent === undefined}>
        <Text
          class={`tabular-nums font-medium ${props.window.percent === null || props.window.percent === undefined ? "text-sm text-foreground" : "text-xs text-muted-foreground"}`}
        >
          {props.window.amount ?? tr("Usage unknown", "用量未知")}
        </Text>
      </If>
    </View>
  );
}

// The provider and limit columns share the same proportions in every row. A
// narrow pane gets one provider heading above its windows instead of squeezing
// account, meter and reset date into a single line.
const PROVIDER = "w-[28%]";
const LIMIT = "w-[21%] pr-3";
const RESET = "w-[15%] pl-2";
const ACTION = "w-[54px] items-end";

function Identity(props: { card: UsageCard }) {
  return (
    <View class="flex-row items-start gap-3 pr-3">
      <View class="size-10 shrink-0 items-center justify-center rounded-[11px] bg-muted" style={{ borderCurve: "continuous" }}>
        <Icon svg={props.card.icon} size={24} />
      </View>
      <View class="min-w-0 flex-1 gap-1">
        <Text class="text-[15px] font-medium text-foreground">{props.card.name}</Text>
        <If when={props.card.plan}>
          {(plan) => <Text testID="usage-plan" class="truncate text-[13px] text-muted-foreground">{plan()}</Text>}
        </If>
        <If when={props.card.account}>
          {(account) => <Text class="truncate text-xs text-muted-foreground">{account()}</Text>}
        </If>
      </View>
    </View>
  );
}

function Refresh(props: { card: UsageCard }) {
  return (
    <IconButton
      testID={`usage-card-refresh-${props.card.provider}`}
      label={`${tr("Refresh usage for", "刷新用量：")} ${props.card.name}`}
      icon={icons.refresh}
      spinning={props.card.loading}
      disabled={props.card.loading}
      onPress={() => Usage.refresh(props.card.provider)}
    />
  );
}

function Card(props: { card: UsageCard; narrow: boolean }) {
  const provider = () => props.card.provider;
  const empty = () => props.card.windows.length === 0;
  const header = () => empty() || props.narrow;
  return (
    <View testID={`usage-card-${provider()}`} class="w-full border-b border-border py-6">
      <If when={header()}>
        <View class="w-full flex-row items-center pb-2">
          <View class="min-w-0 flex-1">
            <Identity card={props.card} />
          </View>
          <View class={ACTION}>
            <Refresh card={props.card} />
          </View>
        </View>
      </If>
      <Each of={props.card.windows} key={(window) => window.id}>
        {(window, index) => (
          <View testID={`usage-window-${provider()}-${window().id}`} class="w-full">
            <If
              when={props.narrow}
              else={
                <View class="w-full min-h-[45px] flex-row items-center py-1">
                  <View class={PROVIDER}>
                    <If when={index() === 0}>
                      <Identity card={props.card} />
                    </If>
                  </View>
                  <View class={LIMIT}>
                    <Text class="text-sm text-foreground">{window().label}</Text>
                  </View>
                  <View class="min-w-0 flex-1">
                    <WindowUsage name={props.card.name} window={window()} />
                  </View>
                  <View class={RESET}>
                    <Text class="text-right text-sm tabular-nums text-muted-foreground">{window().reset}</Text>
                  </View>
                  <View class={ACTION}>
                    <If when={index() === 0}>
                      <Refresh card={props.card} />
                    </If>
                  </View>
                </View>
              }
            >
              <View class="w-full gap-1 py-2">
                <View class="w-full flex-row items-center gap-2">
                  <Text class="text-sm font-medium text-foreground">{window().label}</Text>
                  <View class="flex-1" />
                  <Text class="text-right text-sm tabular-nums text-muted-foreground">{window().resetLong}</Text>
                </View>
                <WindowUsage name={props.card.name} window={window()} />
              </View>
            </If>
          </View>
        )}
      </Each>
      <If when={empty() && !props.card.error}>
        <If
          when={props.card.loading}
          else={
            <Text class="text-sm text-muted-foreground">
              {tr("No usage limits are reported for this plan.", "此套餐未返回用量限额。")}
            </Text>
          }
        >
          <Text testID="usage-loading" class="text-sm text-muted-foreground">
            {tr("Loading usage…", "正在读取用量…")}
          </Text>
        </If>
      </If>
      <If when={props.card.error}>
        {(error) => (
          <View testID="usage-error" class={`w-full flex-row items-center gap-2 pt-2 ${header() ? "" : "pl-[28%] pr-[54px]"}`}>
            <Icon svg={icons.warning} tone="destructive" />
            <View class="min-w-0 flex-1">
              <Text role="alert" class="text-[13px] text-destructive">{error()}</Text>
              <If when={!empty()}>
                <Text class="text-xs text-muted-foreground">{tr("Showing the last known values.", "显示上次获取的用量。")}</Text>
              </If>
            </View>
            <Button testID="usage-retry" variant="ghost" onPress={() => Usage.refresh(provider())}>
              {tr("Retry", "重试")}
            </Button>
          </View>
        )}
      </If>
    </View>
  );
}

function Table(props: { state: UsageState }) {
  const width = signal(0);
  const narrow = () => width() < 640 * fontScale();
  const head = (label: string) => <Text class="text-[13px] font-medium text-muted-foreground">{label}</Text>;
  return (
    <View testID="usage-content" class="w-full pt-10 pb-8" onLayout={(event) => width.set(event.bounds.size.width)}>
      <View class="w-full flex-row flex-wrap items-center justify-between gap-2">
        <Text role="header" accessibilityLevel={2} class="text-[26px] font-semibold text-foreground">
          {tr("Plan usage", "套餐用量")}
        </Text>
        <Text class="text-sm text-muted-foreground">{props.state.updated}</Text>
      </View>
      <View testID="usage-table" role="table" accessibilityLabel={tr("Plan usage", "套餐用量")} class="mt-6 w-full">
        <If when={!narrow()}>
          <View class="w-full min-h-[46px] flex-row items-center border-b border-border">
            <View class={PROVIDER}>{head(tr("Provider", "智能体"))}</View>
            <View class={LIMIT}>{head(tr("Limit", "限额"))}</View>
            <View class="flex-1">{head(tr("Used", "已用"))}</View>
            <View class={RESET}>
              <Text class="text-right text-[13px] font-medium text-muted-foreground">{tr("Resets in", "距离重置")}</Text>
            </View>
            <View class={ACTION} />
          </View>
        </If>
        <Each of={props.state.cards} key={(card) => card.provider}>
          {(card) => <Card card={card()} narrow={narrow()} />}
        </Each>
      </View>
    </View>
  );
}

/** The dotted illustration behind the empty page's icon. */
function emptyArt(): string {
  const color = (name: "input" | "brand-accent" | "card" | "background") => String(token(name));
  let dots = "";
  for (let i = -6; i <= 6; i += 1) {
    for (let j = -3; j <= 3; j += 1) {
      if (i * i + 3 * j * j < 42) dots += `<circle cx="${i * 20}" cy="${j * 20}" r="1.15"/>`;
    }
  }
  const outline = color("input");
  const orange = color("brand-accent");
  const paper = color("background");
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 144"><g transform="translate(128 72)"><g fill="${outline}">${dots}</g><path d="M-66 38C-113 32-101-30-38-45S79-45 84-16" stroke="${outline}" fill="none" stroke-width="1.4" stroke-dasharray="3 5"/><circle cx="-85" cy="-22" r="5" fill="${orange}" stroke="${paper}" stroke-width="1.5"/><rect x="-45" y="-41" width="90" height="82" rx="20" fill="${color("card")}" stroke="${outline}" stroke-width="1.5"/><circle cx="77" cy="-37" r="9" fill="${orange}" stroke="${paper}" stroke-width="3"/></g></svg>`;
}

function EmptyState(props: { state: UsageState; onChoose: () => void }) {
  const none = () => props.state.providers.every((p) => !p.enabled);
  return (
    <View class="w-full max-w-[480px] items-center justify-center gap-4 self-center py-8" style={{ minHeight: Math.max(windowSize().height - 130, 0) }}>
      <View testID="usage-empty-icon" class="w-[280px] max-w-full items-center justify-center" style={{ aspectRatio: 256 / 144 }}>
        <Image
          src={`data:image/svg+xml;utf8,${encodeURIComponent(emptyArt())}`}
          accessible={false}
          class="absolute inset-0 size-full"
        />
        <Icon svg={icons.usage} size={48} />
      </View>
      <Text role="header" accessibilityLevel={2} class="text-center text-[27px] font-semibold text-foreground">
        {tr("No usage data", "暂无用量数据")}
      </Text>
      <Text class="text-center text-base text-muted-foreground">
        {none()
          ? tr("No agents are selected for usage.", "未选择需要展示用量的智能体。")
          : tr(
              "Choose which signed-in agents to track. Your credentials stay on this computer.",
              "选择需要查看用量的已登录智能体。登录凭据仅保存在本机。",
            )}
      </Text>
      <View class="mt-4 flex-row flex-wrap justify-center gap-3">
        <ToolbarAction testID="usage-empty-choose" icon={icons.providers} label={tr("Choose agents…", "选择智能体…")} primary onPress={props.onChoose} />
        <If when={!none()}>
          <Button testID="usage-empty-refresh" variant="outline" onPress={() => Usage.refreshAll()}>
            {tr("Refresh", "刷新")}
          </Button>
        </If>
      </View>
    </View>
  );
}

function Page(props: { state: UsageState }) {
  const providersOpen = signal(false);
  const width = signal(1000);
  const compact = () => width() - titleBar().right < 440 * fontScale();
  let content: ScrollRef | undefined;
  effect(() => {
    props.state.selected;
    content?.scrollTo({ x: 0, y: 0, animated: false });
  });
  const enabled = () => props.state.providers.filter((p) => p.enabled).length;
  return (
    <View
      testID="usage-window"
      class="h-full w-full min-w-0 flex-1 bg-background"
      onLayout={(event) => width.set(event.bounds.size.width)}
    >
      <View
        desktop={{ windowDrag: true }}
        class="w-full min-h-[66px] shrink-0 flex-row items-center gap-3 border-b border-border pl-6"
        style={{ paddingRight: 20 + titleBar().right }}
      >
        <Icon svg={icons.usage} size={20} />
        <Text role="header" accessibilityLevel={1} class="truncate min-w-0 flex-1 text-base font-medium text-foreground">
          {tr("Usage", "用量")}
        </Text>
        <View desktop={{ windowDrag: false }} class="flex-row items-center gap-3">
          <Popover
            testID="usage-providers-popover"
            open={providersOpen()}
            onOpenChange={(event) => providersOpen.set(event.open)}
            placement="bottom"
            align="end"
            offset={8}
            margin={8}
            trigger={
              <ToolbarAction
                testID="usage-providers"
                icon={icons.providers}
                label={tr("Providers", "智能体")}
                accessibilityLabel={`${tr("Usage providers", "用量智能体")} (${enabled()}/${props.state.providers.length})`}
                compact={compact()}
                expanded={providersOpen()}
              />
            }
          >
            <ProvidersPanel state={props.state} onClose={() => providersOpen.set(false)} />
          </Popover>
          <ToolbarAction
            testID="usage-refresh"
            icon={icons.refresh}
            label={tr("Refresh all", "全部刷新")}
            accessibilityLabel={tr("Refresh all usage", "刷新全部用量")}
            compact={compact()}
            busy={props.state.refreshing}
            disabled={props.state.refreshing}
            spinning={props.state.refreshingAll}
            onPress={() => Usage.refreshAll()}
          />
        </View>
      </View>
      <Scroll ref={content} class="w-full flex-1">
        <View class="w-full max-w-[840px] self-center px-6">
          <If
            when={!props.state.empty}
            else={
              <If
                when={props.state.discovering}
                else={<EmptyState state={props.state} onChoose={() => providersOpen.set(true)} />}
              >
                <Text testID="usage-discovering" role="status" class="pt-10 text-sm text-muted-foreground">
                  {tr("Loading usage…", "正在读取用量…")}
                </Text>
              </If>
            }
          >
            <Table state={props.state} />
          </If>
        </View>
      </Scroll>
    </View>
  );
}

export function UsagePage() {
  return <If when={usage()}>{(state) => <Page state={state()} />}</If>;
}
