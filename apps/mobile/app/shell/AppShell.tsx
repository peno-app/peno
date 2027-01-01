import { effect } from "nsh";
import { NavPage, NavStack, createNavStack } from "nsh/base";
import { Window } from "nsh/desktop";
import {
  ConversationContent,
  ConversationHeaderRight,
  ConversationHeaderTitle,
  HomeContent,
  MobileShell,
  ScanHost,
  Shell,
  type ShellState,
} from "peno-mobile/native";
import { DevicesScreen } from "../features/devices/DevicesScreen";
import { PairingScreen } from "../features/pairing/PairingScreen";
import { live } from "../lib/live";

const shellState = live<ShellState>(() => MobileShell.state());

/** The app's single surface. Rust screens move out of `PageHost` as they are ported. */
export function AppShell() {
  const nav = createNavStack<string>(["home"]);
  effect(() => {
    const current = shellState();
    if (!current) return;
    const routes = nav.routes();
    const same =
      routes.length === current.routes.length &&
      routes.every((route, index) => route === current.routes[index]);
    if (!same) nav.setRoutes(current.routes);
  });
  return (
    <Window id="main">
      <NavStack
        state={nav}
        style={{ flex: 1 }}
        onChange={({ routes }) => MobileShell.setRoutes([...routes])}
      >
        {(route: string, index: () => number) => {
          const dismiss = () => MobileShell.dismissPage(index());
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
                  {() => <HomeContent />}
                </If>
              </NavPage>
            );
          }
          if (route === "devices") {
            return (
              <NavPage
                title={shellState()?.devicesTitle ?? "My desktops"}
                headerClass="bg-background text-foreground tint-foreground"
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
                headerTitleAlign="center"
                headerClass="bg-background text-foreground tint-foreground"
                headerTitle={<ConversationHeaderTitle />}
                headerRight={<ConversationHeaderRight />}
                onDismiss={dismiss}
              >
                <ConversationContent />
              </NavPage>
            );
          }
          return <NavPage title="Peno" onDismiss={dismiss} />;
        }}
      </NavStack>
      <Shell />
      <ScanHost />
    </Window>
  );
}
