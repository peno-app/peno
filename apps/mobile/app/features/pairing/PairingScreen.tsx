import { Image, Scroll, Text, View, type Accessor, type JSX } from "nsh";
import {
  Pairing,
  PairingArt,
  PairingGuide,
  type PairingState,
} from "peno-mobile/native";
import logo from "../../../assets/logo.png";
import { live } from "../../lib/live";
import { INK_TONE, MUTED_TONE, iconData } from "../../lib/icons";
import { InvitationForm } from "./InvitationForm";
import { ProgressScreen } from "./ProgressScreen";

const state = live<PairingState>(() => Pairing.state());

function PairingHeader(props: { current: Accessor<PairingState> }) {
  const current = props.current;
  return (
    <View class="w-full flex-row items-center gap-3 px-5 pb-3">
      <If when={current().reconnecting}>
        {() => (
          <>
            <View
              testID="chat-devices"
              role="button"
              accessibilityLabel={current().devicesLabel}
              accessibilityHint={current().devicesHint}
              accessibilityState={{ disabled: current().devicesDisabled }}
              class="h-[56px] w-[38px] items-center justify-center rounded-lg"
              onPress={() => Pairing.openDevices()}
            >
              <View class="size-[38px] items-center justify-center rounded-lg">
                <Image src={iconData("chevron", INK_TONE)} class="size-6" accessible={false} />
              </View>
            </View>
            <Text class="min-w-0 flex-1 text-center text-lg font-semibold text-foreground">
              {current().activeDesktopLabel}
            </Text>
            <View class="w-12" />
          </>
        )}
      </If>
      <If when={!current().reconnecting}>
        {() => (
          <>
            <View class="size-[38px] overflow-hidden rounded-lg">
              <Image src={logo} class="size-full" accessible={false} />
            </View>
            <Text class="flex-1 text-2xl font-semibold text-foreground">Peno</Text>
            <View
              testID="chat-devices"
              role="button"
              accessibilityLabel={current().devicesLabel}
              accessibilityHint={current().devicesHint}
              accessibilityState={{ disabled: current().devicesDisabled }}
              class="h-[56px] w-[38px] items-center justify-center rounded-lg"
              onPress={() => Pairing.openDevices()}
            >
              <View class="size-[38px] items-center justify-center rounded-lg">
                <Image src={iconData("monitor", INK_TONE)} class="size-[22px]" accessible={false} />
              </View>
            </View>
          </>
        )}
      </If>
    </View>
  );
}

/** The offline pairing screen, over the Rust pairing bridge. */
export function PairingScreen(): JSX.Element {
  const current = () => state();
  return (
    <View class="w-full flex-1 items-center bg-background pt-[env(safe-area-inset-top)] pl-[env(safe-area-inset-left)] pr-[env(safe-area-inset-right)]">
      <View class="w-full max-w-[620px]">
        <If when={current()}>
          {() => <PairingHeader current={current as Accessor<PairingState>} />}
        </If>
      </View>
      <If when={current()?.offline}>
        {() => (
          <Scroll testID="chat-pairing-scroll" class="flex-1 w-full" keyboardDismissMode="on-drag">
            <View
              class="w-full max-w-[520px] self-center pb-[calc(env(safe-area-inset-bottom)+8px)]"
              style={{
                paddingLeft: current()?.formPadding ?? 22,
                paddingRight: current()?.formPadding ?? 22,
              }}
            >
              <InvitationForm
                current={current as Accessor<PairingState>}
                ids={{
                  scan: "chat-scan-qr",
                  inviteField: "chat-invite-field",
                  invite: "chat-invite",
                  clear: "chat-clear",
                  paste: "chat-paste",
                  error: "chat-error",
                  valid: "chat-invite-valid",
                  connect: "chat-connect",
                }}
                art={<PairingArt />}
                guide={<PairingGuide />}
                showTitle
                onSetInvitation={(value) => Pairing.setInvitation(value)}
                onClearInvitation={() => Pairing.clearInvitation()}
                onPaste={() => Pairing.paste()}
                onScan={() => Pairing.scan()}
                onConnect={() => Pairing.connect()}
              />
            </View>
          </Scroll>
        )}
      </If>
      <If when={current() && !current()?.offline}>
        {() => <ProgressScreen />}
      </If>
    </View>
  );
}
