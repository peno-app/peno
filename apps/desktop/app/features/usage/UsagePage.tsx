import { t } from "nsh/i18n";
import { computed, effect, fontScale, Scroll, signal, Text, View, windowSize, type ScrollRef } from "nsh";
import { Popover, Progress } from "nsh/base";
import { titleBar } from "nsh/desktop";
import { Usage, type UsageCard, type UsageState, type UsageWindow } from "peno/native";
import { live } from "../../lib/live";
import { Button, EmptyState, Icon, IconButton, icons, PageHeader, Switch, ToolbarAction } from "../../ui";

const usage = live<UsageState>(() => Usage.state());

function ProvidersPanel(props: { state: UsageState; onClose: () => void }) {
  const count = () => `${props.state.providers.filter((p) => p.enabled).length}/${props.state.providers.length}`;
  return (
    <View testID="usage-providers-panel" class="w-[326px] rounded-2xl border border-border bg-popover p-5 shadow-lg" style={{ maxWidth: Math.max(windowSize().width - 24, 0) }}>
      <View class="w-full flex-row items-center gap-2">
        <Text role="header" class="flex-1 text-base font-semibold text-foreground">{t("usage_providers_d1121a")}</Text>
        <Text testID="usage-providers-count" class="text-xs tabular-nums text-muted-foreground">{count()}</Text>
        <IconButton testID="usage-providers-close" label={t("close_59a26f")} icon={icons.close} onPress={props.onClose} />
      </View>
      <Text class="mt-1 mb-3 text-sm text-muted-foreground">
        {t("show_limits_for_signed_in_agents_66dc46")}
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
                  label={`${item().name} ${item().enabled ? t("on_e89148") : t("off_7046a1")}`}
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
          {props.window.amount ?? t("usage_unknown_e933e7")}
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
      label={`${t("refresh_usage_for_fc38bc")} ${props.card.name}`}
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
              {t("no_usage_limits_are_reported_for_this_plan_898df8")}
            </Text>
          }
        >
          <Text testID="usage-loading" class="text-sm text-muted-foreground">
            {t("loading_usage_54ba81")}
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
                <Text class="text-xs text-muted-foreground">{t("showing_the_last_known_values_fe2c6f")}</Text>
              </If>
            </View>
            <Button testID="usage-retry" variant="ghost" onPress={() => Usage.refresh(provider())}>
              {t("retry_56a418")}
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
          {t("plan_usage_efd8a6")}
        </Text>
        <Text class="text-sm text-muted-foreground">{props.state.updated}</Text>
      </View>
      <View testID="usage-table" role="table" accessibilityLabel={t("plan_usage_efd8a6")} class="mt-6 w-full">
        <If when={!narrow()}>
          <View class="w-full min-h-[46px] flex-row items-center border-b border-border">
            <View class={PROVIDER}>{head(t("provider_b75db6"))}</View>
            <View class={LIMIT}>{head(t("limit_27b2b7"))}</View>
            <View class="flex-1">{head(t("used_756891"))}</View>
            <View class={RESET}>
              <Text class="text-right text-[13px] font-medium text-muted-foreground">{t("resets_in_14a6e7")}</Text>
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

function NoUsage(props: { state: UsageState; onChoose: () => void }) {
  const none = () => props.state.providers.every((p) => !p.enabled);
  return (
    <EmptyState
      iconTestID="usage-empty-icon"
      icon={icons.usage}
      title={t("no_usage_data_fc6a09")}
      description={
        none()
          ? t("no_agents_are_selected_for_usage_07ddcc")
          : t("choose_which_signed_in_agents_to_track_your_cred_d28ed3")
      }
    >
      <ToolbarAction testID="usage-empty-choose" icon={icons.providers} label={t("choose_agents_e10854")} primary onPress={props.onChoose} />
      <If when={!none()}>
        <Button testID="usage-empty-refresh" variant="outline" onPress={() => Usage.refreshAll()}>
          {t("refresh_7e2ac5")}
        </Button>
      </If>
    </EmptyState>
  );
}

function Page(props: { state: UsageState }) {
  const providersOpen = signal(false);
  const width = signal(1000);
  const compact = () => width() - titleBar().right < 440 * fontScale();
  let content: ScrollRef | undefined;
  const selected = computed(() => props.state.selected);
  effect(() => {
    selected();
    content?.scrollTo({ x: 0, y: 0, animated: false });
  });
  const enabled = () => props.state.providers.filter((p) => p.enabled).length;
  return (
    <View
      testID="usage-window"
      class="h-full w-full min-w-0 flex-1 bg-background"
      onLayout={(event) => width.set(event.bounds.size.width)}
    >
      <PageHeader icon={icons.usage} title={t("usage_ecb668")}>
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
                label={t("providers_5fe36c")}
                accessibilityLabel={`${t("usage_providers_d1121a")} (${enabled()}/${props.state.providers.length})`}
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
            label={t("refresh_all_09d71f")}
            accessibilityLabel={t("refresh_all_usage_7cc7e5")}
            compact={compact()}
            busy={props.state.refreshing}
            disabled={props.state.refreshing}
            spinning={props.state.refreshingAll}
            onPress={() => Usage.refreshAll()}
          />
      </PageHeader>
      <Scroll ref={content} class="w-full flex-1">
        <View class="w-full max-w-[840px] self-center px-6">
          <If
            when={!props.state.empty}
            else={
              <If
                when={props.state.discovering}
                else={<NoUsage state={props.state} onChoose={() => providersOpen.set(true)} />}
              >
                <Text testID="usage-discovering" role="status" class="pt-10 text-sm text-muted-foreground">
                  {t("loading_usage_54ba81")}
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
