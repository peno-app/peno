import { effect, platform, untracked } from "nsh";
import { NavPage, NavStack, createNavStack } from "nsh/base";
import { MobileShell, Shell, type ShellState } from "peno-mobile/native";
import { ScanSheet } from "./ScanSheet";
import {
  ConversationHeaderRight,
  ConversationHeaderTitle,
  conversationHeaderItems,
} from "../features/conversation/ConversationHeader";
import { ConversationScreen } from "../features/conversation/ConversationScreen";
import { DevicesScreen } from "../features/devices/DevicesScreen";
import { HomeScreen } from "../features/home/HomeScreen";
import { PairingScreen } from "../features/pairing/PairingScreen";
import { live } from "../lib/live";

const shellState = live<ShellState>(() => MobileShell.state());

/** The app's single surface. Rust screens move out of `PageHost` as they are ported. */
export function AppShell() {
  const nav = createNavStack<string>(["home"]);
  effect(() => {
    if (!shellState()) return;
    // Rust owns the routes; defer the native stack write out of the reactive
    // run so the mirror does not write a signal inside an effect.
    queueMicrotask(() => {
      const current = untracked(shellState);
      if (!current) return;
      const routes = nav.routes();
      const same =
        routes.length === current.routes.length &&
        routes.every((route, index) => route === current.routes[index]);
      if (!same) nav.setRoutes(current.routes);
    });
  });
  // Leave iOS header appearance props unset so UIKit supplies its own
  // Liquid Glass bar; keep the themed header on other platforms.
  const headerClass = platform.select({
    ios: undefined,
    default: "bg-background text-foreground tint-foreground",
  });
  return (
    <>
      <NavStack state={nav} style={{ flex: 1 }}>
        {(route: string) => {
          const dismiss = () => MobileShell.dismissRoute(route);
          if (route === "home") {
            return (
              <NavPage
                title={shellState()?.homeTitle ?? "Peno"}
                headerVisible={false}
                headerShadowVisible={false}
                headerBackTitle="Sessions"
                onDismiss={dismiss}
              >
                <If when={shellState()?.homeOffline === true}>
                  {() => <PairingScreen />}
                </If>
                <If when={shellState()?.homeOffline === false}>
                  {() => <HomeScreen />}
                </If>
              </NavPage>
            );
          }
          if (route === "devices") {
            return (
              <NavPage
                title={shellState()?.devicesTitle ?? "My desktops"}
                headerClass={headerClass}
                onDismiss={dismiss}
              >
                <DevicesScreen />
              </NavPage>
            );
          }
          if (route.startsWith("conversation:")) {
            return (
              <NavPage
                title={shellState()?.conversationTitle ?? ""}
                headerClass={headerClass}
                headerTitle={<ConversationHeaderTitle />}
                headerRight={platform.select({
                  ios: undefined,
                  default: <ConversationHeaderRight />,
                })}
                ios={{ headerRightItems: conversationHeaderItems() }}
                onDismiss={dismiss}
              >
                <ConversationScreen />
              </NavPage>
            );
          }
          return <NavPage title="Peno" onDismiss={dismiss} />;
        }}
      </NavStack>
      <Shell />
      <ScanSheet />
    </>
  );
}
