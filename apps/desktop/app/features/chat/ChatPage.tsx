import { Image, Text, View } from "nsh";
import { titleBar } from "nsh/desktop";
import { Chat, type ChatHeader } from "peno/native";
import { tr } from "../../lib/i18n";
import { live } from "../../lib/live";
import { Button as BaseButton, Menu, MenuItem, Tooltip } from "nsh/base";
import { Button, Icon, icons } from "../../ui";
import { Composer } from "../composer/Composer";
import { Timeline } from "./Timeline";

const header = live<ChatHeader>(() => Chat.state());

export function svgSource(markup: string): string {
  return markup ? `data:image/svg+xml;utf8,${encodeURIComponent(markup)}` : "";
}

function SessionMenu() {
  return (
    <Menu
      placement="bottom"
      align="end"
      offset={6}
      popupClass="w-[246px] rounded-2xl border border-border/60 bg-card p-2 shadow-md"
      trigger={
        <BaseButton
          testID="header-session-more"
          accessibilityLabel={tr("Session actions", "会话操作")}
          class="size-7 items-center justify-center rounded-md hover:bg-foreground/6"
        >
          <Icon svg={icons.more} size={18} tone="muted-foreground" />
        </BaseButton>
      }
    >
      <MenuItem
        testID="header-session-rename"
        class="h-[38px] w-full flex-row items-center gap-3 rounded-lg px-3 text-sm text-foreground hover:bg-accent focus-visible:bg-accent"
        onSelect={() => Chat.renameSession()}
      >
        <View class="flex-row items-center gap-3">
          <Icon svg={icons.pencil} size={17} tone="muted-foreground" />
          <Text>{tr("Rename session…", "重命名会话…")}</Text>
        </View>
      </MenuItem>
      <MenuItem
        testID="header-session-copy-id"
        disabled={!header()?.copyIdEnabled}
        class="h-[38px] w-full flex-row items-center gap-3 rounded-lg px-3 text-sm text-foreground hover:bg-accent focus-visible:bg-accent disabled:opacity-50"
        onSelect={() => Chat.copySessionId()}
      >
        <View class="flex-row items-center gap-3">
          <Icon svg={icons.copy} size={17} tone="muted-foreground" />
          <Text>{tr("Copy session ID", "复制会话 ID")}</Text>
        </View>
      </MenuItem>
    </Menu>
  );
}

function SessionHeader(props: { state: ChatHeader }) {
  const state = () => props.state;
  return (
    <View
      testID="session-header"
      class="min-h-[66px] w-full shrink-0 flex-row items-center gap-3 border-b border-border pl-6"
      style={{ paddingRight: 20 + titleBar().right }}
    >
      <View class="min-w-0 flex-1 flex-row items-center gap-2">
        <Image
          src={svgSource(state().workspaceIcon)}
          accessible={false}
          class="size-[18px] shrink-0 text-muted-foreground"
        />
        <Text class="max-w-[35%] shrink truncate text-sm font-medium text-muted-foreground">
          {state().workspace}
        </Text>
        <Icon svg={icons.chevronRight} size={14} tone="muted-foreground" />
        <Text
          testID="session-header-title"
          role="header"
          accessibilityLevel={1}
          class="min-w-0 shrink flex-1 truncate text-[15px] font-medium text-foreground"
        >
          {state().title}
        </Text>
      </View>
      <View testID="session-status" class="shrink-0 flex-row items-center gap-2">
        <Image src={svgSource(state().statusIcon)} accessible={false} class="size-4 shrink-0" />
        <Text role="status" accessibilityLiveRegion="polite" class="text-[13px] font-medium text-muted-foreground">
          {state().statusLabel}
        </Text>
      </View>
      <View class="mx-1 h-[18px] w-px bg-border" />
      <SessionMenu />
    </View>
  );
}

function WorkspaceWelcome(props: { state: ChatHeader }) {
  const state = () => props.state;
  return (
    <View
      testID="workspace-welcome"
      class="flex-1 items-center justify-center px-8 pb-8"
    >
      <Image
        src={svgSource(state().folderArtwork)}
        accessible={false}
        class="max-w-full w-[332px]"
      />
      <Text role="header" accessibilityLevel={1} class="mt-6 text-[32px] font-semibold text-foreground">
        {tr("Open a workspace", "打开工作区")}
      </Text>
      <Text class="mt-4 max-w-[460px] text-center text-base text-muted-foreground">
        {tr(
          "Choose a project folder to start a session with a local agent.",
          "选择项目文件夹，与本地智能体开始会话。",
        )}
      </Text>
      <View class="mt-8 flex-row items-center gap-3">
        <Button
          testID="welcome-open-folder"
          accessibilityLabel={tr("Open a workspace folder", "打开工作区文件夹")}
          icon={icons.folderPlus}
          onPress={() => Chat.openFolder()}
        >
          {tr("Open folder…", "打开文件夹…")}
        </Button>
        <If when={state().hasWorkspace}>
          <Button variant="outline" onPress={() => Chat.newSession()}>
            {tr("New Session", "新建会话")}
          </Button>
        </If>
      </View>
      <Text class="mt-8 text-center text-sm text-muted-foreground">
        {tr("Or drop a folder anywhere in this window.", "也可以将文件夹拖到窗口中的任意位置。")}
      </Text>
    </View>
  );
}

function RestoringHistory() {
  return (
    <View testID="history-loading" role="status" accessibilityLiveRegion="polite" class="flex-1 items-center justify-center gap-4">
      <Icon svg={icons.signal} size={32} tone="foreground" />
      <Text class="text-base font-medium text-muted-foreground">
        {tr("Loading conversation…", "正在加载会话…")}
      </Text>
      <View class="mt-6 w-[76%] max-w-[576px] gap-4" accessibilityElementsHidden>
        <View class="h-[10px] w-[77%] rounded-full bg-muted" />
        <View class="h-[10px] w-full rounded-full bg-muted" />
        <View class="h-[10px] w-[57%] rounded-full bg-muted" />
      </View>
    </View>
  );
}

function DraftIntro(props: { state: ChatHeader }) {
  return (
    <View testID="new-session-intro" class="min-h-0 w-full shrink items-center justify-end pb-8">
      <Text role="header" accessibilityLevel={1} class="text-center text-[30px] font-semibold text-foreground">
        {tr("What should we work on?", "今天想做什么？")}
      </Text>
      <Text class="mt-3 max-w-full truncate text-center font-mono text-sm text-muted-foreground">
        {props.state.draftSubtitle}
      </Text>
    </View>
  );
}

export function ChatPage() {
  const state = () => header();
  return (
    <View class="w-full min-w-0 flex-1 flex-col">
      <If when={state()?.active ? state() : undefined}>
        {(active) => <SessionHeader state={active()} />}
      </If>
      <If when={state()?.active ? undefined : state()}>
        {(notActive) => <WorkspaceWelcome state={notActive()} />}
      </If>
      <If when={state()?.active}>
        <View class="w-full min-h-0 flex-1 flex-col items-center justify-center">
          <If when={state()?.restoring}>
            <RestoringHistory />
          </If>
          <If when={!state()?.restoring && state()?.emptyDraft}>
            <DraftIntro state={state() ?? emptyHeader} />
          </If>
          <If when={!state()?.restoring && !state()?.emptyDraft}>
            <Timeline />
          </If>
          <View class="w-[92%] max-w-[792px] shrink-0 self-center">
            <Composer />
          </View>
          <If when={state()?.hint}>
            <Text
              testID="new-session-hint"
              class="mb-12 mt-4 text-center text-sm text-muted-foreground max-[599px]:hidden"
            >
              {tr("Type / for commands or @ to include a file.", "输入 / 查看命令，输入 @ 引用文件。")}
            </Text>
          </If>
        </View>
      </If>
    </View>
  );
}

const emptyHeader: ChatHeader = {
  active: false,
  workspace: "",
  workspaceIcon: "",
  title: "",
  status: "",
  statusLabel: "",
  statusIcon: "",
  statusTone: "muted",
  interrupted: false,
  readOnly: false,
  copyIdEnabled: false,
  restoring: false,
  emptyDraft: false,
  draftSubtitle: "",
  pending: false,
  pendingLabel: "",
  hint: false,
  hasWorkspace: false,
  folderArtwork: "",
  emptyHeading: "",
  emptyBody: "",
};
