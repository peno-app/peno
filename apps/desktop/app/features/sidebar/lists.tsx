import { Image, Scroll, Text, View } from "nsh";
import { Sidebar, type BotEntry, type DirectoryState } from "peno/native";
import { tr } from "../../lib/i18n";
import { Icon, IconButton, icons } from "../../ui";
import { resultCount, Row, SearchEmpty, SectionHeader } from "./parts";

const matches = (name: string, query: string) => query === "" || name.toLowerCase().includes(query);

// A component, not a helper called with strings: a renamed row must update.
function FilterRow(props: { testID: string; label: string; icon: string; selected: boolean; onPress: () => void }) {
  return (
    <View class="w-full px-4 py-1">
      <Row testID={props.testID} label={props.label} selected={props.selected} onPress={props.onPress}>
        <Icon svg={props.icon} tone="muted-foreground" />
        <Text class="truncate min-w-0 flex-1 text-sm text-sidebar-foreground">{props.label}</Text>
      </Row>
    </View>
  );
}

/** An "All" row over a searchable list that filters the page beside it. */
function FilterList(props: {
  query: string;
  onClear: () => void;
  all: { testID: string; label: string; icon: string };
  items: { id: string; testID: string; name: string; icon: string }[];
  selected: string;
  emptyText: string;
  searchHint: string;
  onSelect: (id: string) => void;
}) {
  const shown = () => props.items.filter((item) => matches(item.name, props.query));
  const searching = () => props.query !== "";
  return (
    <View class="min-h-0 w-full flex-1">
      <If when={props.items.length > 0}>
        <FilterRow
          testID={props.all.testID}
          label={props.all.label}
          icon={props.all.icon}
          selected={props.selected === ""}
          onPress={() => props.onSelect("")}
        />
      </If>
      <If when={searching() && shown().length > 0}>
        <SectionHeader title={resultCount(shown().length)} />
      </If>
      <Scroll class="min-h-0 w-full flex-1">
        <Each of={shown()} key={(item) => item.id}>
          {(item) => (
            <FilterRow
              testID={item().testID}
              label={item().name}
              icon={item().icon}
              selected={props.selected === item().id}
              onPress={() => props.onSelect(item().id)}
            />
          )}
        </Each>
        <If when={shown().length === 0}>
          <If when={searching()} else={<Text class="px-5 pt-3 text-sm text-muted-foreground">{props.emptyText}</Text>}>
            <SearchEmpty hint={props.searchHint} onClear={props.onClear} />
          </If>
        </If>
      </Scroll>
    </View>
  );
}

export function AutomationList(props: { state: DirectoryState; query: string; onClear: () => void }) {
  return (
    <FilterList
      query={props.query}
      onClear={props.onClear}
      all={{ testID: "sidebar-automation-all", label: tr("All automations", "全部任务"), icon: icons.time }}
      items={props.state.automations.map((item) => ({
        id: item.id,
        testID: `sidebar-automation-${item.id}`,
        name: item.name,
        icon: icons.time,
      }))}
      selected={props.state.automation}
      emptyText={tr("No automations yet", "还没有定时任务")}
      searchHint={tr("Try another automation name.", "试试其他任务名称。")}
      onSelect={(id) => Sidebar.selectAutomation(id)}
    />
  );
}

export function UsageList(props: { state: DirectoryState; query: string; onClear: () => void }) {
  return (
    <FilterList
      query={props.query}
      onClear={props.onClear}
      all={{ testID: "sidebar-usage-all", label: tr("All providers", "全部智能体"), icon: icons.usage }}
      items={props.state.providers.map((item) => ({
        id: item.id,
        testID: `sidebar-usage-${item.id}`,
        name: item.name,
        icon: item.icon,
      }))}
      selected={props.state.provider}
      emptyText={
        props.state.loadingUsage ? tr("Loading usage…", "正在读取用量…") : tr("No usage data", "暂无用量数据")
      }
      searchHint={tr("Try another provider name.", "试试其他智能体名称。")}
      onSelect={(id) => Sidebar.selectProvider(id)}
    />
  );
}

function Bot(props: { bot: BotEntry }) {
  const settings = () => `${tr("Bot settings for", "Bot 设置：")} ${props.bot.name}`;
  return (
    <View class={`w-full px-4 py-[3px] ${props.bot.enabled ? "" : "opacity-60"}`}>
      <View class="w-full flex-row items-center">
        <Row testID={`bot-row-${props.bot.id}`} label={props.bot.name} selected={props.bot.selected} onPress={() => Sidebar.openBot(props.bot.id)}>
          <Image src={`data:image/svg+xml;utf8,${encodeURIComponent(props.bot.avatar)}`} accessible={false} class="size-[26px] shrink-0" />
          <Text class="truncate min-w-0 flex-1 text-sm font-medium text-sidebar-foreground/90">{props.bot.name}</Text>
          <If when={!props.bot.enabled}>
            <View class="shrink-0 rounded-[5px] bg-sidebar-foreground/8 px-[5px] py-px">
              <Text class="text-xs font-medium text-muted-foreground">{tr("Off", "停用")}</Text>
            </View>
          </If>
          <If when={props.bot.activity !== "idle"}>
            <View class={`size-1.5 shrink-0 rounded-full ${props.bot.activity === "attention" ? "bg-brand-accent" : "bg-muted-foreground/70"}`} />
          </If>
          <Text class="shrink-0 text-xs text-muted-foreground">{props.bot.updated}</Text>
          {/* Room for the settings button laid over the row. */}
          <View class="w-7 shrink-0" />
        </Row>
        <View class="absolute right-0.5">
          <IconButton testID={`bot-settings-${props.bot.id}`} label={settings()} icon={icons.settings} tooltip onPress={() => Sidebar.botSettings(props.bot.id)} />
        </View>
      </View>
    </View>
  );
}

export function BotList(props: { state: DirectoryState; query: string; onClear: () => void }) {
  const shown = () => props.state.bots.filter((bot) => props.query === "" || bot.search.includes(props.query));
  const searching = () => props.query !== "";
  return (
    <Scroll testID="bots-section" class="min-h-0 w-full flex-1">
      <If when={searching() && shown().length > 0}>
        <SectionHeader title={resultCount(shown().length)} />
      </If>
      <If when={searching() && shown().length === 0}>
        <SearchEmpty hint={tr("Try another bot name or summary.", "试试其他 Bot 名称或简介。")} onClear={props.onClear} />
      </If>
      <Each of={shown()} key={(bot) => bot.id}>
        {(bot) => <Bot bot={bot()} />}
      </Each>
    </Scroll>
  );
}
