import { effect, Image, platform, Scroll, Text, View, type ScrollRef } from "nsh";
import { Tab, Tabs } from "nsh/base";
import { titleBar, Window, type TitleBarOptions } from "nsh/desktop";
import { AgentsTab } from "peno/native";
import logo from "../../../assets/logo.png";
import { tr } from "../../lib/i18n";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { icons } from "../../ui/icons";
import { AboutTab } from "./AboutTab";
import { AdvancedTab } from "./AdvancedTab";
import { AppearanceTab } from "./AppearanceTab";
import { GeneralTab } from "./GeneralTab";
import { Settings, settings, type SettingsState } from "./store";

const destinations = [
  { id: "general", icon: icons.settings, title: () => tr("General", "通用") },
  { id: "appearance", icon: icons.sun, title: () => tr("Appearance", "外观") },
  { id: "agents", icon: icons.terminal, title: () => tr("Agents", "智能体") },
  { id: "advanced", icon: icons.sliders, title: () => tr("Advanced", "高级") },
  { id: "about", icon: icons.info, title: () => tr("About", "关于") },
];

const chrome: TitleBarOptions = {
  style: "hidden",
  height: 48,
  controlsOffset: platform.os === "macos" ? { x: 17, y: 17 } : null,
};

function Navigation(props: { tab: string }) {
  return (
    <View testID="settings-nav" class="h-full w-[216px] shrink-0 border-r border-border bg-settings-nav-bg">
      <View desktop={{ windowDrag: true }} class="min-h-[122px] shrink-0 justify-center pl-[22px]" style={{ paddingTop: Math.max(titleBar().height, 50) }}>
        <Text role="header" accessibilityLevel={1} class="text-[22px] font-semibold text-foreground">
          {tr("Settings", "设置")}
        </Text>
      </View>
      <Scroll class="min-h-0 w-full flex-1 px-3">
        <Tabs
          orientation="vertical"
          accessibilityLabel={tr("Settings", "设置")}
          indicatorClass="left-0 right-0 rounded-[11px] bg-nav-selected-bg"
          class="w-full flex-col gap-2"
        >
          <Each of={destinations} key={(item) => item.id}>
            {(item) => {
              const selected = () => props.tab === item().id;
              return (
                <Tab
                  testID={`settings-nav-${item().id}`}
                  selected={selected()}
                  accessibilityLabel={item().title()}
                  onPress={() => Settings.setTab(item().id)}
                  class="min-h-10 w-full flex-row items-center gap-[9px] rounded-[11px] px-3 hover:bg-foreground/5 active:bg-foreground/10 focus-visible:outline-2 focus-visible:outline-ring"
                >
                  <Icon svg={item().icon} size={18} tone={selected() ? "foreground" : "muted-foreground"} />
                  <Text class={`min-w-0 flex-1 text-sm font-medium ${selected() ? "text-foreground" : "text-muted-foreground"}`}>
                    {item().title()}
                  </Text>
                </Tab>
              );
            }}
          </Each>
        </Tabs>
      </Scroll>
      <View testID="settings-brand" class="shrink-0 flex-row items-center gap-[9px] pb-[21px] pl-[19px]">
        <Image src={logo} class="size-8" />
        <Text class="text-[17px] font-semibold text-foreground">Peno</Text>
      </View>
    </View>
  );
}

function Panel(props: { state: SettingsState }) {
  let body: ScrollRef | undefined;
  effect(() => {
    props.state.tab;
    body?.scrollTo({ x: 0, y: 0, animated: false });
  });
  const title = () => destinations.find((item) => item.id === props.state.tab)?.title() ?? "";
  return (
    <View class="h-full w-full min-w-0 flex-1 flex-row bg-background">
      <Navigation tab={props.state.tab} />
      <View class="min-w-0 flex-1">
        <View desktop={{ windowDrag: true }} class="shrink-0 items-center px-6">
          <View
            testID="settings-header"
            class="min-h-[86px] w-full max-w-[596px] min-w-0 flex-row items-center gap-3 border-b border-border pt-3"
            style={{ paddingRight: titleBar().right }}
          >
            <Text role="header" accessibilityLevel={1} class="min-w-0 flex-1 text-[23px] font-semibold text-foreground">
              {title()}
            </Text>
            {/* Windows keeps its own caption close button. */}
            <If when={platform.os !== "windows"}>
              <View desktop={{ windowDrag: false }}>
                <IconButton testID="settings-close" label={tr("Close settings", "关闭设置")} icon={icons.close} onPress={() => Settings.close()} />
              </View>
            </If>
          </View>
        </View>
        <Scroll ref={body} testID="settings-scroll" class="min-h-0 w-full flex-1">
          <View class="w-full items-center px-6 pb-8">
            <View testID="settings-form" class="w-full max-w-[596px] min-w-0">
              <If when={props.state.tab === "general"}>
                <GeneralTab state={props.state} />
              </If>
              <If when={props.state.tab === "appearance"}>
                <AppearanceTab state={props.state} />
              </If>
              <If when={props.state.tab === "agents"}>
                <AgentsTab />
              </If>
              <If when={props.state.tab === "advanced"}>
                <AdvancedTab state={props.state} />
              </If>
              <If when={props.state.tab === "about"}>
                <AboutTab />
              </If>
            </View>
          </View>
        </Scroll>
      </View>
    </View>
  );
}

export function SettingsWindow() {
  return (
    <Window
      id="settings"
      kind="dialog"
      parent="main"
      defaultPosition="parentCenter"
      defaultSize={{ width: 896, height: 732 }}
      minSize={{ width: 780, height: 560 }}
      title={tr("Settings", "设置")}
      titleBar={chrome}
      transparent={platform.os !== "windows"}
      backdrop={platform.os === "macos" ? "sidebar" : "none"}
      closeOnEscape
      open={settings()?.open ?? false}
      onOpenChange={(event) => !event.open && Settings.close()}
    >
      <If when={settings()}>{(state) => <Panel state={state()} />}</If>
    </Window>
  );
}
