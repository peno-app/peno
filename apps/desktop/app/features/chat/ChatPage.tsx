import { t } from "nsh/i18n";
import { Image, Text, View } from "nsh";
import { titleBar } from "nsh/desktop";
import { Chat, type ChatHeader } from "peno/native";
import { live } from "../../lib/live";
import { Button as BaseButton, Menu, MenuItem, Tooltip } from "nsh/base";
import { Button, Icon, icons } from "../../ui";
import { Composer } from "../composer/Composer";
import { Timeline } from "./Timeline";

const header = live<ChatHeader>(() => Chat.state());

/** Accepts either a Lucide `data:` URI or inline SVG markup (artwork/provider marks). */
export function svgSource(markup: string): string {
  if (!markup) return "";
  return markup.startsWith("data:image/svg+xml")
    ? markup
    : `data:image/svg+xml;utf8,${encodeURIComponent(markup)}`;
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
          accessibilityLabel={t("session_actions_5c87b5")}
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
          <Text>{t("rename_session_c3cfde")}</Text>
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
          <Text>{t("copy_session_id_05ef0b")}</Text>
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
        <Icon icon={state().workspaceIcon} size={18} tone="muted-foreground" />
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
        <Icon icon={state().statusIcon} size={16} />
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
        {t("open_a_workspace_bc3977")}
      </Text>
      <Text class="mt-4 max-w-[460px] text-center text-base text-muted-foreground">
        {t("choose_a_project_folder_to_start_a_session_with__41dafd")}
      </Text>
      <View class="mt-8 flex-row items-center gap-3">
        <Button
          testID="welcome-open-folder"
          accessibilityLabel={t("open_a_workspace_folder_c46376")}
          icon={icons.folderPlus}
          onPress={() => Chat.openFolder()}
        >
          {t("open_folder_0e6db5")}
        </Button>
        <If when={state().hasWorkspace}>
          <Button variant="outline" onPress={() => Chat.newSession()}>
            {t("new_session_6b146e")}
          </Button>
        </If>
      </View>
      <Text class="mt-8 text-center text-sm text-muted-foreground">
        {t("or_drop_a_folder_anywhere_in_this_window_cdeb2c")}
      </Text>
    </View>
  );
}

function RestoringHistory() {
  return (
    <View testID="history-loading" role="status" accessibilityLiveRegion="polite" class="flex-1 items-center justify-center gap-4">
      <Icon svg={icons.signal} size={32} tone="foreground" />
      <Text class="text-base font-medium text-muted-foreground">
        {t("loading_conversation_5c0f41")}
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
        {t("what_should_we_work_on_9cc102")}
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
              {t("type_for_commands_or_to_include_a_file_42d6d6")}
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
