import { Image, Scroll, Text, View, type Accessor, type JSX } from "nsh";
import { Input } from "nsh/base";
import {
  Pairing,
  PairingArt,
  PairingGuide,
  PairingProgress,
  type PairingState,
} from "peno-mobile/native";
import logo from "../../../assets/logo.png";
import { t } from "nsh/i18n";
import { live } from "../../lib/live";
import {
  ACCENT_TONE,
  DANGER_TONE,
  INK_TONE,
  MUTED_TONE,
  iconData,
} from "../../lib/icons";

const state = live<PairingState>(() => Pairing.state());

function ActionButton(props: {
  testID: string;
  label: string;
  accessibilityLabel?: string;
  accessibilityHint?: string;
  variant: "primary" | "outline" | "quiet";
  minHeight?: number;
  icon?: "qr";
  onPress: () => void;
}) {
  const tone = props.variant === "primary" ? INK_TONE : INK_TONE;
  return (
    <View
      testID={props.testID}
      role="button"
      accessibilityLabel={props.accessibilityLabel}
      accessibilityHint={props.accessibilityHint}
      class="w-full flex-row items-center justify-center gap-2 rounded-2xl px-4 py-2"
      classList={{
        "bg-primary": props.variant === "primary",
        "border border-input bg-card": props.variant === "outline",
        "bg-muted": props.variant === "quiet",
      }}
      style={{ minHeight: props.minHeight ?? 52 }}
      onPress={props.onPress}
    >
      {props.icon && (
        <Image src={iconData(props.icon, tone)} class="size-5" accessible={false} />
      )}
      <Text
        class="min-w-0 shrink text-base font-semibold text-center"
        classList={{
          "text-primary-foreground": props.variant === "primary",
          "text-foreground": props.variant !== "primary",
        }}
      >
        {props.label}
      </Text>
    </View>
  );
}

function InvitationForm(props: { current: Accessor<PairingState> }) {
  const current = props.current;
  return (
    <View
      class="w-full gap-6 pt-5"
      classList={{ "gap-3 pt-2": current().compact }}
    >
      <If when={!current().guideOpen && !current().keyboardOpen}>
        {() => <PairingArt />}
      </If>
      <View class="gap-4 pt-3" classList={{ "gap-2 pt-0": current().compact }}>
        <Text
          role="header"
          class="text-center text-[27px] font-semibold text-foreground"
          maxFontSizeMultiplier={1.35}
        >
          {current().title}
        </Text>
        <Text
          class="min-h-[46px] max-w-[330px] self-center text-center text-base leading-[23px] text-muted-foreground"
          classList={{ "min-h-0": current().compact }}
        >
          {current().hint}
        </Text>
      </View>
      <ActionButton
        testID="chat-scan-qr"
        label={current().scanLabel}
        accessibilityLabel={current().scanAccessibility}
        variant={current().valid ? "outline" : "primary"}
        minHeight={54}
        icon="qr"
        onPress={() => Pairing.scan()}
      />
      <View class="min-h-[26px] flex-row items-center gap-6 px-0.5">
        <View class="h-px flex-1 bg-border" />
        <Text class="min-w-0 shrink text-center text-sm text-muted-foreground">
          {current().divider}
        </Text>
        <View class="h-px flex-1 bg-border" />
      </View>
      <View class="w-full gap-4">
        <View class="w-full gap-2">
          <View
            testID="chat-invite-field"
            class="min-h-[56px] w-full flex-row items-center gap-2 rounded-[15px] border bg-card pl-4 pr-1"
            classList={{
              "border-destructive": current().failed,
              "border-ring": !current().failed && current().valid,
              "border-input": !current().failed && !current().valid,
            }}
          >
            <Image src={iconData("link", MUTED_TONE)} class="size-5" accessible={false} />
            <Input
              testID="chat-invite"
              accessibilityLabel={current().codeLabel}
              placeholder={current().placeholder}
              autoComplete="off"
              autoCorrect={false}
              autoCapitalize="none"
              keyboardType="url"
              returnKeyType="go"
              maxLength={2048}
              value={current().invitation}
              onChange={({ value }) => Pairing.setInvitation(value)}
              onSubmit={() => Pairing.connect()}
              class="min-h-[48px] min-w-0 flex-1 text-base text-foreground"
            />
            <If when={current().invitation.length > 0}>
              {() => (
                <View
                  testID="chat-clear"
                  role="button"
                  accessibilityLabel={t("clear_pairing_code_8f1c20")}
                  class="size-10 items-center justify-center rounded-xl"
                  onPress={() => Pairing.clearInvitation()}
                >
                  <Image src={iconData("close", MUTED_TONE)} class="size-5" accessible={false} />
                </View>
              )}
            </If>
            <If when={current().invitation.length === 0}>
              {() => (
                <View
                  testID="chat-paste"
                  role="button"
                  accessibilityLabel={current().pasteShort}
                  class="size-10 items-center justify-center rounded-xl"
                  onPress={() => Pairing.paste()}
                >
                  <Image src={iconData("clipboard", INK_TONE)} class="size-5" accessible={false} />
                </View>
              )}
            </If>
          </View>
          <If when={current().failed || current().valid}>
            {() => (
              <View class="flex-row items-center gap-2" accessibilityLiveRegion="polite">
                <Image
                  src={iconData(current().failed ? "warning" : "check", current().failed ? DANGER_TONE : ACCENT_TONE)}
                  class="size-[18px]"
                  accessible={false}
                />
                <If when={current().failed}>
                  {() => (
                    <Text testID="chat-error" class="min-w-0 flex-1 text-sm text-destructive">
                      {current().error}
                    </Text>
                  )}
                </If>
                <If when={!current().failed}>
                  {() => (
                    <Text testID="chat-invite-valid" class="min-w-0 flex-1 text-sm text-success">
                      {current().validLabel}
                    </Text>
                  )}
                </If>
              </View>
            )}
          </If>
        </View>
        <ActionButton
          testID="chat-connect"
          label={current().connectLabel}
          accessibilityHint={current().connectHint}
          variant={current().valid ? "primary" : "quiet"}
          onPress={() => Pairing.connect()}
        />
        <PairingGuide />
      </View>
      <View class="w-full flex-row items-center justify-center gap-2 py-1" accessible={false}>
        <Image src={iconData("lock", MUTED_TONE)} class="size-4" accessible={false} />
        <Text class="min-w-0 shrink text-center text-sm text-muted-foreground">
          {current().trustNote}
        </Text>
      </View>
    </View>
  );
}

function PairingHeader(props: { current: Accessor<PairingState> }) {
  const current = props.current;
  return (
    <View class="w-full flex-row items-center gap-3 px-5">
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
    <View class="w-full flex-1">
      <PairingHeader current={current as Accessor<PairingState>} />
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
              <InvitationForm current={current as Accessor<PairingState>} />
            </View>
          </Scroll>
        )}
      </If>
      <If when={current() && !current()?.offline}>
        {() => <PairingProgress />}
      </If>
    </View>
  );
}
