import { computed, effect, Image, linkedSignal, Scroll, signal, Text, View } from "nsh";
import { Button as BaseButton, ContextMenu, Menu } from "nsh/base";
import { Sidebar, type SessionEntryRow, type TreeState, type WorkspaceEntry } from "peno/native";
import { tr } from "../../lib/i18n";
import { live } from "../../lib/live";
import { share } from "../../lib/share";
import { Button, Icon, IconButton, icons } from "../../ui";
import { DropPreview } from "../overlays/FolderDrop";
import { MENU, SessionMenuItems, WorkspaceMenuItems } from "./menus";
import { resultCount, Row, SearchEmpty, SectionHeader } from "./parts";

const pushed = live<TreeState>(() => Sidebar.tree());
// Unchanged rows keep their identity, so one session's change updates one row.
const tree = computed<TreeState | undefined>((previous) => {
  const next = pushed();
  return next && share(previous, next);
});

const iconSources = computed(() =>
  Object.fromEntries(
    (tree()?.icons ?? []).map((entry) => [entry.id, `data:image/svg+xml;utf8,${encodeURIComponent(entry.icon)}`]),
  ),
);
const iconSource = (agent: string) => iconSources()[agent] ?? "";

function MoreTrigger(props: { testID: string; label: string; size: number; open: boolean; onPress: () => void }) {
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={props.label}
      expanded={props.open}
      onPress={props.onPress}
      class={`items-center justify-center rounded-md hover:bg-sidebar-foreground/8 focus-visible:outline-2 focus-visible:outline-ring ${
        props.size === 24 ? "size-6" : "size-7"
      } ${props.open ? "bg-sidebar-accent" : ""}`}
    >
      <Icon svg={icons.more} size={props.size === 24 ? 13 : 15} tone="muted-foreground" />
    </BaseButton>
  );
}

function Session(props: { workspace: number; session: SessionEntryRow }) {
  const menu = signal(false);
  const context = signal(false);
  const session = () => props.session;
  const strong = () => session().selected;
  const busy = () => session().waiting || session().running;
  // A finished title request closes the menu it was started from.
  let pending = false;
  effect(() => {
    const next = session().titlePending;
    if (pending && !next) {
      menu.set(false);
      context.set(false);
    }
    pending = next;
  });
  return (
    <ContextMenu
      open={context()}
      closeOnPressOutside={false}
      onOpenChange={(event) => context.set(event.open)}
      onCancel={() => context.set(false)}
      popupClass={`w-[246px] ${MENU}`}
      trigger={
        <View class="group my-0.5 w-full flex-row items-center">
          <Row
            testID={`session-row-${session().id}`}
            label={session().label}
            selected={session().selected}
            highlighted={session().attention}
            onPress={() => Sidebar.selectSession(props.workspace, session().id)}
          >
            <Image src={iconSource(session().agent)} accessible={false} class={`size-4 shrink-0 ${strong() ? "" : "opacity-70"}`} />
            <If when={session().automated}>
              <Icon svg={icons.time} size={12} tone="muted-foreground" />
            </If>
            <Text class={`truncate min-w-0 flex-1 text-[13px] ${strong() ? "font-medium text-sidebar-foreground" : "text-muted-foreground"}`}>
              {session().title}
            </Text>
            <If when={busy()}>
              <Icon svg={session().waiting ? icons.shield : icons.signal} tone={session().waiting ? "warning" : "accent-ink"} />
            </If>
            <View class="h-6 min-w-6 shrink-0 items-end justify-center">
              <If when={!session().selected && !busy()}>
                <Text class={`text-xs text-muted-foreground group-hover:opacity-0 ${menu() ? "opacity-0" : ""}`}>{session().updated}</Text>
              </If>
            </View>
          </Row>
          <View class={`absolute right-2.5 group-hover:opacity-100 group-focus-within:opacity-100 ${session().selected || menu() ? "opacity-100" : "opacity-0"}`}>
            <Menu
              open={menu()}
              onOpenChange={(event) => menu.set(event.open)}
              placement="bottom"
              align="end"
              offset={4}
              popupClass={`w-[246px] ${MENU}`}
              trigger={
                <MoreTrigger
                  testID={`session-more-${session().id}`}
                  label={`${tr("Session actions for", "会话操作：")} ${session().title}`}
                  size={24}
                  open={menu()}
                  onPress={() => {}}
                />
              }
            >
              <SessionMenuItems workspace={props.workspace} session={session()} />
            </Menu>
          </View>
        </View>
      }
    >
      <SessionMenuItems workspace={props.workspace} session={session()} />
    </ContextMenu>
  );
}

function Workspace(props: { workspace: WorkspaceEntry; searching: boolean }) {
  const menu = signal(false);
  const context = signal(false);
  // Matches show even in folded folders; searching never saves a fold.
  const searchFold = linkedSignal(() => {
    // A new search starts folded open.
    void props.searching;
    return false;
  });
  const workspace = () => props.workspace;
  const collapsed = () => (props.searching ? searchFold() : workspace().collapsed);
  const toggle = () => {
    if (props.searching) searchFold.set(!searchFold());
    else Sidebar.setCollapsed(workspace().id, !workspace().collapsed);
  };
  const attention = () => workspace().attention;
  const running = () => workspace().running;
  return (
    <ContextMenu
      open={context()}
      closeOnPressOutside={false}
      onOpenChange={(event) => context.set(event.open)}
      onCancel={() => context.set(false)}
      popupClass={`w-[238px] ${MENU}`}
      trigger={
        <View class="w-full flex-col py-px">
          <View class="w-full px-2.5">
            <View class="w-full flex-row items-center gap-0.5 rounded-lg hover:bg-foreground/6">
              <BaseButton
                testID={`workspace-toggle-${workspace().index}`}
                accessibilityLabel={`${collapsed() ? tr("Expand", "展开") : tr("Collapse", "折叠")} ${workspace().name}`}
                expanded={!collapsed()}
                onPress={toggle}
                class="h-8 min-w-0 flex-1 flex-row items-center gap-2 rounded-lg px-2 active:bg-foreground/12 focus-visible:outline-2 focus-visible:outline-ring"
              >
                <View class={`size-3 shrink-0 items-center justify-center transition-transform motion-reduce:transition-none ${collapsed() ? "-rotate-90" : "rotate-0"}`}>
                  <Icon svg={icons.chevronDown} size={12} tone="muted-foreground" />
                </View>
                <View class="size-[18px] shrink-0 items-center justify-center">
                  <If
                    when={workspace().iconImage}
                    else={<Icon svg={workspace().iconSvg} size={workspace().hasIcon ? 18 : 17} tone="sidebar-foreground" />}
                  >
                    {(path) => <Image src={path()} class="size-[18px] rounded-[5px]" />}
                  </If>
                </View>
                <Text class="truncate min-w-0 flex-1 text-sm font-semibold text-sidebar-foreground">{workspace().name}</Text>
                <If when={attention() > 0}>
                  <View
                    testID={`workspace-attention-${workspace().index}`}
                    accessible
                    role="status"
                    accessibilityLabel={`${attention()} ${tr("sessions need attention", "个会话待处理")}`}
                    class="shrink-0 flex-row items-center gap-[3px] rounded-[9px] bg-brand-accent/16 px-1.5 py-0.5"
                  >
                    <View class="size-[5px] rounded-full bg-brand-accent" />
                    <Text class="text-xs font-semibold text-accent-ink">{`${attention()}`}</Text>
                  </View>
                </If>
                <If when={attention() === 0 && running() > 0}>
                  <View
                    testID={`workspace-running-${workspace().index}`}
                    accessible
                    role="status"
                    accessibilityLabel={`${running()} ${tr("sessions running", "个会话运行中")}`}
                    class="shrink-0 flex-row items-center gap-[3px]"
                  >
                    <View class="size-1.5 rounded-full border border-brand-accent" />
                    <Text class="text-xs font-medium text-accent-ink">{`${running()}`}</Text>
                  </View>
                </If>
              </BaseButton>
              <Menu
                open={menu()}
                onOpenChange={(event) => menu.set(event.open)}
                placement="bottom"
                align="end"
                offset={4}
                popupClass={`w-[238px] ${MENU}`}
                trigger={
                  <MoreTrigger
                    testID={`workspace-more-${workspace().index}`}
                    label={`${tr("More actions for", "更多操作：")} ${workspace().name}`}
                    size={28}
                    open={menu()}
                    onPress={() => {}}
                  />
                }
              >
                <WorkspaceMenuItems workspace={workspace()} />
              </Menu>
              <BaseButton
                testID={`workspace-new-session-${workspace().index}`}
                accessibilityLabel={`${tr("New session in", "在此项目中新建会话：")} ${workspace().name}`}
                onPress={() => Sidebar.newSessionIn(workspace().id)}
                class="mr-1 size-7 items-center justify-center rounded-md hover:bg-sidebar-foreground/8 focus-visible:outline-2 focus-visible:outline-ring"
              >
                <Icon svg={icons.plus} size={14} tone="muted-foreground" />
              </BaseButton>
            </View>
          </View>
          <If when={!collapsed()}>
            <View class="w-full px-4 pt-1 pb-3">
              <Each of={workspace().sessions} key={(session) => session.id}>
                {(session) => <Session workspace={workspace().id} session={session()} />}
              </Each>
            </View>
          </If>
        </View>
      }
    >
      <WorkspaceMenuItems workspace={workspace()} />
    </ContextMenu>
  );
}

export function SessionTree(props: { query: string; onClear: () => void }) {
  const needle = () => props.query.trim().toLowerCase();
  const searching = () => needle() !== "";
  const workspaces = () => tree()?.workspaces ?? [];
  const shown = () => {
    const q = needle();
    if (q === "") return workspaces();
    return workspaces()
      .map((workspace) => {
        const folder = workspace.search.includes(q);
        const sessions = workspace.sessions.filter((session) => folder || session.search.includes(q));
        return { ...workspace, sessions, folder };
      })
      .filter((workspace) => workspace.folder || workspace.sessions.length > 0);
  };
  const results = () => shown().reduce((total, workspace) => total + Math.max(workspace.sessions.length, 1), 0);
  const expanded = () => workspaces().some((workspace) => !workspace.collapsed);
  const foldLabel = () => (expanded() ? tr("Collapse all", "折叠全部") : tr("Expand all", "展开全部"));
  return (
    <View class="min-h-0 w-full flex-1">
      <Scroll class="min-h-0 w-full flex-1">
        <View testID="workspaces-section" class="relative w-full flex-col pt-1">
          <If when={!(searching() && results() === 0)}>
            <SectionHeader title={searching() ? resultCount(results()) : tr("Workspaces", "工作区")}>
              <If when={!searching()}>
                <View class="flex-row items-center gap-1">
                  <If when={workspaces().length > 0}>
                    <IconButton
                      testID="collapse-all-workspaces"
                      label={foldLabel()}
                      icon={expanded() ? icons.collapseAll : icons.expandAll}
                      tooltip
                      compact
                      onPress={() => Sidebar.setAllCollapsed(expanded())}
                    />
                  </If>
                  <IconButton testID="open-folder" label={tr("Open Folder", "打开文件夹")} icon={icons.folderPlus} tooltip compact onPress={() => Sidebar.openFolder()} />
                </View>
              </If>
            </SectionHeader>
          </If>
          <If when={!searching() && tree() !== undefined && workspaces().length === 0}>
            <View class="items-start gap-4 px-5 pt-3 pb-6">
              <Text class="text-sm leading-[21px] text-muted-foreground">
                {tr("Open a folder to see its sessions here.", "打开文件夹，在此查看其中的会话。")}
              </Text>
              <Button testID="directory-open-folder" variant="outline" onPress={() => Sidebar.openFolder()}>
                {tr("Open folder…", "打开文件夹…")}
              </Button>
            </View>
          </If>
          <Each of={shown()} key={(workspace) => workspace.id}>
            {(workspace) => <Workspace workspace={workspace()} searching={searching()} />}
          </Each>
          <DropPreview zone="sidebar" />
        </View>
        <If when={searching() && results() === 0}>
          <SearchEmpty hint={tr("Try another workspace or session.", "试试其他工作区或会话。")} onClear={props.onClear} />
        </If>
      </Scroll>
      <View class="w-full shrink-0 border-t border-sidebar-border px-3 py-2">
        <Row testID="sidebar-open-folder" label={tr("Open folder…", "打开文件夹…")} onPress={() => Sidebar.openFolder()}>
          <Icon svg={icons.folderOpen} size={17} tone="muted-foreground" />
          <Text class="text-sm font-medium text-muted-foreground">{tr("Open folder…", "打开文件夹…")}</Text>
        </Row>
      </View>
    </View>
  );
}
