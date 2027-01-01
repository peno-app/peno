import { cleanup, effect, keymap, Scroll, signal, Text, View, type ScrollRef } from "nsh";
import { Button as BaseButton, HoverCard, Input, Popover, Tooltip } from "nsh/base";
import {
  ComposerStatus as ComposerStatusBridge,
  type BranchPickerView,
  type ComposerStatusState,
  type ContextView,
  type SpeedView,
} from "peno/native";
import { tr } from "../../lib/i18n";
import { live } from "../../lib/live";
import { Icon, icons } from "../../ui";

const status = live<ComposerStatusState>(() => ComposerStatusBridge.state());

const FOLDER_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>';
const GIT_BRANCH_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="6" y1="3" x2="6" y2="15"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/></svg>';
const COMMIT_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><line x1="3" y1="12" x2="9" y2="12"/><line x1="15" y1="12" x2="21" y2="12"/></svg>';
const CHEVRON_DOWN_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>';
const SEARCH_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="10.5" cy="10.5" r="7.5"/><path d="m16 16 5 5"/></svg>';
const GAUGE_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/></svg>';
const BOLT_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M14 2 4 14h7l-1 8 10-12h-7Z"/></svg>';
const SIGNAL_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M14.5 3.65A8.6 8.6 0 1 0 20.4 11" stroke="currentColor" stroke-linecap="round" stroke-width="2.3"/><circle cx="18.6" cy="6.24" r="2.4" fill="#FF8001"/></svg>';

const TOKEN_UNITS: [number, string][] = [
  [1_000, "K"],
  [1_000_000, "M"],
  [1_000_000_000, "B"],
];

function formatScaledTenths(tenths: number, suffix: string): string {
  const whole = Math.floor(tenths / 10);
  const fraction = tenths % 10;
  return fraction === 0 ? `${whole}${suffix}` : `${whole}.${fraction}${suffix}`;
}

function formatTokens(tokens: number): string {
  if (tokens < 1000) return String(tokens);
  for (const [divisor, suffix] of TOKEN_UNITS) {
    const tenths = Math.floor((tokens * 10 + divisor / 2) / divisor);
    if (tenths < 10_000) return formatScaledTenths(tenths, suffix);
  }
  const [divisor, suffix] = TOKEN_UNITS[TOKEN_UNITS.length - 1];
  return formatScaledTenths(Math.floor((tokens * 10 + divisor / 2) / divisor), suffix);
}

function formatSpeed(tps: number): string {
  return tps >= 100 ? `${tps.toFixed(0)} tok/s` : `${tps.toFixed(1)} tok/s`;
}

function contextRingMarkup(percent: number | null): string {
  const center = 7;
  const radius = 5.2;
  const circumference = 2 * Math.PI * radius;
  const filled = (circumference * Math.min(percent ?? 0, 100)) / 100;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 14 14"><circle cx="${center}" cy="${center}" r="${radius}" fill="none" stroke="currentColor" stroke-opacity="0.22" stroke-width="1.8"/><circle cx="${center}" cy="${center}" r="${radius}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-dasharray="${filled.toFixed(2)} ${Math.max(circumference - filled, 0).toFixed(2)}" transform="rotate(-90 ${center} ${center})"/></svg>`;
}

function contextTooltip(context: ContextView): string {
  if (context.tokens !== null && context.tokens !== undefined && context.window !== null && context.window !== undefined) {
    return `${tr("Context", "上下文")} ${formatTokens(context.tokens)} / ${formatTokens(context.window)} tokens (${context.percent ?? 0}%)`;
  }
  if (context.tokens !== null && context.tokens !== undefined) {
    return `${tr("Context", "上下文")} ~${formatTokens(context.tokens)} tokens · ${tr("window size unknown", "窗口大小未知")}`;
  }
  if (context.ratio !== null && context.ratio !== undefined) {
    return `${tr("Context", "上下文")} ${context.percent ?? 0}% · ${tr("window size unknown", "窗口大小未知")}`;
  }
  return tr(
    "No context data yet — send a message to see it",
    "暂无上下文数据——发送消息后即可查看",
  );
}

function speedTooltip(speed: SpeedView): string {
  const lines: string[] = [];
  if (speed.live && speed.liveSpeedTps !== null && speed.liveSpeedTps !== undefined) {
    lines.push(
      `${tr("Generating", "生成中")}: ~${formatSpeed(speed.liveSpeedTps)} · ~${formatTokens(speed.liveOutputTokens ?? 0)} ${tr("tokens (estimated)", "tokens（估算）")}`,
    );
  } else if (speed.lastSpeedTps !== null && speed.lastSpeedTps !== undefined) {
    const parts = [formatSpeed(speed.lastSpeedTps)];
    if (speed.lastOutputTokens !== null && speed.lastOutputTokens !== undefined) {
      parts.push(`${formatTokens(speed.lastOutputTokens)} ${tr("output tokens", "输出 tokens")}`);
    }
    if (speed.lastGenerationMs !== null && speed.lastGenerationMs !== undefined) {
      parts.push(`${(speed.lastGenerationMs / 1000).toFixed(1)}s`);
    }
    lines.push(`${tr("Last turn", "上一轮")}: ${parts.join(" · ")}`);
  }
  if (speed.averageSpeedTps !== null && speed.averageSpeedTps !== undefined) {
    lines.push(
      `${tr("Average", "平均速度")}: ${formatSpeed(speed.averageSpeedTps)} · ${speed.turns} ${tr("turns", "轮")}`,
    );
  }
  if (speed.totalTokens > 0) {
    const detail: string[] = [];
    if (speed.inputTokens > 0) detail.push(`${formatTokens(speed.inputTokens)} ${tr("in", "输入")}`);
    if (speed.outputTokens > 0) detail.push(`${formatTokens(speed.outputTokens)} ${tr("out", "输出")}`);
    if (speed.cachedTokens > 0) detail.push(`${formatTokens(speed.cachedTokens)} ${tr("cached", "缓存")}`);
    let session = `${formatTokens(speed.totalTokens)} ${tr("total tokens", "总 tokens")}`;
    if (detail.length > 0) session += ` (${detail.join(" · ")})`;
    lines.push(`${tr("Session", "本会话")}: ${session}`);
  }
  if (speed.peakSpeedTps !== null && speed.peakSpeedTps !== undefined) {
    lines.push(`${tr("Peak", "峰值")}: ${formatSpeed(speed.peakSpeedTps)}`);
  }
  if (speed.costUsd !== null && speed.costUsd !== undefined) {
    lines.push(`${tr("Cost", "费用")}: $${speed.costUsd.toFixed(3)}`);
  }
  if (lines.length === 0) {
    lines.push(
      tr(
        "No token speed data yet — send a message to see it.",
        "暂无 token 速度数据——发送消息后即可查看。",
      ),
    );
  }
  return lines.join("\n");
}

function TooltipCardHeader(props: { title: string; icon: string; tone?: "muted-foreground" | "foreground" | "accent-ink" | "destructive"; badge?: string }) {
  return (
    <View class="w-full flex-row items-center gap-2">
      <View class="size-6 flex-none items-center justify-center rounded-[7px] bg-secondary">
        <Icon svg={props.icon} size={14} tone={props.tone ?? "muted-foreground"} />
      </View>
      <Text class="min-w-0 flex-1 truncate text-[15px] font-semibold text-foreground">
        {props.title}
      </Text>
      <If when={props.badge !== null && props.badge !== undefined}>
        <View class="flex-none flex-row items-center gap-1 rounded-full bg-secondary px-1.5 py-0.5">
          <View class="size-[5px] rounded-full bg-accent-ink" />
          <Text class="text-xs font-medium text-accent-ink">{props.badge ?? ""}</Text>
        </View>
      </If>
    </View>
  );
}

function TooltipRow(props: { label: string; value: string; muted?: boolean }) {
  return (
    <View class="w-full flex-row items-center justify-between gap-3">
      <Text class="flex-none text-[13px] text-muted-foreground">{props.label}</Text>
      <Text
        class={`min-w-0 truncate font-mono text-[13px] font-medium tabular-nums ${
          props.muted ? "text-muted-foreground" : "text-foreground"
        }`}
      >
        {props.value}
      </Text>
    </View>
  );
}

function Divider() {
  return <View class="h-px w-full bg-border/35" />;
}

function ContextTooltip(props: { context: ContextView }) {
  const context = () => props.context;
  const tone = () => {
    const pct = context().percent;
    if (pct !== null && pct !== undefined && pct >= 90) return "destructive";
    return "accent-ink";
  };
  const textTone = () => (tone() === "destructive" ? "text-destructive" : "text-accent-ink");
  return (
    <View
      testID="context-usage-tooltip"
      class="w-[268px] flex-col gap-2.5 rounded-2xl border border-border/55 bg-popover p-4 shadow-md"
      style={{ borderCurve: "continuous" }}
    >
      <TooltipCardHeader
        title={tr("Context usage", "上下文占用")}
        icon={contextRingMarkup(context().percent ?? null)}
        tone={tone()}
      />
      <If
        when={
          context().tokens !== null &&
          context().tokens !== undefined &&
          context().window !== null &&
          context().window !== undefined
        }
        else={
          <If
            when={context().tokens === null || context().tokens === undefined}
            else={
              <>
                <View class="w-full flex-col gap-0.75">
                  <Text class={`text-[27px] font-semibold tabular-nums ${textTone()}`}>
                    {`~${formatTokens(context().tokens ?? 0)} tokens`}
                  </Text>
                  <Text class="text-xs text-muted-foreground">
                    {tr("Window size unknown", "窗口大小未知")}
                  </Text>
                </View>
                <Divider />
                <TooltipRow
                  label={tr("Window", "窗口")}
                  value={tr("Not reported", "未上报")}
                  muted
                />
                <Text class="text-xs text-muted-foreground">
                  {tr(
                    "The provider didn't report the model's context window.",
                    "提供方未返回该模型的上下文窗口大小。",
                  )}
                </Text>
              </>
            }
          >
            <If
              when={context().ratio !== null && context().ratio !== undefined}
              else={
                <Text class="w-full text-[13px] text-muted-foreground">
                  {tr(
                    "No context data yet — send a message to see it",
                    "暂无上下文数据——发送消息后即可查看",
                  )}
                </Text>
              }
            >
              <View class="w-full flex-col gap-0.75">
                <Text class={`text-[27px] font-semibold tabular-nums ${textTone()}`}>
                  {`${context().percent ?? 0}%`}
                </Text>
                <Text class="text-xs text-muted-foreground">
                  {tr("of the context window", "占上下文窗口的比例")}
                </Text>
              </View>
              <View class="h-1.5 w-full flex-row overflow-hidden rounded-full bg-muted">
                <View
                  class="h-full rounded-full bg-accent-ink"
                  style={{ width: Math.max(((context().percent ?? 0) / 100) * 236, 3) }}
                />
              </View>
              <Divider />
              <View class="w-full flex-col gap-1.5">
                <TooltipRow
                  label={tr("Reported usage", "上报占用")}
                  value={`${((context().ratio ?? 0) * 100).toFixed(1)}%`}
                />
                <TooltipRow label={tr("Window", "窗口")} value={tr("Unknown", "未知")} muted />
              </View>
              <Text class="text-xs text-muted-foreground">
                {tr(
                  "The provider reported only a usage ratio, not token counts.",
                  "提供方仅返回占用比例，未返回 token 数。",
                )}
              </Text>
            </If>
          </If>
        }
      >
        <View class="w-full flex-col gap-0.75">
          <Text class={`text-[27px] font-semibold tabular-nums ${textTone()}`}>
            {`${context().percent ?? 0}%`}
          </Text>
          <Text class="text-xs text-muted-foreground">
            {`${formatTokens(context().tokens ?? 0)} / ${formatTokens(context().window ?? 0)} tokens`}
          </Text>
        </View>
        <View class="h-1.5 w-full flex-row overflow-hidden rounded-full bg-muted">
          <View
            class="h-full rounded-full bg-accent-ink"
            style={{ width: Math.max(((context().percent ?? 0) / 100) * 236, 3) }}
          />
        </View>
        <Divider />
        <View class="w-full flex-col gap-1.5">
          <TooltipRow
            label={tr("Used", "已用")}
            value={`${formatTokens(context().tokens ?? 0)} tokens`}
          />
          <TooltipRow
            label={tr("Window", "窗口")}
            value={`${formatTokens(context().window ?? 0)} tokens`}
          />
          <TooltipRow
            label={tr("Remaining", "剩余")}
            value={`${formatTokens(Math.max((context().window ?? 0) - (context().tokens ?? 0), 0))} tokens (${100 - (context().percent ?? 0)}%)`}
          />
        </View>
        <Text class="text-xs text-muted-foreground">
          {tr(
            "Estimated from the latest turn's prompt size.",
            "根据最近一轮请求的上下文大小估算。",
          )}
        </Text>
      </If>
    </View>
  );
}

function SpeedTooltip(props: { speed: SpeedView }) {
  const speed = () => props.speed;
  const accent = () => (speed().live ? "text-accent-ink" : "text-foreground");
  const hero = () => {
    if (speed().live && speed().liveSpeedTps !== null && speed().liveSpeedTps !== undefined) {
      return `~${formatSpeed(speed().liveSpeedTps ?? 0)}`;
    }
    return formatSpeed(speed().lastSpeedTps ?? 0);
  };
  const subtitle = () => {
    if (speed().live && speed().liveSpeedTps !== null && speed().liveSpeedTps !== undefined) {
      return `${tr("Generating", "生成中")} · ~${formatTokens(speed().liveOutputTokens ?? 0)} ${tr("tokens (estimated)", "tokens（估算）")}`;
    }
    const parts: string[] = [];
    if (speed().lastOutputTokens !== null && speed().lastOutputTokens !== undefined) {
      parts.push(`${formatTokens(speed().lastOutputTokens ?? 0)} ${tr("output tokens", "输出 tokens")}`);
    }
    if (speed().lastGenerationMs !== null && speed().lastGenerationMs !== undefined) {
      parts.push(`${((speed().lastGenerationMs ?? 0) / 1000).toFixed(1)}s`);
    }
    return parts.length === 0
      ? tr("Last turn", "上一轮")
      : `${tr("Last turn", "上一轮")} · ${parts.join(" · ")}`;
  };
  const hasRows = () =>
    (speed().averageSpeedTps !== null && speed().averageSpeedTps !== undefined) ||
    (speed().peakSpeedTps !== null && speed().peakSpeedTps !== undefined) ||
    (speed().costUsd !== null && speed().costUsd !== undefined);
  const total = () => speed().totalTokens;
  const barWidth = (amount: number) =>
    total() > 0 ? Math.max((amount / total()) * 236, amount > 0 ? 2 : 0) : 0;
  const legendItem = (color: string, label: string, value: string) => (
    <View class="flex-none flex-row items-center gap-1">
      <View class={`size-1.5 flex-none rounded-full ${color}`} />
      <Text class="text-xs text-muted-foreground">{label}</Text>
      <Text class="text-xs font-medium text-foreground">{value}</Text>
    </View>
  );
  return (
    <View
      testID="token-speed-tooltip"
      class="w-[268px] flex-col gap-2.5 rounded-2xl border border-border/55 bg-popover p-4 shadow-md"
      style={{ borderCurve: "continuous" }}
    >
      <TooltipCardHeader
        title={tr("Token speed", "Token 速度")}
        icon={GAUGE_ICON}
        tone={speed().live ? "accent-ink" : "foreground"}
        badge={speed().live ? tr("Generating", "生成中") : undefined}
      />
      <View class="w-full flex-col gap-0.75">
        <Text class={`text-[27px] font-semibold tabular-nums ${accent()}`}>{hero()}</Text>
        <Text class="text-xs text-muted-foreground">{subtitle()}</Text>
      </View>
      <If when={hasRows()}>
        <Divider />
        <View class="w-full flex-col gap-1.5">
          <If when={speed().averageSpeedTps !== null && speed().averageSpeedTps !== undefined}>
            <TooltipRow
              label={tr("Average", "平均速度")}
              value={`${formatSpeed(speed().averageSpeedTps ?? 0)} · ${speed().turns} ${tr("turns", "轮")}`}
            />
          </If>
          <If when={speed().peakSpeedTps !== null && speed().peakSpeedTps !== undefined}>
            <TooltipRow
              label={tr("Peak", "峰值")}
              value={formatSpeed(speed().peakSpeedTps ?? 0)}
            />
          </If>
          <If when={speed().costUsd !== null && speed().costUsd !== undefined}>
            <TooltipRow
              label={tr("Cost", "费用")}
              value={`$${(speed().costUsd ?? 0).toFixed(3)}`}
            />
          </If>
        </View>
      </If>
      <If when={total() > 0}>
        <Divider />
        <TooltipRow
          label={tr("Session", "本会话")}
          value={`${formatTokens(total())} ${tr("total tokens", "总 tokens")}`}
        />
        <View class="h-1.5 w-full flex-row overflow-hidden rounded-full bg-muted">
          <If when={speed().inputTokens > 0}>
            <View
              class="h-full flex-none bg-brand-accent/35"
              style={{ width: barWidth(speed().inputTokens) }}
            />
          </If>
          <If when={speed().outputTokens > 0}>
            <View
              class="h-full flex-none bg-brand-accent"
              style={{ width: barWidth(speed().outputTokens) }}
            />
          </If>
          <If when={speed().cachedTokens > 0}>
            <View
              class="h-full flex-none bg-muted-foreground/45"
              style={{ width: barWidth(speed().cachedTokens) }}
            />
          </If>
        </View>
        <View class="w-full flex-row flex-wrap items-center gap-2 pt-px">
          <If when={speed().inputTokens > 0}>
            {legendItem("bg-brand-accent/35", tr("In", "输入"), formatTokens(speed().inputTokens))}
          </If>
          <If when={speed().outputTokens > 0}>
            {legendItem(
              "bg-brand-accent",
              tr("Out", "输出"),
              formatTokens(speed().outputTokens),
            )}
          </If>
          <If when={speed().cachedTokens > 0}>
            {legendItem(
              "bg-muted-foreground/45",
              tr("Cached", "缓存"),
              formatTokens(speed().cachedTokens),
            )}
          </If>
        </View>
      </If>
    </View>
  );
}

function ContextChip() {
  const context = () => status()?.context;
  const percent = () => context()?.percent ?? null;
  const tone = () => {
    const pct = percent();
    if (pct !== null && pct >= 90) return "destructive";
    if (pct !== null && pct >= 70) return "warning";
    return "muted-foreground";
  };
  const textColor = () =>
    tone() === "destructive"
      ? "text-destructive"
      : tone() === "warning"
        ? "text-warning"
        : "text-muted-foreground";
  return (
    <HoverCard
      placement="top"
      align="end"
      offset={8}
      margin={8}
      openDelay={180}
      closeDelay={120}
      trigger={
        <BaseButton
          testID="composer-context-usage"
          accessibilityLabel={contextTooltip(context() ?? { percent: null, tokens: null, window: null, ratio: null })}
          class={`min-h-7 flex-none flex-row items-center gap-1.25 rounded-lg px-1.5 focus-visible:outline-2 focus-visible:outline-ring hover:bg-accent active:opacity-75 ${textColor()}`}
        >
          <Icon svg={SIGNAL_ICON} size={17} tone={tone() === "warning" || tone() === "destructive" ? tone() as "warning" | "destructive" : "muted-foreground"} />
          <Text class={`text-xs font-medium tabular-nums ${textColor()}`}>
            {percent() !== null ? `${percent()}%` : "—"}
          </Text>
          <If when={percent() !== null}>
            <Text class={`text-xs ${textColor()}`}>{tr("used", "已用")}</Text>
          </If>
        </BaseButton>
      }
    >
      <ContextTooltip context={context() ?? { percent: null, tokens: null, window: null, ratio: null }} />
    </HoverCard>
  );
}

function SpeedChip() {
  const speed = () => status()?.speed;
  const live = () => speed()?.live ?? false;
  const display = () => {
    const current = speed();
    if (!current) return "";
    if (current.live && current.liveSpeedTps !== null && current.liveSpeedTps !== undefined) {
      return `~${formatSpeed(current.liveSpeedTps)}`;
    }
    if (current.lastSpeedTps !== null && current.lastSpeedTps !== undefined) {
      return formatSpeed(current.lastSpeedTps);
    }
    return "";
  };
  return (
    <If when={speed() !== null && speed() !== undefined}>
      <HoverCard
        placement="top"
        align="end"
        offset={8}
        margin={8}
        openDelay={180}
        closeDelay={120}
        trigger={
          <BaseButton
            testID="composer-token-speed"
            accessibilityLabel={speedTooltip(speed()!)}
            class={`min-h-7 flex-none flex-row items-center gap-1 rounded-lg px-1.5 focus-visible:outline-2 focus-visible:outline-ring hover:bg-accent active:opacity-75 ${
              live() ? "text-accent-ink" : "text-muted-foreground"
            }`}
          >
            <Icon svg={BOLT_ICON} size={16} tone={live() ? "accent-ink" : "muted-foreground"} />
            <Text
              class={`text-xs font-medium tabular-nums ${
                live() ? "text-accent-ink" : "text-muted-foreground"
              }`}
            >
              {display()}
            </Text>
          </BaseButton>
        }
      >
        <SpeedTooltip speed={speed()!} />
      </HoverCard>
    </If>
  );
}

function CurrentRow() {
  const picker = () => status()?.picker;
  return (
    <View
      testID="branch-current"
      class="h-8 w-full flex-row items-center gap-2 rounded-lg bg-secondary px-2"
    >
      <Icon svg={GIT_BRANCH_ICON} size={16} tone="muted-foreground" />
      <Text class="min-w-0 flex-1 truncate font-mono text-[13px] font-medium text-foreground">
        {picker()?.current ?? ""}
      </Text>
      <Icon svg={icons.check} size={16} tone="accent-ink" />
    </View>
  );
}

function Banner(props: { testID: string; message: string; destructive?: boolean }) {
  return (
    <View class="w-full px-1">
      <View
        testID={props.testID}
        class="mb-1 w-full rounded-md bg-foreground/5 px-2 py-1.5"
      >
        <Text class={`w-full text-[13px] ${props.destructive ? "text-destructive" : "text-muted-foreground"}`}>
          {props.message}
        </Text>
      </View>
    </View>
  );
}

function BranchPanel() {
  const picker = (): BranchPickerView | undefined => status()?.picker;
  const scrollOffset = signal(0);
  let scrollRef: ScrollRef | undefined;
  effect(() => {
    const current = picker();
    if (!current?.open) return;
    const count = current.options.length;
    if (count === 0) return;
    const highlight = Math.min(current.highlight, count - 1);
    const content = count * 32 + Math.max(count - 1, 0) + 8;
    const viewport = Math.min(content, 240);
    const top = 4 + highlight * 33;
    const bottom = top + 32;
    const offset = scrollOffset();
    let target = offset;
    if (top < offset) target = top;
    else if (bottom > offset + viewport) target = bottom - viewport;
    const maxOffset = Math.max(content - viewport, 0);
    const clamped = Math.min(Math.max(target, 0), maxOffset);
    if (Math.abs(clamped - offset) > 0.5) {
      scrollOffset.set(clamped);
      scrollRef?.scrollTo({ y: clamped, animated: false });
    }
  });
  return (
    <View
      testID="branch-panel"
      class="w-[378px] flex-col rounded-2xl border border-border/55 bg-card p-2 shadow-md"
      style={{ borderCurve: "continuous" }}
    >
      <View class="min-h-[38px] w-full flex-row items-center px-2">
        <Text class="flex-1 text-sm font-semibold text-foreground">
          {tr("Local branches", "本地分支")}
        </Text>
        <If when={picker()?.current !== null && picker()?.current !== undefined}>
          <BaseButton
            testID="branch-copy"
            accessibilityLabel={
              picker()?.copied
                ? tr("Branch copied", "分支已复制")
                : tr("Copy branch name", "复制分支名")
            }
            onPress={() => ComposerStatusBridge.copyBranch()}
            class="size-7 items-center justify-center rounded-md hover:bg-foreground/6 active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring"
          >
            <Icon
              svg={picker()?.copied ? icons.check : icons.copy}
              size={13}
              tone={picker()?.copied ? "accent-ink" : "muted-foreground"}
            />
          </BaseButton>
        </If>
      </View>
      <View class="w-full px-1 pb-1">
        <View class="h-[38px] w-full flex-row items-center gap-2 rounded-[7px] border border-border/45 bg-background px-3 focus-within:border-ring">
          <Icon svg={SEARCH_ICON} size={16} tone="muted-foreground" />
          <Input
            testID="branch-search"
            autoFocus
            value={picker()?.query ?? ""}
            accessibilityLabel={tr("Search branches", "搜索分支")}
            placeholder={tr("Search or create a branch…", "搜索或创建分支…")}
            submitBehavior="submit"
            autoCapitalize="none"
            autoCorrect={false}
            onChange={({ value }: { value: string }) => ComposerStatusBridge.setBranchQuery(value)}
            onSubmit={() => ComposerStatusBridge.pickBranchHighlighted()}
            class="h-[30px] flex-1 bg-transparent text-sm text-foreground"
          />
        </View>
      </View>
      <If when={picker()?.blocker !== null && picker()?.blocker !== undefined}>
        <Banner testID="branch-blocker" message={picker()?.blocker ?? ""} />
      </If>
      <If when={picker()?.pending}>
        <Banner testID="branch-pending" message={tr("Switching branch…", "正在切换分支…")} />
      </If>
      <If when={picker()?.error !== null && picker()?.error !== undefined}>
        <Banner testID="branch-error" message={picker()?.error ?? ""} destructive />
      </If>
      <If when={picker()?.current !== null && picker()?.current !== undefined}>
        <View class="px-1 pb-0.5">
          <CurrentRow />
        </View>
      </If>
      <View class="px-1">
        <View class="h-px w-full bg-border/35" />
      </View>
      <If when={picker()?.loading}>
        <View testID="branch-loading" class="w-full px-2 py-2.5">
          <Text class="text-[13px] text-muted-foreground">
            {tr("Loading branches…", "正在加载分支…")}
          </Text>
        </View>
      </If>
      <If when={picker()?.loadError !== null && picker()?.loadError !== undefined}>
        <View testID="branch-load-error" class="w-full flex-col gap-1.5 px-2 py-2">
          <Text class="w-full text-[13px] text-destructive">
            {picker()?.loadError ?? ""}
          </Text>
          <BaseButton
            testID="branch-retry"
            accessibilityLabel={tr("Retry", "重试")}
            onPress={() => ComposerStatusBridge.retryBranches()}
            class="h-7 flex-none items-center justify-center self-start rounded-lg border border-transparent bg-foreground/6 px-2.5 text-xs font-medium text-foreground hover:bg-foreground/10 active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring"
          >
            <Text class="text-xs font-medium text-foreground">{tr("Retry", "重试")}</Text>
          </BaseButton>
        </View>
      </If>
      <If
        when={
          !(picker()?.loading ?? false) &&
          (picker()?.loadError === null || picker()?.loadError === undefined) &&
          (picker()?.options.length ?? 0) === 0
        }
      >
        <View testID="branch-empty" role="status" class="w-full px-2 py-2.5">
          <Text class="text-[13px] text-muted-foreground">{picker()?.empty ?? ""}</Text>
        </View>
      </If>
      <If
        when={
          !(picker()?.loading ?? false) &&
          (picker()?.loadError === null || picker()?.loadError === undefined) &&
          (picker()?.options.length ?? 0) > 0
        }
      >
        <Scroll
          ref={scrollRef}
          class="max-h-[240px] w-full"
          onScroll={(event) => scrollOffset.set(event.offset.y)}
        >
          <View role="listbox" class="w-full flex-col gap-px p-1">
            <Each of={picker()?.options ?? []} key={(option, index) => `${index}:${option.label}`}>
              {(option, index) => (
                <BaseButton
                  testID={option().create ? "branch-create" : `branch-option-${index()}`}
                  accessibilityLabel={option().label}
                  selected={index() === (picker()?.highlight ?? 0)}
                  onMouseMove={() => ComposerStatusBridge.setBranchHighlight(index())}
                  onPress={() => ComposerStatusBridge.pickBranch(index())}
                  class={`h-8 w-full flex-row items-center gap-2 rounded-lg px-2 transition-colors motion-reduce:transition-none focus-visible:outline-2 focus-visible:outline-ring ${
                    index() === (picker()?.highlight ?? 0) ? "bg-accent" : "hover:bg-foreground/6"
                  } ${
                    (picker()?.blocker !== null && picker()?.blocker !== undefined) ||
                    (picker()?.pending ?? false)
                      ? "opacity-55"
                      : ""
                  }`}
                >
                  <Icon
                    svg={option().create ? icons.plus : GIT_BRANCH_ICON}
                    size={16}
                    tone="muted-foreground"
                  />
                  <Text class="min-w-0 flex-1 truncate font-mono text-[13px] text-foreground">
                    {option().label}
                  </Text>
                </BaseButton>
              )}
            </Each>
          </View>
        </Scroll>
      </If>
    </View>
  );
}

function BranchChip() {
  const git = () => status()?.git;
  const open = () => status()?.picker.open ?? false;
  effect(() => {
    const picker = status()?.picker;
    if (!picker?.open) return;
    const unbind = [
      keymap.bind("down", () => ComposerStatusBridge.moveBranch(true), {
        when: "always",
        repeat: true,
        scope: "app",
      }),
      keymap.bind("up", () => ComposerStatusBridge.moveBranch(false), {
        when: "always",
        repeat: true,
        scope: "app",
      }),
      keymap.bind("enter", () => ComposerStatusBridge.pickBranchHighlighted(), {
        when: "always",
        scope: "app",
      }),
    ];
    cleanup(() => unbind.forEach((remove) => remove()));
  });
  return (
    <Popover
      open={open()}
      onOpenChange={(event) => ComposerStatusBridge.setBranchOpen(event.open)}
      onCancel={() => ComposerStatusBridge.setBranchOpen(false)}
      placement="top"
      align="start"
      offset={8}
      margin={8}
      trigger={
        <BaseButton
          testID="composer-git-branch"
          accessibilityLabel={
            tr(
              `Git branch ${git()?.label ?? ""}, switch branch`,
              `Git 分支 ${git()?.label ?? ""}，切换分支`,
            )
          }
          class={`min-h-7 min-w-0 flex-row items-center gap-1.25 rounded-lg px-1 py-0.5 transition-colors motion-reduce:transition-none focus-visible:outline-2 focus-visible:outline-ring ${
            open()
              ? "text-accent-ink"
              : "text-muted-foreground hover:text-foreground active:text-accent-ink"
          }`}
        >
          <Icon svg={GIT_BRANCH_ICON} size={14} tone={open() ? "accent-ink" : "muted-foreground"} />
          <Text
            class={`min-w-0 truncate text-[13px] ${
              open()
                ? "text-accent-ink"
                : "text-muted-foreground hover:text-foreground active:text-accent-ink"
            }`}
          >
            {git()?.label ?? ""}
          </Text>
          <Icon
            svg={CHEVRON_DOWN_ICON}
            size={10}
            tone={open() ? "accent-ink" : "muted-foreground"}
          />
        </BaseButton>
      }
    >
      <BranchPanel />
    </Popover>
  );
}

function DetachedChip() {
  const git = () => status()?.git;
  const copied = () => status()?.detachedCopied ?? false;
  return (
    <BaseButton
      testID="composer-git-branch"
      accessibilityLabel={
        copied()
          ? tr("Branch copied", "分支已复制")
          : `${git()?.description ?? ""} — ${tr("copy to clipboard", "复制到剪贴板")}`
      }
      tooltip={
        <Tooltip
          class="rounded-[7px] border border-border bg-card px-[9px] py-1.5"
        >
          <Text class="text-[11px] text-foreground">
            {copied()
              ? tr("Copied", "已复制")
              : `${git()?.description ?? ""} · ${tr("Click to copy", "点击复制")}`}
          </Text>
        </Tooltip>
      }
      onPress={() => ComposerStatusBridge.copyDetached()}
      class={`min-w-0 flex-row items-center gap-1.25 rounded-lg px-1 py-0.5 focus-visible:outline-2 focus-visible:outline-ring ${
        copied()
          ? "text-accent-ink"
          : "text-muted-foreground hover:text-foreground active:text-accent-ink"
      }`}
    >
      <Icon
        svg={copied() ? icons.check : COMMIT_ICON}
        size={14}
        tone={copied() ? "accent-ink" : "muted-foreground"}
      />
      <Text class={`min-w-0 truncate text-[11px] ${copied() ? "text-accent-ink" : "text-muted-foreground"}`}>
        {copied() ? tr("Copied", "已复制") : (git()?.label ?? "")}
      </Text>
    </BaseButton>
  );
}

/** Workspace, git branch and usage status strip below the composer. */
export function ComposerStatus() {
  const state = () => status();
  const workspaceName = () => state()?.workspaceName ?? null;
  return (
    <View
      testID="composer-status-strip"
      class="min-h-[30px] w-full flex-row items-center justify-between gap-2.5"
    >
      <View class="min-w-0 flex-1 flex-row items-center gap-2.5">
        <If when={workspaceName() !== null}>
          <BaseButton
            testID="composer-workspace"
            accessibilityLabel={`${tr("Workspace", "工作区")}: ${workspaceName() ?? ""} — ${state()?.revealLabel ?? ""}`}
            onPress={() => ComposerStatusBridge.revealWorkspace()}
            class="min-h-7 min-w-0 max-w-[200px] flex-row items-center gap-1.25 rounded-lg px-1 text-muted-foreground hover:text-foreground active:text-accent-ink focus-visible:outline-2 focus-visible:outline-ring"
          >
            <Icon svg={FOLDER_ICON} size={14} tone="muted-foreground" />
            <Text class="min-w-0 truncate text-[13px]">{workspaceName() ?? ""}</Text>
          </BaseButton>
        </If>
        <If when={state()?.git?.kind === "branch"}>
          <BranchChip />
        </If>
        <If when={state()?.git?.kind === "detached"}>
          <DetachedChip />
        </If>
      </View>
      <If when={state()?.showRight}>
        <View class="flex-row items-center gap-2">
          <If when={state()?.speed !== null && state()?.speed !== undefined}>
            <SpeedChip />
            <View class="h-3 w-px bg-input/85" />
          </If>
          <ContextChip />
        </View>
      </If>
    </View>
  );
}
