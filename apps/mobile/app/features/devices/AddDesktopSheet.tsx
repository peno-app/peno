import {
  Image,
  Scroll,
  Text,
  View,
  createMotion,
  platform,
  reduceMotion,
  type Accessor,
} from "nsh";
import { Dialog, NavPage, NavStack, createNavStack } from "nsh/base";
import {
  AddDesktop,
  PairingArt,
  type AddDesktopState,
} from "peno-mobile/native";
import { live } from "../../lib/live";
import { BUTTON_TONE, INK_TONE, MUTED_TONE, iconData } from "../../lib/icons";
import { InvitationForm } from "../pairing/InvitationForm";

const state = live<AddDesktopState>(() => AddDesktop.state());
const sheetNav = createNavStack(["add"]);

function ProgressSpinner() {
  const spin = createMotion();
  if (!reduceMotion()) {
    void spin.play("spin", { duration: 1000, iterations: "infinite" });
  }
  return (
    <View
      accessible={false}
      class="size-11 self-center"
      style={spin.style}
    >
      <Image
        src={iconData("spark", INK_TONE)}
        class="size-full"
        accessible={false}
      />
    </View>
  );
}

function ProgressView(props: { current: Accessor<AddDesktopState> }) {
  const current = props.current;
  return (
    <View class="w-full gap-8 pt-4" classList={{ "gap-4 pt-2": current().compact }}>
      <PairingArt />
      <View class="w-full gap-3" accessibilityLiveRegion="polite">
        <Text role="header" class="text-center text-[27px] font-semibold text-foreground">
          {current().statusTitle}
        </Text>
        <Text class="text-center text-base text-muted-foreground">{current().statusHint}</Text>
      </View>
      <If when={current().sasCode.length > 0}>
        {() => (
          <View class="w-full rounded-2xl bg-side py-6">
            <Text
              testID="add-chat-code"
              class="text-center font-mono text-4xl font-semibold text-foreground"
              maxFontSizeMultiplier={1.4}
            >
              {current().sasCode}
            </Text>
          </View>
        )}
      </If>
      <View class="w-full gap-3">
        <If when={current().verifying}>
          {() => (
            <View
              testID="add-chat-confirm"
              role="button"
              accessibilityLabel={current().confirmAccessibility}
              accessibilityHint={current().confirmHint}
              class="w-full flex-row items-center justify-center gap-2 rounded-2xl bg-primary px-4 py-2"
              style={{ minHeight: 52 }}
              onPress={() => AddDesktop.confirm()}
            >
              <Image src={iconData("check", BUTTON_TONE)} class="size-5" accessible={false} />
              <Text class="text-base font-semibold text-primary-foreground">
                {current().confirmLabel}
              </Text>
            </View>
          )}
        </If>
        <If when={!current().verifying}>
          {() => (
            <View class="w-full py-6">
              <ProgressSpinner />
            </View>
          )}
        </If>
        <View
          testID="add-chat-cancel"
          role="button"
          class="w-full items-center justify-center rounded-2xl px-4 py-2"
          classList={{
            "bg-background": current().verifying,
            "bg-muted": !current().verifying,
          }}
          style={{ minHeight: 52 }}
          onPress={() => AddDesktop.cancel()}
        >
          <Text
            class="text-base font-semibold"
            classList={{
              "text-muted-foreground": current().verifying,
              "text-foreground": !current().verifying,
            }}
          >
            {current().cancelLabel}
          </Text>
        </View>
      </View>
    </View>
  );
}

/** The Add desktop modal sheet, over the Rust add-pairing bridge. */
export function AddDesktopSheet() {
  const current = () => state();
  return (
    <Dialog
      testID="add-desktop-sheet"
      open={current()?.open === true}
      accessibilityLabel={current()?.sheetTitle ?? "Add desktop"}
      presentation={platform.select({ ios: "pageSheet", default: "fullScreen" })}
      animation={current()?.reduceMotion === true ? "none" : "slide"}
      closeOnSwipe
      closeOnEscape
      onCancel={() => AddDesktop.close()}
      class="w-full flex-1 bg-background"
    >
      <NavStack state={sheetNav} style={{ flex: 1 }}>
        {() => (
          <NavPage
            title={current()?.sheetTitle ?? "Add desktop"}
            headerBackVisible={false}
            headerRight={
              <View
                testID="add-desktop-cancel"
                role="button"
                accessibilityLabel={current()?.closeAccessibility}
                class="size-10 items-center justify-center rounded-lg"
                onPress={() => AddDesktop.close()}
              >
                <Image
                  src={iconData("close", MUTED_TONE)}
                  class="size-6"
                  accessible={false}
                />
              </View>
            }
            ios={{
              headerRightItems: [
                {
                  key: "add-desktop-cancel",
                  systemItem: "close",
                  label: current()?.closeAccessibility,
                  onPress: () => AddDesktop.close(),
                },
              ],
            }}
          >
            <Scroll
              testID="add-pairing-scroll"
              class="w-full flex-1"
              keyboardDismissMode="on-drag"
            >
              <View
                class="w-full max-w-[520px] self-center pb-[calc(env(safe-area-inset-bottom)+8px)]"
                style={{
                  paddingLeft: current()?.formPadding ?? 22,
                  paddingRight: current()?.formPadding ?? 22,
                }}
              >
                <If when={current()?.phase === "offline"}>
                  {() => (
                    <InvitationForm
                      current={current as Accessor<AddDesktopState>}
                      ids={{
                        scan: "add-scan-qr",
                        inviteField: "add-invite-field",
                        invite: "add-invite",
                        clear: "add-clear",
                        paste: "add-paste",
                        error: "add-error",
                        valid: "add-invite-valid",
                        connect: "add-connect",
                      }}
                      art={<PairingArt />}
                      onSetInvitation={(value) => AddDesktop.setInvitation(value)}
                      onClearInvitation={() => AddDesktop.clearInvitation()}
                      onPaste={() => AddDesktop.paste()}
                      onScan={() => AddDesktop.scan()}
                      onConnect={() => AddDesktop.connect()}
                    />
                  )}
                </If>
                <If when={current() && current()?.phase !== "offline"}>
                  {() => <ProgressView current={current as Accessor<AddDesktopState>} />}
                </If>
              </View>
            </Scroll>
          </NavPage>
        )}
      </NavStack>
    </Dialog>
  );
}
