import { t } from "nsh/i18n";
import { effect, signal, Text, View, windowSize, type InputRef } from "nsh";
import { Input } from "nsh/base";
import { titleBar } from "nsh/desktop";
import { Sidebar, type DirectoryState } from "peno/native";
import { live } from "../../lib/live";
import { Icon, IconButton, icons } from "../../ui";
import { AutomationList, BotList, UsageList } from "./lists";
import { SessionTree } from "./SessionTree";

const directory = live<DirectoryState>(() => Sidebar.state());

const MIN_WIDTH = 220;
const MAX_WIDTH = 520;
const RAIL_WIDTH = 76;

const titles: Record<string, () => string> = {
  sessions: () => t("sessions_9549f4"),
  schedule: () => t("automations_6de151"),
  bots: () => t("bots_04744d"),
  usage: () => t("usage_ecb668"),
};
const searchLabels: Record<string, () => string> = {
  sessions: () => t("search_sessions_7e41f1"),
  schedule: () => t("search_automations_06c85f"),
  bots: () => t("search_bots_c5e310"),
  usage: () => t("search_providers_824df2"),
};
const hideLabels: Record<string, () => string> = {
  sessions: () => t("hide_sessions_80b110"),
  schedule: () => t("hide_automations_d313db"),
  bots: () => t("hide_bots_a42094"),
  usage: () => t("hide_usage_733980"),
};

// The reading pane never shrinks to make room for a saved wide sidebar; resizing
// the window does not rewrite the saved width.
function fit(requested: number): number {
  const available = Math.max(windowSize().width - RAIL_WIDTH - 580, MIN_WIDTH);
  return Math.min(Math.max(requested, MIN_WIDTH), MAX_WIDTH, available);
}

function Header(props: { state: DirectoryState; page: string }) {
  const action = () => {
    if (props.page === "bots") return t("new_bot_55e047");
    return props.state.hasProject ? t("start_a_new_session_6b9e60") : t("open_folder_0e6db5");
  };
  return (
    <View
      desktop={{ windowDrag: true }}
      class="h-[66px] w-full shrink-0 flex-row items-center gap-1 pr-4"
      style={{ paddingLeft: Math.max(titleBar().left - RAIL_WIDTH + 8, 20) }}
    >
      <Text testID="sidebar-title" role="header" accessibilityLevel={2} class="truncate min-w-0 flex-1 text-[19px] font-semibold text-sidebar-foreground">
        {titles[props.page]?.()}
      </Text>
      <View desktop={{ windowDrag: false }} class="flex-row items-center gap-1">
        <IconButton testID="sidebar-hide" label={hideLabels[props.page]?.() ?? ""} icon={icons.sidebar} tooltip onPress={() => Sidebar.fold()} />
        <If when={props.page === "sessions" || props.page === "bots"}>
          <IconButton
            testID={props.page === "bots" ? "bot-new" : "sidebar-new-session"}
            label={action()}
            icon={props.page === "bots" ? icons.plus : props.state.hasProject ? icons.compose : icons.folderOpen}
            variant="primary"
            tooltip
            onPress={() => (props.page === "bots" ? Sidebar.newBot() : Sidebar.startSession())}
          />
        </If>
      </View>
    </View>
  );
}

function Search(props: { page: string; value: string; focus: boolean; onChange: (value: string) => void }) {
  let input: InputRef | undefined;
  effect(() => {
    if (!props.focus) return;
    Sidebar.searchFocused();
    input?.focus();
  });
  return (
    <View class="shrink-0 px-4 pt-1 pb-3">
      <View
        testID="sidebar-search-card"
        onPress={() => input?.focus()}
        class="h-[34px] w-full flex-row items-center gap-2 rounded-[9px] border border-input bg-card px-3 focus-within:border-accent-line cursor-text"
        style={{ borderCurve: "continuous" }}
      >
        <Icon svg={icons.search} tone="muted-foreground" />
        <Input
          ref={input}
          testID="sidebar-search"
          role="search"
          accessibilityLabel={
            props.page === "sessions" ? t("search_workspaces_and_sessions_310af8") : searchLabels[props.page]?.()
          }
          placeholder={searchLabels[props.page]?.()}
          value={props.value}
          autoCapitalize="none"
          autoCorrect={false}
          onChange={({ value }) => props.onChange(value)}
          onKeyPress={(event) => event.key === "Escape" && props.onChange("")}
          class="min-w-0 flex-1 bg-transparent text-[13px] text-sidebar-foreground"
        />
        <If when={props.value !== ""}>
          <IconButton testID="sidebar-search-clear" label={t("clear_search_6bcc4c")} icon={icons.close} compact onPress={() => props.onChange("")} />
        </If>
      </View>
    </View>
  );
}

function Pane(props: { state: DirectoryState }) {
  // Each directory keeps its query across switches.
  const queries = {
    sessions: signal(""),
    schedule: signal(""),
    bots: signal(""),
    usage: signal(""),
  };
  const page = () => (props.state.page || "sessions") as keyof typeof queries;
  const query = () => queries[page()]();
  const needle = () => query().trim().toLowerCase();
  const clear = () => queries[page()].set("");

  let origin = 0;
  let start = 0;
  const dragWidth = signal<number | undefined>(undefined);
  const width = () => fit(dragWidth() ?? props.state.width);
  const finish = (requested: number) => {
    const next = fit(requested);
    dragWidth.set(undefined);
    Sidebar.setWidth(next);
  };

  return (
    <View
      testID="sidebar"
      class={`h-full shrink-0 flex-col border-r border-sidebar-border bg-sidebar ${props.state.folded || props.state.page === "" ? "hidden" : ""}`}
      style={{ width: width() }}
      onFileDragEnter={(event) => Sidebar.dragEnter(event.uris, event.links)}
      onFileDragLeave={() => Sidebar.dragLeave()}
      onFileDrop={(event) => Sidebar.drop(event.uris, event.links, event.files.length > 0)}
    >
      <Header state={props.state} page={page()} />
      <Search page={page()} value={query()} focus={props.state.focusSearch} onChange={(value) => queries[page()].set(value)} />
      {/* The session tree stays mounted so switching pages keeps its place. */}
      <View class={`min-h-0 w-full flex-1 ${page() === "sessions" ? "" : "hidden"}`}>
        <SessionTree query={queries.sessions()} onClear={() => queries.sessions.set("")} />
      </View>
      <If when={page() === "schedule"}>
        <AutomationList state={props.state} query={needle()} onClear={clear} />
      </If>
      <If when={page() === "bots"}>
        <BotList state={props.state} query={needle()} onClear={clear} />
      </If>
      <If when={page() === "usage"}>
        <UsageList state={props.state} query={needle()} onClear={clear} />
      </If>
      <View
        testID="sidebar-resize-handle"
        accessibilityLabel={t("resize_sidebar_5618e7")}
        class="absolute top-0 right-0 bottom-0 w-[3px] cursor-col-resize hover:bg-brand-accent/55 active:bg-brand-accent"
        onStartShouldSetResponder={() => true}
        onResponderGrant={(event) => {
          origin = event.pageX;
          start = width();
        }}
        onResponderMove={(event) => dragWidth.set(start + event.pageX - origin)}
        onResponderRelease={(event) => finish(start + event.pageX - origin)}
        onResponderTerminate={() => dragWidth.set(undefined)}
      />
    </View>
  );
}

export function DirectoryPane() {
  return <If when={directory()}>{(state) => <Pane state={state()} />}</If>;
}
