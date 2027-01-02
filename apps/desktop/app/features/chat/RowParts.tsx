import { t } from "nsh/i18n";
import { Clipboard, Image, Scroll, Text, View, signal, effect } from "nsh";
import { Button as BaseButton, Collapsible, DiffView, TextView, Tooltip, type TextViewImage } from "nsh/base";
import { Button } from "../../ui";
import {
  Chat,
  type BylineView,
  type ProcessView,
  type RowMeta,
  type RowView,
  type StepView,
} from "peno/native";
import { Icon, icons } from "../../ui";
import { svgSource } from "./ChatPage";

const COPY_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg>';
const COPY_CHECK_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>';
const CIRCLE_CHECK_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/></svg>';
const CIRCLE_X_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="m15 9-6 6"/><path d="m9 9 6 6"/></svg>';
const CIRCLE_ALERT_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="12" y1="8" x2="12" y2="12"/><line x1="12" y1="16" x2="12.01" y2="16"/></svg>';
const CIRCLE_SLASH_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M4.9 4.9 19.1 19.1"/></svg>';
const TOOL_CHECK_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m5 12 4.5 4.5L19 7"/></svg>';

const BODY_INSET = 60;

function isUnifiedPatch(language: string | undefined, code: string): boolean {
  return (
    (language === "diff" || language === "patch") &&
    code.split("\n").some((line) => line.startsWith("--- ")) &&
    code.split("\n").some((line) => line.startsWith("+++ ")) &&
    code.split("\n").some((line) => line.startsWith("@@ -") && line.includes(" @@"))
  );
}

function TooltipBubble(props: { testID?: string; label: string }) {
  return (
    <Tooltip
      testID={props.testID}
      placement="top"
      offset={6}
      class="rounded-lg border border-border/40 bg-card/95 px-[9px] py-1.5"
    >
      <Text class="text-[13px] text-foreground">{props.label}</Text>
    </Tooltip>
  );
}

function CopyIcon(props: { label: string; text: string }) {
  const copied = signal(false);
  const copy = async () => {
    if (!props.text) return;
    if ((await Clipboard.writeText(props.text)) === "failed") return;
    copied.set(true);
    setTimeout(() => copied.set(false), 1400);
  };
  return (
    <View
      tooltip={
        <TooltipBubble label={copied() ? t("copied_2e84b8") : props.label} />
      }
    >
      <BaseButton
        accessibilityLabel={`${props.label}${copied() ? ` — ${t("copied_f458d9")}` : ""}`}
        onPress={() => { void copy(); }}
        class="size-6 shrink-0 items-center justify-center rounded-md hover:bg-foreground/6"
      >
        <Image
          src={svgSource(copied() ? COPY_CHECK_ICON : COPY_ICON)}
          accessible={false}
          class={`size-[14px] ${copied() ? "text-accent-ink" : "text-muted-foreground"}`}
        />
      </BaseButton>
    </View>
  );
}

function CopyTextButton(props: { text: string; onCode?: boolean }) {
  const copied = signal(false);
  const copy = async () => {
    if (!props.text) return;
    if ((await Clipboard.writeText(props.text)) === "failed") return;
    copied.set(true);
    setTimeout(() => copied.set(false), 1400);
  };
  if (props.onCode) {
    return (
      <BaseButton
        onPress={() => { void copy(); }}
        class="h-7 shrink-0 items-center justify-center rounded-lg px-2.5 hover:bg-code-foreground/8"
      >
        <Text class="text-xs font-medium text-code-foreground/85">
          {copied() ? t("copied_2e84b8") : t("copy_f5a24d")}
        </Text>
      </BaseButton>
    );
  }
  return (
    <Button variant="ghost" size="sm" onPress={() => { void copy(); }}>
      {copied() ? t("copied_2e84b8") : t("copy_f5a24d")}
    </Button>
  );
}

function MessageTime(props: { key: string; relative: string; absolute: string }) {
  return (
    <View
      testID={`message-time-${props.key}`}
      class="h-6 shrink-0 items-center justify-center px-1"
      tooltip={<TooltipBubble testID={`message-time-tooltip-${props.key}`} label={props.absolute} />}
    >
      <Text class="text-xs text-muted-foreground">{props.relative}</Text>
    </View>
  );
}

function MessageFooter(props: {
  key: string;
  relative: string;
  absolute: string;
  copyLabel: string;
  copyText: string;
  stats?: string;
  statsExact?: string;
}) {
  return (
    <View class="mt-1 flex-row items-center gap-2 opacity-0 pointer-events-none transition-opacity duration-150 motion-reduce:transition-none group-hover:opacity-100 group-hover:pointer-events-auto group-focus-within:opacity-100 group-focus-within:pointer-events-auto">
      <If when={props.relative}>
        <MessageTime key={props.key} relative={props.relative} absolute={props.absolute} />
      </If>
      <If when={props.copyText}>
        <CopyIcon label={props.copyLabel} text={props.copyText} />
      </If>
      <If when={props.stats}>
        <View
          testID={`message-stats-${props.key}`}
          class="flex-row items-center gap-1 min-w-0 flex-1"
          tooltip={
            <TooltipBubble
              testID={`message-stats-tooltip-${props.key}`}
              label={props.statsExact ?? ""}
            />
          }
        >
          <Text class="min-w-0 truncate text-xs text-muted-foreground">{props.stats ?? ""}</Text>
        </View>
      </If>
    </View>
  );
}

function UserRow(props: { meta: RowMeta; view: RowView }) {
  const data = () => props.view.user;
  return (
    <View
      testID={`message-${props.meta.key}`}
      class="group w-full flex-col items-end"
    >
      <View class="max-w-[78%] flex-col gap-2 rounded-2xl bg-secondary px-[22px] py-[14px]">
        <If when={data()?.attachments.length}>
          <View class="flex-row flex-wrap items-center gap-1.5">
            {data()?.attachments.map((attachment, index) => (
              <If when={attachment.src} else={
                <View class="rounded-md border border-border bg-background px-2 py-1">
                  <Text class="truncate text-[11px] text-secondary-foreground">{attachment.label}</Text>
                </View>
              }>
                {(src) => (
                  <BaseButton
                    testID="message-image"
                    accessibilityLabel={`${t("view_image_9a5b1c")} ${attachment.name}`}
                    onPress={() => Chat.openImage(src(), attachment.alt)}
                    class="size-40 overflow-hidden rounded-2xl border border-border bg-muted hover:opacity-90"
                  >
                    <Image src={src()} accessibilityLabel={attachment.alt} class="size-full object-cover" />
                  </BaseButton>
                )}
              </If>
            ))}
          </View>
        </If>
        <Text class="text-[15px] leading-[22px] text-secondary-foreground">
          {data()?.text ?? ""}
        </Text>
      </View>
      <If when={Boolean(props.view.timeRelative) || (data()?.text.trim() ?? "") !== ""}>
        <MessageFooter
          key={props.meta.key}
          relative={props.view.timeRelative}
          absolute={props.view.timeAbsolute}
          copyLabel={t("copy_message_193d2c")}
          copyText={data()?.text ?? ""}
        />
      </If>
    </View>
  );
}

/** Markdown image with its resolved source and a capped display height. */
function MarkdownImage(props: { image: TextViewImage }) {
  const src = signal("");
  effect(() => {
    let live = true;
    void Chat.resolveImage(props.image.src).then((resolved) => {
      if (live) src.set(resolved);
    });
    return () => {
      live = false;
    };
  });
  return (
    <View
      testID="markdown-image"
      class="max-w-full overflow-hidden rounded-lg"
      style={{ width: 260, height: 180 }}
    >
      <Image
        src={src()}
        accessibilityLabel={props.image.alt ?? ""}
        class="size-full rounded-lg object-contain"
      />
    </View>
  );
}

function AssistantRow(props: { meta: RowMeta; view: RowView }) {
  const data = () => props.view.assistant;
  const showFooter = () => Boolean(data()?.copy);
  return (
    <View
      testID={`message-${props.meta.key}`}
      class="group w-full flex-col items-start gap-2 py-1 pl-[60px]"
    >
      <If when={props.meta.check}>
        <View class="absolute left-0 top-0 size-8 items-center justify-center bg-background text-success">
          <Image src={svgSource(COPY_CHECK_ICON)} accessible={false} class="size-[17px]" />
        </View>
      </If>
      <View class="w-full">
        <TextView
          markdown={data()?.markdown ?? ""}
          options={{
            streaming: data()?.streaming ?? false,
            math: false,
            html: false,
          }}
          selectable
          links="open"
          streamingCaret={
            data()?.streaming ? (
              <View class="h-4 w-0.5 rounded-sm bg-brand-accent" />
            ) : undefined
          }
          codeBlockActions={data()?.streaming ? [{ id: "copy" }] : undefined}
          renderCodeBlock={(code) => {
            if (isUnifiedPatch(code.language, code.code)) {
              const lines = code.code.split("\n").length;
              const height = Math.min(336, Math.max(96, lines * 24));
              return (
                <View class="w-full overflow-hidden rounded-2xl border border-border bg-code-surface">
                  <View class="min-h-11 flex-row items-center gap-2 border-b border-border px-4">
                    <Text class="flex-1 text-sm font-medium">{t("changes_a37203")}</Text>
                    <CopyTextButton text={code.code} />
                  </View>
                  <DiffView patch={code.code} layout="unified" class="w-full" style={{ height }} />
                </View>
              );
            }
            return (
              <View class="w-full overflow-hidden rounded-2xl border border-border bg-code-surface">
                <View class="flex-row items-center justify-between gap-2 border-b border-border bg-card py-1 pl-3 pr-1.5">
                  <Text class="font-mono text-[13px] font-medium text-muted-foreground">
                    {code.language || t("code_a22671")}
                  </Text>
                  <CopyTextButton text={code.code} />
                </View>
                <TextView
                  document={{ blocks: [{ type: "codeBlock", code: code.code, language: code.language }] }}
                  options={{ math: false, html: false }}
                  selectable
                  codeBlockLanguageLabel={false}
                  classes={{ codeBlock: "border-0 rounded-none bg-transparent", codeBlockScroll: "bg-transparent" }}
                />
              </View>
            );
          }}
          renderImage={(image) => <MarkdownImage image={image} />}
          onImagePress={(event) => Chat.openMarkdownImage(event.image.src, event.image.alt ?? "")}
          class="w-full gap-3 text-base leading-6 text-foreground"
        />
      </View>
      <If when={showFooter()}>
        <MessageFooter
          key={props.meta.key}
          relative={props.view.timeRelative}
          absolute={props.view.timeAbsolute}
          copyLabel={t("copy_reply_4b16d1")}
          copyText={data()?.markdown ?? ""}
          stats={data()?.stats}
          statsExact={data()?.statsExact}
        />
      </If>
    </View>
  );
}

function ProcessStepBody(props: { kind: string; body?: StepView["body"] }) {
  return (
    <View
      testID={props.kind === "thinking" ? "thinking-detail" : "tool-detail"}
      class="w-full pb-2 pl-[60px] pr-1 pt-0.5"
    >
      <View class="w-full rounded-xl bg-code-bg px-3 py-2.5">
        <If when={props.kind === "thinking"}>
          <Text class="text-[13px] leading-[19px] text-code-foreground/85">
            {props.body?.thinking ?? ""}
          </Text>
        </If>
        <If when={props.kind === "tool"}>
          <View class="flex-col gap-2">
            <If when={props.body?.result}>
              {(result) => (
                <View class="flex-col gap-1.5">
                  <Scroll class="max-h-[280px] w-full">
                    <Text class="w-full font-mono text-[13px] leading-[22px] text-code-foreground">
                      {result()}
                    </Text>
                  </Scroll>
                  <View class="flex-row justify-end">
                    <CopyTextButton text={result()} onCode />
                  </View>
                </View>
              )}
            </If>
            <If when={props.body?.input}>
              {(input) => (
                <Scroll class="max-h-[200px] w-full">
                  <Text class="w-full font-mono text-[13px] leading-5 text-code-foreground/85">
                    {input()}
                  </Text>
                </Scroll>
              )}
            </If>
            <If when={props.body?.images.length}>
              <View class="flex-row flex-wrap gap-1.5">
                {props.body?.images.map((image, index) => (
                  <BaseButton
                    testID="tool-image"
                    accessibilityLabel={image.alt}
                    onPress={() => Chat.openImage(image.src, t("tool_image_552ef5"))}
                    class="h-[200px] w-[280px] overflow-hidden rounded-lg border border-border bg-muted hover:opacity-90"
                  >
                    <Image src={image.src} accessibilityLabel={image.alt} class="size-full object-contain" />
                  </BaseButton>
                ))}
              </View>
            </If>
          </View>
        </If>
      </View>
    </View>
  );
}

function StepIcon(props: { step: StepView }) {
  const tone = () => {
    switch (props.step.status) {
      case "running":
        return "text-brand-accent";
      case "awaiting":
        return "text-warning";
      case "failed":
        return "text-destructive";
      case "done":
        return "text-success";
      default:
        return "text-muted-foreground";
    }
  };
  return (
    <View class="-ml-1 mr-6 size-6 shrink-0 items-center justify-center rounded-full bg-background">
      <If when={props.step.kind === "thinking" && props.step.status !== "running"}>
        <Image src={svgSource(CIRCLE_CHECK_ICON)} accessible={false} class="size-[15px]" />
      </If>
      <If when={props.step.kind === "tool"}>
        <Image src={svgSource(props.step.icon)} accessible={false} class="size-[15px]" />
      </If>
      <If when={props.step.kind === "thinking" && props.step.status === "running"}>
        <View class="flex-row items-center gap-[3px]">
          <View class="size-1 rounded-full bg-brand-accent opacity-70" />
          <View class="size-1 rounded-full bg-brand-accent" />
          <View class="size-1 rounded-full bg-brand-accent opacity-70" />
        </View>
      </If>
    </View>
  );
}

function ProcessRow(props: { meta: RowMeta; view: RowView }) {
  const data = () => props.view.process;
  const single = () => data()?.single ?? false;
  const headerIcon = () => {
    const p = data();
    if (!p) return "";
    if (p.awaiting) return CIRCLE_ALERT_ICON;
    if (p.live) return icons.signal;
    if (p.failed) return CIRCLE_X_ICON;
    if (p.interrupted) return CIRCLE_SLASH_ICON;
    return icons.signal;
  };
  const headerTone = () => {
    const p = data();
    if (p?.awaiting) return "text-warning";
    if (p?.live && !p.awaiting) return "text-brand-accent";
    if (p?.failed) return "text-destructive";
    return "text-muted-foreground";
  };
  const stepBody = (step: StepView) =>
    step.body ? <ProcessStepBody kind={step.kind} body={step.body} /> : undefined;
  return (
    <View class="w-full flex-col">
      <Collapsible
        open={data()?.open ?? false}
        reveal
        content={
          single() ? (
            data()?.steps.map((step) => (step.body ? stepBody(step) : <View />))
          ) : (
            <View class="w-full flex-col gap-1">
              {data()?.steps.map((step) => (
                <View class="w-full flex-col">
                  <Collapsible
                    open={step.open}
                    reveal
                    content={stepBody(step)}
                  >
                    <BaseButton
                      testID={`${step.kind}-step-${step.key}`}
                      accessibilityLabel={step.accessible}
                      expanded={step.open}
                      onPress={() => Chat.toggleOpen(step.key)}
                      class="h-8 w-full flex-row items-center gap-2 rounded-md px-2 hover:bg-foreground/6"
                    >
                      <StepIcon step={step} />
                      <Text class="min-w-0 flex-1 truncate text-sm font-medium">{step.label}</Text>
                      <Text class="text-xs tabular-nums text-muted-foreground">{step.duration}</Text>
                      <Icon svg={icons.chevronRight} size={13} tone="muted-foreground" />
                    </BaseButton>
                  </Collapsible>
                </View>
              ))}
            </View>
          )
        }
      >
        <BaseButton
          testID={`process-group-${props.meta.key}`}
          accessibilityLabel={data()?.accessible ?? ""}
          expanded={data()?.open ?? false}
          onPress={() => {
            if (single()) Chat.toggleOpen(props.meta.key);
            else Chat.toggleFold(props.meta.key);
          }}
          class="h-8 w-full flex-row items-center gap-2 rounded-md px-2 hover:bg-foreground/6"
        >
          <View class="-ml-1 mr-6 size-6 shrink-0 items-center justify-center rounded-full bg-background">
            <Image src={svgSource(headerIcon())} accessible={false} class={`size-5 shrink-0 ${headerTone()}`} />
          </View>
          <Text
            testID={single() ? `${data()?.steps[0]?.kind ?? "tool"}-step-${props.meta.key}` : undefined}
            class={`min-w-0 truncate text-sm font-medium ${single() ? "flex-1" : "max-w-[45%] shrink"}`}
          >
            {data()?.title ?? ""}
          </Text>
          <If when={!single()}>
            <Text class="min-w-0 flex-1 truncate text-sm text-muted-foreground">{data()?.detail ?? ""}</Text>
          </If>
          <Icon svg={icons.chevronRight} size={13} tone="muted-foreground" />
          <View class="flex-1" />
          <Text class="text-[13px] tabular-nums text-muted-foreground">{data()?.elapsed ?? ""}</Text>
        </BaseButton>
        <If when={(data()?.preview.length ?? 0) > 0 && !(data()?.open ?? false) && data()?.live}>
          <View testID="process-preview" class="w-full py-1 pl-[60px]">
            {data()?.preview.map((row) => (
              <View class="flex-row items-center gap-2 py-[3px]">
                <View class="size-[18px] w-5 shrink-0 items-center justify-center">
                  <If when={row.kind === "tool"} else={<View class="size-[5px] rounded-full bg-muted-foreground/75" />}>
                    <Image src={svgSource(row.icon)} accessible={false} class="size-[14px] text-muted-foreground" />
                  </If>
                </View>
                <Text class="min-w-0 flex-1 truncate text-xs text-muted-foreground">{row.summary}</Text>
              </View>
            ))}
          </View>
        </If>
      </Collapsible>
    </View>
  );
}

function Byline(props: { byline: BylineView }) {
  return (
    <View testID={`byline-${props.byline.key}`} class="mb-2 w-full flex-row items-center gap-3">
      <View class="w-12 shrink-0 items-start">
        <If when={props.byline.avatar} else={<Image src={svgSource(props.byline.icon)} accessible={false} class="size-8" />}>
          {(avatar) => <Image src={avatar()} accessible={false} class="size-8 rounded-lg" />}
        </If>
      </View>
      <Text class="truncate text-[15px] font-semibold text-foreground">{props.byline.name}</Text>
      <If when={props.byline.clock}>
        <Text class="text-[13px] text-muted-foreground">{props.byline.clock}</Text>
      </If>
    </View>
  );
}

export function TimelineRow(props: { meta: RowMeta; view: RowView | undefined }) {
  const view = () => props.view;
  const meta = () => props.meta;
  return (
    <View class="w-full" style={{ paddingTop: meta().top, paddingBottom: 8 }}>
      <If when={meta().trace}>
        <View
          class="absolute bottom-0 left-4 w-px bg-input"
          style={{ top: meta().traceTop, bottom: meta().traceBottom, pointerEvents: "none" }}
        />
      </If>
      <If when={meta().byline}>{(byline) => <Byline byline={byline()} />}</If>
      <If when={meta().kind === "user"}>
        <UserRow meta={meta()} view={view() ?? emptyRow} />
      </If>
      <If when={meta().kind === "assistant"}>
        <AssistantRow meta={meta()} view={view() ?? emptyRow} />
      </If>
      <If when={meta().kind === "process"}>
        <ProcessRow meta={meta()} view={view() ?? emptyRow} />
      </If>
      <If when={meta().kind === "notice"}>
        <View class="w-full py-1">
          <Text
            role={view()?.notice?.tone === "error" ? "alert" : "status"}
            accessibilityLiveRegion={view()?.notice?.tone === "error" ? "assertive" : "polite"}
            class={`text-xs ${
              view()?.notice?.tone === "error" ? "text-destructive" : "text-muted-foreground"
            }`}
          >
            {view()?.notice?.text ?? ""}
          </Text>
        </View>
      </If>
      <If when={meta().kind === "turnResult"}>
        <View class="w-full flex-col gap-0.5 py-1.5">
          <Text
            class={`text-xs ${view()?.turnError ? "text-destructive" : "text-muted-foreground"}`}
          >
            {view()?.turnResult ?? ""}
          </Text>
        </View>
      </If>
      <If when={meta().kind === "modelSwitch"}>
        <View class="w-full flex-row items-center gap-3 py-2">
          <View class="h-px flex-1 bg-border" />
          <Text role="status" class="text-xs text-muted-foreground">
            {view()?.modelSwitch ?? ""}
          </Text>
          <View class="h-px flex-1 bg-border" />
        </View>
      </If>
    </View>
  );
}

const emptyRow: RowView = {
  key: "",
  timeRelative: "",
  timeAbsolute: "",
  turnError: false,
};
