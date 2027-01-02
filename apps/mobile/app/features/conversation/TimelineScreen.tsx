import { Clipboard, Image, List, Text, View, signal, type Accessor } from "nsh";
import { Collapsible, DiffView, TextView, type TextViewCodeBlock } from "nsh/base";
import {
  Timeline,
  type AttachmentCardView,
  type AssistantMessageView,
  type NoticeView,
  type ProcessGroupView,
  type StepView,
  type TimelineIndex,
  type TimelineMeta,
  type TimelineRowView,
  type UserMessageView,
} from "peno-mobile/native";
import { live } from "../../lib/live";
import { ACCENT_TONE, DANGER_TONE, INK_TONE, MUTED_TONE, iconData, rawIconData } from "../../lib/icons";

const state = live<TimelineIndex>(() => Timeline.state());

const rowCache = new Map<string, () => TimelineRowView | undefined>();
function rowState(key: string): () => TimelineRowView | undefined {
  let read = rowCache.get(key);
  if (!read) {
    const source = live<TimelineRowView>(() => Timeline.row(key));
    read = () => source();
    rowCache.set(key, read);
  }
  return read;
}

function indicatorIcon(indicator: string): string {
  switch (indicator) {
    case "awaiting":
      return iconData("warning", DANGER_TONE);
    case "failed":
      return iconData("close", DANGER_TONE);
    case "stopped":
      return iconData("close", MUTED_TONE);
    case "running":
      return iconData("terminal", INK_TONE);
    case "thinking":
      return iconData("spark", ACCENT_TONE);
    default:
      return iconData("check", INK_TONE);
  }
}

function CopyButton(props: {
  testID: string;
  text: string;
  label: string;
  copiedLabel: string;
  compact?: boolean;
}) {
  const copied = signal(false);
  const copy = async () => {
    if (!props.text) return;
    if ((await Clipboard.writeText(props.text)) === "failed") return;
    copied.set(true);
    setTimeout(() => copied.set(false), 1600);
  };
  return props.compact ? (
    <View
      testID={props.testID}
      role="button"
      accessibilityLabel={copied() ? props.copiedLabel : props.label}
      onPress={() => {
        void copy();
      }}
      class="size-7 shrink-0 items-center justify-center rounded-lg active:opacity-60"
    >
      <Image
        src={iconData(copied() ? "copyCheck" : "copy", copied() ? ACCENT_TONE : MUTED_TONE)}
        accessible={false}
        class="size-[15px]"
      />
    </View>
  ) : (
    <View
      testID={props.testID}
      role="button"
      accessibilityLabel={copied() ? props.copiedLabel : props.label}
      onPress={() => {
        void copy();
      }}
      class="flex-row items-center gap-1.5 rounded-lg px-2 py-1 active:opacity-60"
    >
      <Image
        src={iconData(copied() ? "copyCheck" : "copy", copied() ? ACCENT_TONE : MUTED_TONE)}
        accessible={false}
        class="size-[14px]"
      />
      <Text class="text-sm text-muted-foreground">
        {copied() ? props.copiedLabel : props.label}
      </Text>
    </View>
  );
}

function CodePanel(props: {
  code: TextViewCodeBlock;
  codeLabel: string;
  copyLabel: string;
  copiedLabel: string;
}) {
  const code = () => props.code;
  const source = () => code().code;
  const patch = () =>
    (code().language === "diff" || code().language === "patch") &&
    source().includes("@@ -");
  const compact = () => {
    const lines = source().split("\n");
    return (
      lines.length > 0 &&
      lines.length < 10 &&
      lines.every(
        (line, index) =>
          index < 10 &&
          (line.startsWith("+") || line.startsWith("-")) &&
          !line.startsWith("+++ ") &&
          !line.startsWith("--- "),
      )
    );
  };
  return (
    <View testID="chat-code-block" class="w-full overflow-hidden rounded-[14px] border border-border bg-code-surface">
      <View class="flex-row items-center gap-3 pl-4">
        <Image src={iconData("file", MUTED_TONE)} accessible={false} class="size-[17px]" />
        <Text class="min-w-0 flex-1 truncate font-mono text-[13px] font-medium text-foreground">
          {code().language || props.codeLabel}
        </Text>
        <CopyButton
          testID="chat-copy-code"
          compact
          text={source()}
          label={props.copyLabel}
          copiedLabel={props.copiedLabel}
        />
      </View>
      <If when={compact()}>
        {() => (
          <View testID="chat-change-excerpt" class="w-full pb-2">
            <Each of={source().split("\n")}>
              {(line) => (
                <Text
                  class="min-h-[30px] w-full px-[14px] py-1 font-mono text-[13px] leading-[22px]"
                  classList={{
                    "bg-success-bg text-success": line().startsWith("+"),
                    "bg-danger-bg text-destructive": !line().startsWith("+"),
                  }}
                >
                  {line()}
                </Text>
              )}
            </Each>
          </View>
        )}
      </If>
      <If when={!compact() && patch()}>
        {() => (
          <DiffView
            testID="chat-patch"
            patch={source()}
            layout="unified"
            class="w-full"
            style={{ height: Math.max(4, Math.min(10, source().split("\n").length)) * 24 }}
          />
        )}
      </If>
      <If when={!compact() && !patch()}>
        {() => (
          <Text class="w-full px-3 py-2 font-mono text-[13px] leading-[20px] text-foreground">
            {source()}
          </Text>
        )}
      </If>
    </View>
  );
}

function StepDisclosure(props: { step: Accessor<StepView>; copyLabel: string; copiedLabel: string }) {
  const step = () => props.step();
  return (
    <Collapsible
      open={step().open}
      content={
        <View class="w-full gap-2 pt-2">
          <If when={step().action.trim() !== ""}>
            {() => (
              <Text class="font-mono text-sm leading-[21px] text-foreground">
                {step().action}
              </Text>
            )}
          </If>
          <If when={step().output.trim() !== ""}>
            {() => (
              <Text
                               class="font-mono text-sm leading-[21px]"
                classList={{
                  "text-destructive": step().indicator === "failed",
                  "text-foreground": step().indicator !== "failed",
                }}
              >
                {step().output}
              </Text>
            )}
          </If>
          <If when={step().thinking.trim() !== ""}>
            {() => (
              <Text class="text-sm leading-[21px] text-muted-foreground">
                {step().thinking}
              </Text>
            )}
          </If>
        </View>
      }
    >
      <View
        testID={step().kind === "tool" ? "chat-tool" : "chat-thinking"}
        role="button"
        accessibilityLabel={step().accessible}
        accessibilityState={{ expanded: step().open }}
        onPress={() => {
          if (step().canToggle) void Timeline.toggleStep(step().key);
        }}
        class="min-h-[48px] w-full flex-row items-center gap-2 py-1"
      >
        <Image src={indicatorIcon(step().indicator)} accessible={false} class="size-[18px]" />
        <Text
          class="min-w-0 flex-1 text-base font-medium"
          classList={{
            "text-destructive": step().indicator === "failed" || step().indicator === "awaiting",
            "text-foreground": step().indicator !== "failed" && step().indicator !== "awaiting",
          }}
        >
          {step().title}
        </Text>
        <If when={step().canToggle}>
          {() => (
            <Image
              src={iconData("chevron", MUTED_TONE)}
              accessible={false}
              class="size-4"
              style={{ transform: [{ rotate: step().open ? "90deg" : "0deg" }] }}
            />
          )}
        </If>
      </View>
    </Collapsible>
  );
}

function ProcessDisclosure(props: {
  group: Accessor<ProcessGroupView>;
  copyLabel: string;
  copiedLabel: string;
}) {
  const group = () => props.group();
  return (
    <Collapsible
      open={group().open}
      content={
        <View class="w-full gap-1 border-l border-border pl-3">
          <Each of={group().steps} key={(step) => step.key}>
            {(step) => (
              <StepDisclosure
                step={step}
                copyLabel={props.copyLabel}
                copiedLabel={props.copiedLabel}
              />
            )}
          </Each>
        </View>
      }
    >
      <View
        testID="chat-process"
        role="button"
        accessibilityLabel={group().accessible}
        accessibilityState={{ expanded: group().open }}
        onPress={() => {
          if (group().canToggle) void Timeline.toggleGroup(group().key);
        }}
        class="min-h-[48px] w-full flex-row items-center gap-2 py-1"
      >
        <Image src={indicatorIcon(group().indicator)} accessible={false} class="size-[20px]" />
        <View class="min-w-0 flex-1 gap-0.5">
          <Text
            class="text-base font-medium"
            classList={{
              "text-destructive": group().alert,
              "text-foreground": !group().alert,
            }}
          >
            {group().title}
          </Text>
          <If when={group().detail !== ""}>
            {() => <Text class="text-sm text-muted-foreground">{group().detail}</Text>}
          </If>
        </View>
        <If when={group().canToggle}>
          {() => (
            <Image
              src={iconData("chevron", MUTED_TONE)}
              accessible={false}
              class="size-4"
              style={{ transform: [{ rotate: group().open ? "90deg" : "0deg" }] }}
            />
          )}
        </If>
      </View>
      <If when={!group().open && group().preview.length > 0}>
        {() => (
          <View testID="chat-process-preview" class="w-full border-l border-border pl-3">
            <Each of={group().preview}>
              {(line) => (
                <Text class="line-clamp-1 py-1 text-sm text-muted-foreground">
                  {line()}
                </Text>
              )}
            </Each>
          </View>
        )}
      </If>
    </Collapsible>
  );
}

function UserBubble(props: {
  user: Accessor<UserMessageView>;
  rowKey: () => string;
  copyLabel: string;
  copiedLabel: string;
  copyMessageLabel: string;
}) {
  const user = () => props.user();
  return (
    <View class="w-full flex-col items-end">
      <View
        testID="chat-user-bubble"
        class="max-w-[88%] gap-2 rounded-[20px] bg-accent px-[18px] py-4"
      >
        <Each of={user().attachments} key="index">
          {(file, index) => (
            <AttachmentCardViewRow
              file={file}
              rowKey={props.rowKey}
              index={index()}
            />
          )}
        </Each>
        <If when={user().caption !== ""}>
          {() => (
            <Text class="text-base leading-[23px] text-foreground">
              {user().caption}
            </Text>
          )}
        </If>
      </View>
      <View class="pt-2">
        <CopyButton
          testID="chat-copy-message"
          text={user().copyText}
          label={props.copyMessageLabel}
          copiedLabel={props.copiedLabel}
        />
      </View>
    </View>
  );
}

/** Keyed attachment row: Rust resolves which card to preview on press. */
function AttachmentCardViewRow(props: {
  file: Accessor<AttachmentCardView>;
  rowKey: () => string;
  index: number;
}) {
  const file = () => props.file();
  return (
    <View
      testID="chat-attachment-preview"
      role="button"
      accessibilityLabel={file().label}
      onPress={() => void Timeline.openAttachment(props.rowKey(), props.index)}
      class="w-[224px] max-w-full flex-row items-center gap-2 rounded-[18px] bg-card p-2 active:opacity-70"
    >
      <If when={file().image != null}>
        {() => (
          <Image
            testID="sent-image"
            src={file().image ?? ""}
            class="size-[68px] shrink-0 rounded-[14px] object-cover"
          />
        )}
      </If>
      <If when={file().image == null}>
        {() => (
          <View class="size-12 shrink-0 items-center justify-center rounded-[14px] bg-muted">
            <Image src={iconData("file", ACCENT_TONE)} accessible={false} class="size-[22px]" />
          </View>
        )}
      </If>
      <View class="min-w-0 flex-1 gap-0.5">
        <Text class="truncate text-[15px] font-medium text-foreground">{file().name}</Text>
        <Text class="text-sm text-muted-foreground">{file().size}</Text>
      </View>
      <Image src={iconData("chevron", MUTED_TONE)} accessible={false} class="size-4" />
    </View>
  );
}

function AssistantBody(props: {
  assistant: Accessor<AssistantMessageView>;
  codeLabel: string;
  copyLabel: string;
  copiedLabel: string;
}) {
  const assistant = () => props.assistant();
  return (
    <View testID="chat-assistant" class="w-full">
      <TextView
        markdown={assistant().markdown}
               class="w-full text-base leading-6 text-foreground"
        options={{ streaming: assistant().streaming, math: false, html: false }}
        classes={{
          code: "bg-muted text-foreground",
          codeBlock: "border-0 rounded-none bg-transparent",
          link: "text-accent-ink",
        }}
        codeBlockActions={[{ id: "copy" }]}
        streamingCaret={
          <If when={assistant().streaming}>
            {() => <View class="h-4 w-0.5 bg-accent-line" />}
          </If>
        }
        renderCodeBlock={(code) => (
          <CodePanel
            code={code}
            codeLabel={props.codeLabel}
            copyLabel={props.copyLabel}
            copiedLabel={props.copiedLabel}
          />
        )}
      />
    </View>
  );
}

function NoticeLine(props: { notice: Accessor<NoticeView> }) {
  const notice = () => props.notice();
  return (
    <Text
           class="text-sm leading-5"
      classList={{
        "text-warning": notice().tone === "warning",
        "text-destructive": notice().tone === "error",
        "text-muted-foreground": notice().tone === "info",
      }}
    >
      {notice().text}
    </Text>
  );
}

function TimelineCell(props: {
  view: () => TimelineRowView | undefined;
  index: TimelineIndex | undefined;
}) {
  const row = () => props.view();
  const index = () => props.index;
  return (
    <View
      class="w-full px-5"
      style={{ paddingTop: row()?.top ?? 0, paddingBottom: row()?.bottom ?? 0 }}
    >
      <If when={row()?.heading === true}>
        {() => (
          <View testID="chat-assistant-agent" class="w-full flex-row items-center gap-3 pb-1 pt-5">
            <If when={(index()?.agentMark ?? "") !== ""}>
              {() => (
                <Image
                  src={rawIconData(index()?.agentMark ?? "", INK_TONE)}
                  accessible={false}
                  class="size-[26px]"
                />
              )}
            </If>
            <If when={(index()?.agentMark ?? "") === ""}>
              {() => (
                <Image
                  src={iconData("spark", ACCENT_TONE)}
                  accessible={false}
                  class="size-[26px]"
                />
              )}
            </If>
            <Text class="min-w-0 flex-1 truncate text-base font-semibold text-foreground">
              {index()?.agentName}
            </Text>
          </View>
        )}
      </If>
      <If when={row()?.group != null}>
        {() => (
          <ProcessDisclosure
            group={() => row()!.group!}
            copyLabel={index()?.copyLabel ?? ""}
            copiedLabel={index()?.copiedLabel ?? ""}
          />
        )}
      </If>
      <If when={row()?.step != null}>
        {() => (
          <StepDisclosure
            step={() => row()!.step!}
            copyLabel={index()?.copyLabel ?? ""}
            copiedLabel={index()?.copiedLabel ?? ""}
          />
        )}
      </If>
      <If when={row()?.user != null}>
        {() => (
          <UserBubble
            user={() => row()!.user!}
            rowKey={() => row()?.key ?? ""}
            copyLabel={index()?.copyLabel ?? ""}
            copiedLabel={index()?.copiedLabel ?? ""}
            copyMessageLabel={index()?.copyMessageLabel ?? ""}
          />
        )}
      </If>
      <If when={row()?.assistant != null}>
        {() => (
          <AssistantBody
            assistant={() => row()!.assistant!}
            codeLabel={index()?.codeLabel ?? ""}
            copyLabel={index()?.copyLabel ?? ""}
            copiedLabel={index()?.copiedLabel ?? ""}
          />
        )}
      </If>
      <If when={(row()?.modelSwitch ?? "") !== ""}>
        {() => (
          <View testID="chat-model-switch" class="w-full flex-row items-center gap-3">
            <View class="h-px flex-1 bg-border" />
            <Text class="text-sm text-muted-foreground">{row()?.modelSwitch}</Text>
            <View class="h-px flex-1 bg-border" />
          </View>
        )}
      </If>
      <If when={row()?.notice != null}>
        {() => <NoticeLine notice={() => row()!.notice!} />}
      </If>
      <If when={(row()?.copyReply ?? "") !== ""}>
        {() => (
          <View class="w-full pb-2 pt-3">
            <CopyButton
              testID="chat-copy-reply"
              text={row()?.copyReply ?? ""}
              label={index()?.copyLabel ?? ""}
              copiedLabel={index()?.copiedLabel ?? ""}
            />
          </View>
        )}
      </If>
    </View>
  );
}

function Cell(props: { meta: Accessor<TimelineMeta>; index: TimelineIndex | undefined }) {
  const view = () => rowState(props.meta().key)();
  return <TimelineCell view={view} index={props.index} />;
}

export function TimelineScreen() {
  const current = () => state();
  const rows = () => current()?.rows ?? [];
  return (
    <List<TimelineMeta>
      testID="chat-timeline"
      each={rows()}
      keyExtractor={(item) => item.key}
      estimatedItemSize={104}
      initialScrollAtEnd
      maintainVisibleContentPosition={{ autoscrollToBottomThreshold: 96 }}
      onLoadMoreAtStart={() => void Timeline.loadOlder()}
      header={
        <View class="w-full pt-4">
          <If when={current()?.loadingOlder === true}>
            {() => (
              <View testID="chat-history-loading" class="w-full items-center py-3">
                <Text class="text-sm text-muted-foreground">{current()?.loadingLabel}</Text>
              </View>
            )}
          </If>
          <If when={current()?.pinned === true}>
            {() => (
              <View testID="chat-pinned" class="w-full flex-row items-center gap-2 px-5 min-h-[42px]">
                <Image src={iconData("pin", ACCENT_TONE)} accessible={false} class="size-[18px]" />
                <Text class="text-sm font-medium text-accent-ink">{current()?.pinnedLabel}</Text>
              </View>
            )}
          </If>
        </View>
      }
      footer={
        <If when={current()?.waiting === true}>
          {() => (
            <View testID="chat-turn-waiting" class="w-full px-5 py-3">
              <Text class="text-sm text-muted-foreground">{current()?.waitingLabel}</Text>
            </View>
          )}
        </If>
      }
      empty={
        <View>
          <If when={current()?.loadingConversation === true}>
            {() => (
              <View testID="chat-conversation-loading" class="w-full items-center py-10">
                <Text class="text-sm text-muted-foreground">
                  {current()?.loadingConversationLabel}
                </Text>
              </View>
            )}
          </If>
          <If when={current() && current()?.loadingConversation !== true}>
            {() => (
              <View class="w-full items-center gap-4 px-8 pt-28">
                <If when={(current()?.agentMark ?? "") !== ""}>
                  {() => (
                    <Image
                      src={rawIconData(current()?.agentMark ?? "", INK_TONE)}
                      accessible={false}
                      class="size-12"
                    />
                  )}
                </If>
                <If when={(current()?.agentMark ?? "") === ""}>
                  {() => (
                    <Image
                      src={iconData("spark", ACCENT_TONE)}
                      accessible={false}
                      class="size-12"
                    />
                  )}
                </If>
                <Text role="header" class="text-center text-2xl font-semibold text-foreground">
                  {current()?.emptyTitle}
                </Text>
                <If when={(current()?.emptyHint ?? "") !== ""}>
                  {() => (
                    <Text class="text-center text-base leading-[23px] text-muted-foreground">
                      {current()?.emptyHint}
                    </Text>
                  )}
                </If>
              </View>
            )}
          </If>
        </View>
      }
      class="min-h-0 w-full flex-1"
    >
      {(item) => <Cell meta={item} index={current()} />}
    </List>
  );
}
