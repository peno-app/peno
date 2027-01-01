import { Text, View } from "nsh";
import { MenuItem, MenuSeparator } from "nsh/base";
import { Sidebar, type SessionEntryRow, type WorkspaceEntry } from "peno/native";
import { tr } from "../../lib/i18n";
import { Icon, icons } from "../../ui";

export const MENU = "flex-col gap-0.5 rounded-[14px] border border-border/45 bg-card p-1.5 shadow-md";
const ITEM =
  "w-full flex-row items-center gap-2 rounded-lg px-2.5 py-2 transition-colors motion-reduce:transition-none hover:bg-foreground/6 focus-visible:bg-accent active:opacity-65 disabled:opacity-55";

function Label(props: { icon: string; label: string; destructive?: boolean; spinning?: boolean }) {
  return (
    <>
      <View class={props.spinning ? "animate-spin motion-reduce:animate-none" : ""}>
        <Icon svg={props.icon} size={14} tone={props.destructive ? "destructive" : "muted-foreground"} />
      </View>
      <Text class={`truncate text-[13px] ${props.destructive ? "text-destructive" : "text-foreground"}`}>{props.label}</Text>
    </>
  );
}

const Divider = () => <MenuSeparator class="my-[5px] h-px w-full bg-border" />;

export function WorkspaceMenuItems(props: { workspace: WorkspaceEntry }) {
  const index = () => props.workspace.index;
  const id = () => props.workspace.id;
  return (
    <>
      <MenuItem testID={`workspace-menu-new-session-${index()}`} class={ITEM} onSelect={() => Sidebar.newSessionIn(id())}>
        <Label icon={icons.plus} label={tr("New session", "新建会话")} />
      </MenuItem>
      <Divider />
      <MenuItem testID={`workspace-menu-rename-${index()}`} class={ITEM} onSelect={() => Sidebar.renameWorkspace(id())}>
        <Label icon={icons.pencil} label={tr("Rename", "重命名")} />
      </MenuItem>
      <MenuItem testID={`workspace-menu-settings-${index()}`} class={ITEM} onSelect={() => Sidebar.workspaceSettings(id())}>
        <Label icon={icons.settings} label={tr("Workspace settings", "工作区设置")} />
      </MenuItem>
      <Divider />
      <MenuItem testID={`workspace-menu-reveal-${index()}`} class={ITEM} onSelect={() => Sidebar.revealWorkspace(id())}>
        <Label icon={icons.folderOpen} label={props.workspace.revealLabel} />
      </MenuItem>
      <Divider />
      <MenuItem testID={`workspace-menu-delete-${index()}`} destructive class={ITEM} onSelect={() => Sidebar.removeWorkspace(id())}>
        <Label icon={icons.trash} label={tr("Delete workspace", "删除工作区")} destructive />
      </MenuItem>
    </>
  );
}

export function SessionMenuItems(props: { workspace: number; session: SessionEntryRow }) {
  const id = () => props.session.id;
  return (
    <>
      <MenuItem testID={`session-menu-rename-${id()}`} class={ITEM} onSelect={() => Sidebar.renameSession(props.workspace, id())}>
        <Label icon={icons.pencil} label={tr("Rename session", "重命名会话")} />
      </MenuItem>
      <MenuItem
        testID={`session-menu-regenerate-${id()}`}
        closeOnSelect={false}
        disabled={props.session.titlePending}
        class={ITEM}
        onSelect={() => Sidebar.regenerateTitle(props.workspace, id())}
      >
        <Label
          icon={icons.refresh}
          label={props.session.titlePending ? tr("Generating title…", "正在生成标题…") : tr("Regenerate title", "重新生成标题")}
          spinning={props.session.titlePending}
        />
      </MenuItem>
      <If when={props.session.hasProviderId}>
        <MenuItem testID={`session-menu-copy-id-${id()}`} class={ITEM} onSelect={() => Sidebar.copySessionId(id())}>
          <Label icon={icons.copy} label={tr("Copy session ID", "复制会话 ID")} />
        </MenuItem>
      </If>
      <MenuItem testID={`session-menu-delete-${id()}`} destructive class={ITEM} onSelect={() => Sidebar.deleteSession(props.workspace, id())}>
        <Label icon={icons.trash} label={tr("Delete session", "删除会话")} destructive />
      </MenuItem>
    </>
  );
}
