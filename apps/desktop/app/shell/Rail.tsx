import { Image, Text, View, windowSize } from "nsh";
import { Button, Tooltip } from "nsh/base";
import { titleBar } from "nsh/desktop";
import { MainShell } from "peno/native";
import logo from "../../assets/logo.png";
import { tr } from "../lib/i18n";
import { Icon, icons } from "../ui";

const destinations = [
  { id: "sessions", testID: "sessions-open", icon: icons.sessions, title: () => tr("Sessions", "会话"), show: () => tr("Show sessions", "显示会话列表") },
  { id: "schedule", testID: "automations-open", icon: icons.schedule, title: () => tr("Schedule", "定时任务"), show: () => tr("Show automations", "显示定时任务列表") },
  { id: "bots", testID: "bots-open", icon: icons.bot, title: () => tr("Bots", "Bot"), show: () => tr("Show bots", "显示 Bot 列表") },
  { id: "usage", testID: "usage-open", icon: icons.usage, title: () => tr("Usage", "用量"), show: () => tr("Show usage", "显示用量列表") },
];
const footer = [
  { id: "remote", testID: "remote-open", icon: icons.phone, title: () => tr("Remote", "远程连接"), show: () => tr("Remote connection", "远程连接") },
  { id: "settings", testID: "settings-open", icon: icons.settings, title: () => tr("Settings", "设置"), show: () => tr("Settings", "设置") },
];
type Destination = (typeof destinations)[number];

function Item(props: { item: Destination; selected: boolean; folded: boolean }) {
  const label = () => {
    if (props.folded || props.item.id === "remote") return props.item.show();
    return props.item.title();
  };
  return (
    <View
      tooltip={
        <Tooltip placement="right" class="rounded-lg border border-border bg-card px-[9px] py-1.5">
          <Text class="text-[13px] text-foreground">{label()}</Text>
        </Tooltip>
      }
    >
      <Button
        testID={props.item.testID}
        accessibilityLabel={label()}
        accessibilityState={{ selected: props.selected }}
        onPress={() => MainShell.navigate(props.item.id)}
        class="group w-[68px] min-h-[68px] flex-col items-center justify-center gap-1 rounded-xl focus-visible:outline-2 focus-visible:outline-brand-accent"
      >
        <View
          class={`relative h-11 w-[52px] items-center justify-center rounded-[13px] transition-colors motion-reduce:transition-none group-active:bg-rail-foreground/18 ${
            props.selected ? "bg-rail-surface" : "group-hover:bg-rail-foreground/7"
          }`}
          style={{ borderCurve: "continuous" }}
        >
          <Icon svg={props.item.icon} size={22} tone={props.selected ? "rail-foreground" : "rail-muted"} />
          <If when={props.selected}>
            <View class="absolute top-1.5 right-2 size-[7px] rounded-full bg-brand-accent" />
          </If>
        </View>
        <Text class={`text-xs font-medium ${props.selected ? "text-rail-foreground" : "text-rail-muted"}`}>
          {props.item.title()}
        </Text>
      </Button>
    </View>
  );
}

/** The fixed destination rail; the directory beside it resizes or folds. */
export function Rail(props: { destination: string; folded: boolean }) {
  const item = (entry: Destination) => (
    <Item item={entry} selected={props.destination === entry.id} folded={props.folded} />
  );
  return (
    <View testID="navigation-rail" class="h-full w-[76px] shrink-0 flex-col items-center gap-1 bg-rail-bg pb-3">
      <View desktop={{ windowDrag: true }} class="w-full shrink-0" style={{ height: Math.max(titleBar().height, 48) }} />
      <View class="h-14 w-[60px] shrink-0 items-center justify-center" style={{ marginBottom: windowSize().height < 600 ? 0 : 20 }}>
        <Image testID="rail-logo" src={logo} accessible={false} class="size-[52px]" />
      </View>
      {destinations.map(item)}
      <View class="flex-1" />
      {footer.map(item)}
    </View>
  );
}
