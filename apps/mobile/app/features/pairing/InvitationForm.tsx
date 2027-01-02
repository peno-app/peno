import { Image, Text, View, type Accessor, type JSX } from "nsh";
import { Input } from "nsh/base";
import { t } from "nsh/i18n";
import {
  ACCENT_TONE,
  DANGER_TONE,
  INK_TONE,
  MUTED_TONE,
  iconData,
} from "../../lib/icons";

/** The shared invitation form fields published by Rust pairing DTOs. */
export interface InvitationFormState {
  title?: string;
  hint: string;
  scanLabel: string;
  scanAccessibility: string;
  divider: string;
  placeholder: string;
  codeLabel: string;
  pasteShort: string;
  connectLabel: string;
  connectHint: string;
  validLabel: string;
  trustNote: string;
  guideHelp?: string;
  invitation: string;
  error: string;
  valid: boolean;
  failed: boolean;
  compact: boolean;
  guideOpen: boolean;
  keyboardOpen: boolean;
  formPadding: number;
  artVisible: boolean;
}

export interface InvitationFormIds {
  scan: string;
  inviteField: string;
  invite: string;
  clear: string;
  paste: string;
  error: string;
  valid: string;
  connect: string;
}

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
  const tone = INK_TONE;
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

/** The invitation form shared by the offline pairing screen and Add desktop sheet. */
export function InvitationForm(props: {
  current: Accessor<InvitationFormState>;
  ids: InvitationFormIds;
  art: JSX.Element;
  guide?: JSX.Element;
  showTitle?: boolean;
  onSetInvitation: (value: string) => void;
  onClearInvitation: () => void;
  onPaste: () => void;
  onScan: () => void;
  onConnect: () => void;
}) {
  const current = props.current;
  const ids = props.ids;
  return (
    <View
      class="w-full gap-6 pt-5"
      classList={{ "gap-3 pt-2": current().compact }}
    >
      <If when={current().artVisible}>{() => props.art}</If>
      <View class="gap-4 pt-3" classList={{ "gap-2 pt-0": current().compact }}>
        <If when={props.showTitle === true}>
          {() => (
            <Text
              role="header"
              class="text-center text-[27px] font-semibold text-foreground"
              maxFontSizeMultiplier={1.35}
            >
              {current().title}
            </Text>
          )}
        </If>
        <Text
          class="min-h-[46px] max-w-[330px] self-center text-center text-base leading-[23px] text-muted-foreground"
          classList={{ "min-h-0": current().compact }}
        >
          {current().hint}
        </Text>
      </View>
      <ActionButton
        testID={ids.scan}
        label={current().scanLabel}
        accessibilityLabel={current().scanAccessibility}
        variant={current().valid ? "outline" : "primary"}
        minHeight={54}
        icon="qr"
        onPress={props.onScan}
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
            testID={ids.inviteField}
            class="min-h-[56px] w-full flex-row items-center gap-2 rounded-[15px] border bg-card pl-4 pr-1"
            classList={{
              "border-destructive": current().failed,
              "border-ring": !current().failed && current().valid,
              "border-input": !current().failed && !current().valid,
            }}
          >
            <Image src={iconData("link", MUTED_TONE)} class="size-5" accessible={false} />
            <Input
              testID={ids.invite}
              accessibilityLabel={current().codeLabel}
              placeholder={current().placeholder}
              autoComplete="off"
              autoCorrect={false}
              autoCapitalize="none"
              keyboardType="url"
              returnKeyType="go"
              maxLength={2048}
              value={current().invitation}
              onChange={({ value }) => props.onSetInvitation(value)}
              onSubmit={props.onConnect}
              class="min-h-[48px] min-w-0 flex-1 text-base text-foreground"
            />
            <If when={current().invitation.length > 0}>
              {() => (
                <View
                  testID={ids.clear}
                  role="button"
                  accessibilityLabel={t("clear_pairing_code_8f1c20")}
                  class="size-10 items-center justify-center rounded-xl"
                  onPress={props.onClearInvitation}
                >
                  <Image src={iconData("close", MUTED_TONE)} class="size-5" accessible={false} />
                </View>
              )}
            </If>
            <If when={current().invitation.length === 0}>
              {() => (
                <View
                  testID={ids.paste}
                  role="button"
                  accessibilityLabel={current().pasteShort}
                  class="size-10 items-center justify-center rounded-xl"
                  onPress={props.onPaste}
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
                  src={iconData(
                    current().failed ? "warning" : "check",
                    current().failed ? DANGER_TONE : ACCENT_TONE
                  )}
                  class="size-[18px]"
                  accessible={false}
                />
                <If when={current().failed}>
                  {() => (
                    <Text testID={ids.error} class="min-w-0 flex-1 text-sm text-destructive">
                      {current().error}
                    </Text>
                  )}
                </If>
                <If when={!current().failed}>
                  {() => (
                    <Text testID={ids.valid} class="min-w-0 flex-1 text-sm text-success">
                      {current().validLabel}
                    </Text>
                  )}
                </If>
              </View>
            )}
          </If>
        </View>
        <ActionButton
          testID={ids.connect}
          label={current().connectLabel}
          accessibilityHint={current().connectHint}
          variant={current().valid ? "primary" : "quiet"}
          onPress={props.onConnect}
        />
        {props.guide}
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
