import { Image, Scroll, Text, View, type Accessor, type JSX } from "nsh";
import { ContextMenu, Input, MenuItem, MenuSeparator } from "nsh/base";
import {
  Home,
  HomeEmptyIllustration,
  type EmptyStateView,
  type HomeState,
  type SessionRowView,
  type WorkspaceGroupView,
} from "peno-mobile/native";
import { live } from "../../lib/live";
import { UsageCarousel, UsageDetailSheet } from "./UsageScreen";
import { WorkspaceSettingsSheet } from "./WorkspaceSettingsSheet";
import {
  ACCENT_TONE,
  BUTTON_TONE,
  DANGER_TONE,
  INK_TONE,
  IVORY_TONE,
  MUTED_TONE,
  iconData,
  rawIconData,
} from "../../lib/icons";

const state = live<HomeState>(() => Home.state());

type Current = Accessor<HomeState>;
type Group = Accessor<WorkspaceGroupView>;
type Row = Accessor<SessionRowView>;
type Empty = Accessor<EmptyStateView>;

const SHEET = "bg-card rounded-t-[22px] px-4 pb-[calc(env(safe-area-inset-bottom)+16px)] pt-2";
const MENU_ITEM = "min-h-[64px] w-full flex-row items-center gap-[18px] rounded-[14px] px-4";

function MenuRow(props: {
  testID: string;
  label: string;
  icon: string;
  destructive?: boolean;
  disabled?: boolean;
  onSelect: () => void;
}) {
  return (
    <MenuItem
      testID={props.testID}
      destructive={props.destructive}
      disabled={props.disabled}
      class={MENU_ITEM}
      onSelect={props.onSelect}
    >
      <Image
        src={rawIconData(props.icon, props.destructive ? DANGER_TONE : INK_TONE)}
        class="size-[21px] shrink-0"
        accessible={false}
      />
      <Text
        class={`min-w-0 flex-1 text-base font-medium ${
          props.destructive ? "text-destructive" : "text-foreground"
        }`}
      >
        {props.label}
      </Text>
    </MenuItem>
  );
}

function EmptyState(props: { empty: Empty; workspace?: () => number }) {
  const empty = () => props.empty();
  if (empty().kind === "compact-sessions") {
    return (
      <View
        testID={`workspace-empty-${props.workspace?.() ?? 0}`}
        class="w-full items-center justify-center py-6"
        accessible={true}
        accessibilityLabel={empty().title}
      >
        <Image src={iconData("chat", MUTED_TONE)} class="size-8" accessible={false} />
      </View>
    );
  }
  return (
    <View class="w-full items-center gap-6 px-6 pt-8 pb-4">
      <If when={empty().kind !== "loading"}>
        {() => <HomeEmptyIllustration kind={empty().kind} />}
      </If>
      <View class="w-full items-center gap-3">
        <Text role="header" class="max-w-[340px] text-center text-xl font-semibold text-foreground">
          {empty().title}
        </Text>
        <If when={empty().hint.length > 0}>
          {() => (
            <Text class="max-w-[340px] text-center text-base text-muted-foreground">
              {empty().hint}
            </Text>
          )}
        </If>
      </View>
      <If when={empty().showAction}>
        {() => (
          <View
            testID={empty().actionId}
            role="button"
            accessibilityLabel={empty().actionLabel}
            class="min-h-[52px] w-full max-w-[340px] flex-row items-center justify-center gap-2 rounded-2xl bg-primary px-4 py-2"
            onPress={() => {
              if (empty().actionId === "new-empty") Home.createDefaultSession();
              else if (empty().actionId === "clear-search") Home.cancelSearch();
              else if (empty().actionId === "empty-desktops") Home.openDevices();
            }}
          >
            <Image
              src={iconData(
                empty().actionId === "empty-desktops"
                  ? "monitor"
                  : empty().actionId === "clear-search"
                    ? "search"
                    : "plus",
                BUTTON_TONE,
              )}
              class="size-5"
              accessible={false}
            />
            <Text class="min-w-0 shrink text-base font-semibold text-center text-primary-foreground">
              {empty().actionLabel}
            </Text>
          </View>
        )}
      </If>
    </View>
  );
}

function SessionRow(props: { workspace: number; row: Row; labels: HomeState["labels"] }) {
  const row = () => props.row();
  return (
    <ContextMenu
      presentation="sheet"
      grabber={true}
      popupClass={SHEET}
      backdropClass="bg-viewer/55"
      trigger={
        <View
          testID={`chat-open-${row().id}`}
          role="button"
          accessibilityLabel={row().accessibilityLabel}
          accessibilityHint={row().longPressHint}
          class="w-full py-3"
          style={{ minHeight: 75 }}
          onPress={() => Home.openConversation(props.workspace, row().id)}
        >
          <View class="w-full flex-row items-center gap-[14px] pl-[50px] pr-[18px]">
            <View
              testID="chat-agent-icon"
              class="size-10 shrink-0 items-center justify-center rounded-[11px] bg-side"
              accessibilityElementsHidden={true}
            >
              <If when={row().agentIcon.length > 0}>
                {() => (
                  <Image
                    testID="chat-agent-svg"
                    src={rawIconData(row().agentIcon, INK_TONE)}
                    class="size-[22px]"
                    accessible={false}
                  />
                )}
              </If>
              <If when={row().agentIcon.length === 0}>
                {() => (
                  <Text class="text-base font-semibold text-foreground">{row().monogram}</Text>
                )}
              </If>
            </View>
            <View class="min-w-0 flex-1 gap-1">
              <View class="w-full flex-row items-center gap-2">
                <Text class="min-w-0 flex-1 truncate text-base font-medium text-foreground">
                  {row().title}
                </Text>
                <If when={row().age.length > 0}>
                  {() => <Text class="shrink-0 text-[13px] text-subtle">{row().age}</Text>}
                </If>
              </View>
              <View
                class="w-full flex-row items-center gap-2"
                classList={{ "flex-col items-start gap-1": row().stacked }}
              >
                <If when={row().statusLabel.length > 0 || row().pinned}>
                  {() => (
                    <View
                      class="flex-row flex-wrap items-center gap-2"
                      classList={{ "flex-col items-start gap-1": row().stacked }}
                    >
                      <If when={row().statusLabel.length > 0}>
                        {() => (
                          <View class="flex-row items-center gap-1">
                            <View
                              testID="chat-status-dot"
                              class="items-center justify-center"
                              accessibilityElementsHidden={true}
                            >
                              <Image
                                src={rawIconData(row().statusIcon, ACCENT_TONE)}
                                class="size-4"
                                accessible={false}
                              />
                            </View>
                            <Text class="text-[13px] font-medium text-accent-ink">
                              {row().statusLabel}
                            </Text>
                          </View>
                        )}
                      </If>
                      <If when={row().pinned}>
                        {() => (
                          <View testID="chat-pin-indicator" class="flex-row items-center gap-1">
                            <View
                              testID="chat-pin-mark"
                              class="items-center justify-center"
                              accessibilityElementsHidden={true}
                            >
                              <Image
                                src={iconData("pin", ACCENT_TONE)}
                                class="size-4"
                                accessible={false}
                              />
                            </View>
                            <Text class="text-[13px] font-medium text-accent-ink">
                              {row().pinnedLabel}
                            </Text>
                          </View>
                        )}
                      </If>
                    </View>
                  )}
                </If>
                <Text
                  testID="chat-last-message"
                  class="min-w-0 truncate text-sm text-muted-foreground"
                  classList={{ "flex-1": !row().stacked, "w-full": row().stacked }}
                >
                  {row().preview}
                </Text>
              </View>
            </View>
          </View>
        </View>
      }
    >
      <View class="w-full gap-1">
        <Text role="header" class="px-4 py-2 text-base font-semibold text-foreground">
          {props.labels.sessionMenuTitle}
        </Text>
        <MenuRow
          testID="chat-session-rename"
          label={props.labels.sessionRename}
          icon="<path d='M12 20h9'/><path d='M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z'/>"
          disabled={props.labels.pendingActions}
          onSelect={() => Home.sessionAction(row().id, "rename")}
        />
        <MenuRow
          testID="chat-session-pin"
          label={row().pinned ? props.labels.sessionUnpin : props.labels.sessionPin}
          icon="<path d='M6 3h12M8 3v7l-4 5h16l-4-5V3M12 15v7'/>"
          disabled={props.labels.pendingActions}
          onSelect={() => Home.sessionAction(row().id, "pin")}
        />
        <MenuRow
          testID="chat-session-archive"
          label={props.labels.sessionArchive}
          icon="<path d='M3 3h18v5H3zM5 8v13h14V8M10 12h4'/>"
          disabled={props.labels.pendingActions}
          onSelect={() => Home.sessionAction(row().id, "archive")}
        />
        <MenuSeparator class="my-1 h-px w-full bg-border" />
        <MenuRow
          testID="chat-session-delete"
          label={props.labels.sessionDelete}
          icon="<path d='M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7'/>"
          destructive={true}
          disabled={props.labels.pendingActions}
          onSelect={() => Home.sessionAction(row().id, "delete")}
        />
      </View>
    </ContextMenu>
  );
}

function WorkspaceGroup(props: { group: Group; labels: HomeState["labels"] }) {
  const group = () => props.group();
  const toggle = () => {
    if (group().searchGroupId) Home.toggleSearchFold(group().id);
    else Home.toggleWorkspace(group().id);
  };
  const leadingIcon = () =>
    group().iconImage
      ? group().iconImage
      : group().iconMarkup
        ? rawIconData(group().iconMarkup, MUTED_TONE)
        : iconData(group().expanded ? "folderOpen" : "folder", MUTED_TONE);
  return (
    <View
      testID={group().searchGroupId || undefined}
      classList={{ "pb-4": group().expanded }}
    >
      <ContextMenu
        presentation="sheet"
        grabber={true}
        popupClass={SHEET}
        backdropClass="bg-viewer/55"
        trigger={
          <View class="w-full">
            <View
              testID={`workspace-${group().id}`}
              role="button"
              accessibilityLabel={group().accessibilityLabel}
              accessibilityHint={group().accessibilityHint}
              accessibilityState={{ expanded: group().expanded, selected: group().selected }}
              class="w-full py-3"
              style={{ minHeight: 56 }}
              onPress={toggle}
            >
              <View class="w-full flex-row items-center gap-3 px-[18px]">
                <Image src={leadingIcon()} class="size-5 shrink-0" accessible={false} />
                <View class="min-w-0 flex-1">
                  <Text class="truncate text-[17px] font-semibold text-foreground">
                    {group().name}
                  </Text>
                </View>
                <View
                  class="shrink-0"
                  accessibilityElementsHidden={true}
                  style={{ transform: [{ rotate: group().expanded ? "90deg" : "0deg" }] }}
                >
                  <Image src={iconData("chevron", MUTED_TONE)} class="size-[18px]" accessible={false} />
                </View>
              </View>
            </View>
          </View>
        }
      >
        <View class="w-full gap-1">
          <Text role="header" class="px-4 py-2 text-base font-semibold text-foreground">
            {props.labels.workspaceMenuTitle}
          </Text>
          <MenuRow
            testID={`workspace-new-session-${group().id}`}
            label={props.labels.workspaceNewSession}
            icon="<path d='M12 5v14M5 12h14'/>"
            disabled={!group().canCreate || group().pending}
            onSelect={() => Home.newSessionInWorkspace(group().id)}
          />
          <If when={group().canManage}>
            {() => (
              <>
                <MenuRow
                  testID={`workspace-settings-${group().id}`}
                  label={props.labels.workspaceSettings}
                  icon="<path d='m9.5 3 .7-1h3.6l.7 2 2 .9 2-.7 2.2 2.3-.6 2 1 2 1 .4v3.2l-1.8.7-.9 2 .5 2-2.4 2-2-.7-2 .9-.5 1H10l-.7-1.7-2-.9-2 .5-2.1-2.3.6-2-.9-2-1-.5V10l1.9-.8.9-1.9-.5-2 2.4-2 2 .6Z M15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0'/>"
                  disabled={group().pending}
                  onSelect={() => Home.openWorkspaceSettings(group().id)}
                />
                <MenuSeparator class="my-1 h-px w-full bg-border" />
                <MenuRow
                  testID={`workspace-remove-${group().id}`}
                  label={props.labels.workspaceRemove}
                  icon="<path d='M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7'/>"
                  destructive={true}
                  disabled={group().pending}
                  onSelect={() => Home.confirmRemoveWorkspace(group().id)}
                />
              </>
            )}
          </If>
        </View>
      </ContextMenu>
      <If when={group().noAgentWarning.length > 0}>
        {() => (
          <Text class="px-1 py-2 text-sm text-muted-foreground">{group().noAgentWarning}</Text>
        )}
      </If>
      <If when={group().expanded}>
        {() => (
          <View class="w-full">
            <If when={group().sessions.length > 0}>
              {() => (
                <View class="w-full">
                  <Each of={group().sessions} key={(item) => item.id}>
                    {(item) => (
                      <>
                        <SessionRow
                          workspace={group().id}
                          row={item}
                          labels={props.labels}
                        />
                        <View class="w-full pl-[50px] pr-[18px]">
                          <View
                            testID="chat-session-divider"
                            class="ml-[54px] h-px bg-border"
                            accessibilityElementsHidden={true}
                          />
                        </View>
                      </>
                    )}
                  </Each>
                </View>
              )}
            </If>
            <If when={group().empty}>
              {(empty) => <EmptyState empty={empty} workspace={() => group().id} />}
            </If>
          </View>
        )}
      </If>
      <If when={!group().expanded}>
        {() => <View class="mx-[18px] h-px bg-border" accessibilityElementsHidden={true} />}
      </If>
    </View>
  );
}

function Directory(props: { current: Current }) {
  const current = props.current;
  const labels = () => current()?.labels;
  return (
    <View class="w-full flex-1">
      <If when={current()?.offline}>
        {() => (
          <View testID="chat-offline-banner" class="w-full flex-row items-center gap-2 bg-side px-[18px] py-2">
            <Text class="min-w-0 flex-1 text-sm text-foreground">
              {labels()?.offlineBanner}
            </Text>
          </View>
        )}
      </If>
      <View
        testID="sessions-toolbar"
        class="w-full min-h-[56px] shrink-0 flex-row items-center gap-1 pl-[18px] pr-4"
      >
        <View class="min-w-0 flex-1 justify-center">
          <If when={current()?.searching}>
            {() => (
              <View
                testID="chat-search-bar"
                class="h-11 w-full flex-row items-center gap-2 rounded-[9px] border border-input bg-card pl-3 pr-1"
              >
                <Image src={iconData("search", MUTED_TONE)} class="size-[18px]" accessible={false} />
                <Input
                  testID="chat-search"
                  role="search"
                  autoFocus={true}
                  autoCapitalize="none"
                  autoCorrect={false}
                  returnKeyType="search"
                  accessibilityLabel={labels()?.search}
                  placeholder={labels()?.search}
                  value={current()?.query ?? ""}
                  onChange={({ value }) => Home.setQuery(value)}
                  class="min-h-11 min-w-0 flex-1 text-base text-foreground"
                />
                <If when={(current()?.query.length ?? 0) > 0}>
                  {() => (
                    <View
                      testID="chat-search-clear"
                      role="button"
                      accessibilityLabel={labels()?.clearSearch}
                      class="size-11 shrink-0 items-center justify-center rounded-lg"
                      onPress={() => Home.setQuery("")}
                    >
                      <Image src={iconData("close", MUTED_TONE)} class="size-[18px]" accessible={false} />
                    </View>
                  )}
                </If>
              </View>
            )}
          </If>
          <If when={current() && !current()?.searching}>
            {() => (
              <View class="items-start">
                <If when={current()?.hasDevices}>
                  {() => (
                    <Text
                      testID="chat-devices"
                      role="button"
                      accessibilityLabel={labels()?.statusTitle}
                      class="text-[28px] font-semibold text-foreground"
                      maxFontSizeMultiplier={1.3}
                      onPress={() => Home.openDevices()}
                    >
                      {labels()?.toolbarTitle}
                    </Text>
                  )}
                </If>
                <If when={!current()?.hasDevices}>
                  {() => (
                    <Text
                      testID="sessions-heading"
                      role="header"
                      class="text-[28px] font-semibold text-foreground"
                      maxFontSizeMultiplier={1.3}
                    >
                      {labels()?.toolbarTitle}
                    </Text>
                  )}
                </If>
              </View>
            )}
          </If>
        </View>
        <If when={current()?.searching}>
          {() => (
            <View
              testID="chat-search-cancel"
              role="button"
              class="rounded-xl px-2 py-2"
              onPress={() => Home.cancelSearch()}
            >
              <Text class="text-base text-accent-ink">{labels()?.cancel}</Text>
            </View>
          )}
        </If>
        <If when={current() && !current()?.searching}>
          {() => (
            <>
              <View
                testID="chat-search-open"
                role="button"
                accessibilityLabel={labels()?.search}
                class="size-12 items-center justify-center rounded-full"
                onPress={() => Home.beginSearch()}
              >
                <Image src={iconData("search", INK_TONE)} class="size-[22px]" accessible={false} />
              </View>
              <View
                testID="chat-new"
                role="button"
                accessibilityLabel={labels()?.newSession}
                class="size-12 items-center justify-center rounded-full"
                classList={{ "opacity-50": !current()?.canCreate }}
                onPress={() => Home.createDefaultSession()}
              >
                <View class="size-[42px] items-center justify-center rounded-full bg-primary">
                  <Image src={iconData("plus", BUTTON_TONE)} class="size-[22px]" accessible={false} />
                </View>
              </View>
            </>
          )}
        </If>
      </View>
      <Scroll
        testID="chat-sessions"
        class="w-full flex-1"
        keyboardDismissMode="on-drag"
      >
        <View class="w-full pt-4 pb-[calc(env(safe-area-inset-bottom)+16px)]">
          <View class="w-full px-[18px]">
            <View
              testID="chat-online-status"
              role="button"
              accessibilityLabel={labels()?.statusAccessibility}
              class="min-h-[82px] w-full flex-row items-center gap-[17px] rounded-[20px] bg-hero-dark py-4 pl-[18px] pr-5"
              onPress={() => Home.openDevices()}
            >
              <Image src={iconData("monitor", IVORY_TONE)} class="size-[26px] shrink-0" accessible={false} />
              <View class="min-w-0 flex-1 gap-2">
                <Text class="truncate text-[17px] font-semibold text-ivory">
                  {labels()?.statusTitle}
                </Text>
                <View class="flex-row items-center gap-[9px]">
                  <View class="size-2 shrink-0 rounded-full bg-brand" accessibilityElementsHidden={true} />
                  <Text class="min-w-0 flex-1 text-[13px] font-medium text-fog">
                    {labels()?.statusConnection}
                  </Text>
                </View>
              </View>
              <Image src={iconData("chevron", IVORY_TONE)} class="size-[19px]" accessible={false} />
            </View>
          </View>
          <If when={current()?.showUsageCarousel}>
            {() => (
              <View class="w-full px-[18px]">
                <UsageCarousel />
              </View>
            )}
          </If>
          <View class="w-full pt-2">
            <If when={current()?.searching && (current()?.groups.length ?? 0) > 0}>
              {() => (
                <Text class="px-[18px] pt-2 text-xs text-muted-foreground">
                  {labels()?.searchSummary}
                </Text>
              )}
            </If>
            <View testID={labels()?.directoryKind ?? "chat-folders"} class="w-full">
              <If when={(current()?.groups.length ?? 0) > 0}>
                {() => (
                  <Each of={current()?.groups ?? []} key={(group) => group.id}>
                    {(group) => <WorkspaceGroup group={group} labels={labels()!} />}
                  </Each>
                )}
              </If>
              <If when={(current()?.groups.length ?? 0) === 0}>
                {() => (
                  <If when={current()?.emptyDirectory}>
                    {(empty) => <EmptyState empty={empty} />}
                  </If>
                )}
              </If>
            </View>
          </View>
        </View>
      </Scroll>
      <If when={current()?.labels.error.length}>
        {() => (
          <View class="w-full px-5 pb-[calc(env(safe-area-inset-bottom)+8px)]">
            <View class="w-full rounded-xl border border-destructive/20 bg-danger-bg px-3 py-2 my-1">
              <Text testID="chat-error" class="text-[13.5px] leading-[19px] text-destructive">
                {labels()?.error}
              </Text>
            </View>
          </View>
        )}
      </If>
      <UsageDetailSheet />
      <If when={current()?.showWorkspaceSettings}>
        {() => <WorkspaceSettingsSheet />}
      </If>
    </View>
  );
}

/** The Home sessions directory, over the Rust Home bridge. */
export function HomeScreen(): JSX.Element {
  const current = () => state();
  return (
    <View class="w-full flex-1 items-center bg-background pt-[env(safe-area-inset-top)] pl-[env(safe-area-inset-left)] pr-[env(safe-area-inset-right)]">
      <View class="max-w-[620px] w-full flex-1 pb-[calc(env(keyboard-inset-height)+16px)]">
        <If when={current()?.showDirectory}>
          {() => <Directory current={current as Current} />}
        </If>
      </View>
    </View>
  );
}
