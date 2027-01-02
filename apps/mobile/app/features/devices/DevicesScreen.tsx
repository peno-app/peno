import { Image, Scroll, Text, View, type Accessor, type JSX } from "nsh";
import { Devices, type DesktopCardView, type DevicesState } from "peno-mobile/native";
import { t } from "nsh/i18n";
import { live } from "../../lib/live";
import { AddDesktopSheet } from "./AddDesktopSheet";
import { VoiceLanguageSheetScreen } from "./VoiceLanguageSheet";
import {
  ACCENT_TONE,
  DANGER_TONE,
  INK_TONE,
  MUTED_TONE,
  iconData,
} from "../../lib/icons";

const state = live<DevicesState>(() => Devices.state());

function Divider() {
  return <View class="h-px ms-[52px] me-4 bg-border" />;
}

function SettingsGroup(props: { title: string; children?: JSX.Element }) {
  return (
    <View class="w-full gap-3">
      <Text role="header" class="px-1 text-lg font-semibold text-foreground">
        {props.title}
      </Text>
      <View class="w-full overflow-hidden rounded-2xl border border-border bg-surface-subtle">
        {props.children}
      </View>
    </View>
  );
}

function toneClass(tone: string): string {
  switch (tone) {
    case "success":
      return "text-success";
    case "warning":
      return "text-warning";
    case "destructive":
      return "text-destructive";
    case "accent-ink":
      return "text-accent-ink";
    default:
      return "text-muted-foreground";
  }
}

function DesktopCard(props: { desktop: Accessor<DesktopCardView> }) {
  const desktop = props.desktop;
  return (
    <View class="w-full">
      <View class="flex-row items-center pe-4">
        <View
          testID={desktop().testId}
          role="button"
          accessibilityLabel={desktop().accessibilityLabel}
          accessibilityState={{ disabled: desktop().disabled }}
          class="min-h-[85px] min-w-0 flex-1 flex-row items-center gap-[14px] rounded-xl ps-[14px] pe-1 py-3"
          classList={{ "bg-accent": desktop().active }}
          onPress={() => Devices.selectDesktop(desktop().id)}
        >
          <View
            accessible={false}
            class="size-[42px] shrink-0 items-center justify-center rounded-xl"
            classList={{ "bg-accent": desktop().active, "bg-muted": !desktop().active }}
          >
            <Image
              src={iconData("monitor", desktop().active ? ACCENT_TONE : MUTED_TONE)}
              class="size-[22px]"
              accessible={false}
            />
          </View>
          <View class="min-w-0 flex-1 gap-1">
            <Text class="line-clamp-2 text-base font-medium text-foreground">
              {desktop().label}
            </Text>
            <View class="flex-row flex-wrap items-center">
              <Text
                class="text-sm"
                classList={{
                  "text-success": desktop().online,
                  "text-muted-foreground": !desktop().online,
                }}
              >
                {desktop().detail}
              </Text>
              {desktop().latencyMs != null && (
                <>
                  <Text
                    class="text-sm"
                    classList={{
                      "text-success": desktop().online,
                      "text-muted-foreground": !desktop().online,
                    }}
                  >
                    {" · "}
                  </Text>
                  <Text
                    testID={`desktop-latency-${desktop().id}`}
                    class="text-sm font-medium"
                    classList={{
                      "text-success": desktop().latencyTone === "success",
                      "text-warning": desktop().latencyTone === "warning",
                      "text-destructive": desktop().latencyTone === "destructive",
                      "text-muted-foreground": desktop().latencyTone === "muted-foreground",
                    }}
                  >
                    {desktop().latencyLabel}
                  </Text>
                </>
              )}
            </View>
          </View>
        </View>
        <View
          testID={desktop().aliasTestId}
          role="button"
          accessibilityLabel={desktop().aliasAccessibilityLabel}
          class="min-w-[48px] justify-center rounded-xl px-2 py-2"
          onPress={() => Devices.renameDesktopAlias(desktop().id)}
        >
          <Text class="text-sm font-medium text-accent-ink">{desktop().aliasButtonLabel}</Text>
        </View>
        <Image
          src={iconData(desktop().trailing === "check" ? "check" : "chevron", MUTED_TONE)}
          class="size-[18px] shrink-0"
          accessible={false}
        />
      </View>
      <View class="h-px ms-[68px] me-4 bg-border" />
    </View>
  );
}

function DeviceNameRow(props: { current: Accessor<DevicesState> }) {
  const current = props.current;
  return (
    <View
      testID="device-name-row"
      role="button"
      accessibilityLabel={current().deviceNameAccessibility}
      class="min-h-[64px] w-full flex-row items-center gap-4 px-4 py-3"
      onPress={() => Devices.renameDeviceName()}
    >
      <Image src={iconData("phone", INK_TONE)} class="size-5" accessible={false} />
      <View class="min-w-0 flex-1 flex-row flex-wrap items-center justify-between gap-x-2">
        <Text class="text-base font-medium text-foreground">{current().deviceNameTitle}</Text>
        <Text testID="device-name-value" class="text-sm text-muted-foreground">
          {current().deviceName}
        </Text>
      </View>
      <Image src={iconData("chevron", MUTED_TONE)} class="size-[18px]" accessible={false} />
    </View>
  );
}

function NotificationRows(props: { current: Accessor<DevicesState> }) {
  const current = props.current;
  return (
    <View class="w-full">
      <View class="min-h-[64px] flex-row items-center gap-4 px-4 py-3">
        <Image src={iconData("bell", INK_TONE)} class="size-5" accessible={false} />
        <View class="min-w-0 flex-1 flex-row flex-wrap items-center justify-between gap-x-2">
          <Text class="text-base font-medium text-foreground">
            {current().approvalNotifications}
          </Text>
          <Text class={`text-sm font-medium ${toneClass(current().notificationTone)}`}>
            {current().notifications}
          </Text>
        </View>
      </View>
      {current().notificationsDefault && (
        <>
          <Divider />
          <View
            testID="enable-notices"
            role="button"
            class="ps-[52px] pe-4 py-2"
            onPress={() => Devices.checkPermission()}
          >
            <Text class="text-base text-accent-ink">{current().enableNotices}</Text>
          </View>
        </>
      )}
      {current().settingsAvailable && (
        <>
          <Divider />
          <View
            testID="notification-settings"
            role="button"
            class="min-h-[60px] flex-row items-center gap-4 px-4 py-2"
            onPress={() => Devices.openAppSettings()}
          >
            <Image src={iconData("settings", INK_TONE)} class="size-5" accessible={false} />
            <Text class="min-w-0 flex-1 text-base font-medium text-foreground">
              {current().openSystemSettings}
            </Text>
            <Image src={iconData("external", MUTED_TONE)} class="size-[18px]" accessible={false} />
          </View>
        </>
      )}
    </View>
  );
}

function VoiceLanguageRow(props: { current: Accessor<DevicesState> }) {
  const current = props.current;
  return (
    <View
      testID="voice-lang-row"
      role="button"
      accessibilityLabel={current().voiceLanguageAccessibility}
      class="min-h-[56px] w-full flex-row items-center gap-4 rounded-xl px-4 py-2"
      classList={{ "bg-muted": current().voiceLanguageSheetOpen }}
      onPress={() => Devices.setVoiceLanguageSheetOpen(true)}
    >
      <Image src={iconData("mic", INK_TONE)} class="size-5" accessible={false} />
      <View class="min-w-0 flex-1 flex-row flex-wrap items-center justify-between gap-x-2">
        <Text class="text-base font-medium text-foreground">{current().voiceLanguageTitle}</Text>
        <Text class="text-sm text-muted-foreground">{current().voiceLanguageLabel}</Text>
      </View>
      <Image src={iconData("chevron", MUTED_TONE)} class="size-[18px]" accessible={false} />
    </View>
  );
}

function AboutRows(props: { current: Accessor<DevicesState> }) {
  const current = props.current;
  return (
    <View class="w-full">
      <View testID="about-version" class="min-h-[60px] flex-row items-center gap-4 px-4 py-3">
        <Image src={iconData("update", INK_TONE)} class="size-5" accessible={false} />
        <View class="min-w-0 flex-1">
          <Text class="text-base font-medium text-foreground">{current().aboutTitle}</Text>
          <Text class="text-sm text-muted-foreground">{current().version}</Text>
        </View>
      </View>
      {current().androidUpdate && (
        <>
          <Divider />
          <View
            testID="update-check"
            role="button"
            class="min-h-[60px] w-full flex-row items-center gap-4 px-4 py-3"
            onPress={() => Devices.checkUpdates()}
          >
            <Image src={iconData("update", ACCENT_TONE)} class="size-5" accessible={false} />
            <View class="min-w-0 flex-1">
              <Text class="text-base font-medium text-accent-ink">{current().checkUpdates}</Text>
              <Text class="text-sm text-muted-foreground">{current().checkUpdatesHint}</Text>
            </View>
          </View>
        </>
      )}
    </View>
  );
}

function UnpairFooter(props: { current: Accessor<DevicesState> }) {
  const current = props.current;
  return (
    <View class="w-full max-w-[620px] shrink-0 bg-background pl-[calc(env(safe-area-inset-left)+20px)] pr-[calc(env(safe-area-inset-right)+20px)] pb-[calc(env(safe-area-inset-bottom)+16px)]">
      <View class="mb-4 h-px bg-border" />
      <View
        testID="chat-disconnect"
        role="button"
        accessibilityLabel={current().unpairAccessibility}
        class="min-h-[48px] flex-row items-center gap-3 rounded-xl px-4 py-3"
        onPress={() => Devices.confirmForget()}
      >
        <Image src={iconData("unpair", DANGER_TONE)} class="size-5" accessible={false} />
        <Text class="text-base font-medium text-destructive">{current().unpairLabel}</Text>
      </View>
    </View>
  );
}

/** The My desktops / settings route, over the Rust devices bridge. */
export function DevicesScreen() {
  const current = () => state();
  return (
    <View class="flex-1 w-full items-center bg-background">
      <View class="w-full flex-1 max-w-[620px]">
        <Scroll testID="devices-scroll" class="flex-1 w-full" keyboardDismissMode="on-drag">
          <View class="w-full gap-6 pt-6 pb-[calc(env(safe-area-inset-bottom)+24px)] pl-[calc(env(safe-area-inset-left)+18px)] pr-[calc(env(safe-area-inset-right)+18px)]">
            <SettingsGroup title={current()?.thisPhone ?? t("this_phone_7b9e12")}>
              <If when={current()}>
                {() => <DeviceNameRow current={current as Accessor<DevicesState>} />}
              </If>
            </SettingsGroup>
            <SettingsGroup title={current()?.pairedComputers ?? t("paired_computers_1e6b7d")}>
              <Each of={current()?.desktops ?? []} key={(desktop) => desktop.id}>
                {(desktop) => <DesktopCard desktop={desktop} />}
              </Each>
              <View
                testID="desktop-add"
                role="button"
                accessibilityState={{ disabled: current()?.addDisabled ?? false }}
                class="min-h-[60px] w-full flex-row items-center gap-3 px-4 py-2"
                onPress={() => Devices.openAdd()}
              >
                <View class="w-10 items-center">
                  <Image src={iconData("plus", ACCENT_TONE)} class="size-[22px]" accessible={false} />
                </View>
                <Text class="min-w-0 flex-1 text-base font-medium text-accent-ink">
                  {current()?.addDesktop ?? "Add desktop…"}
                </Text>
              </View>
            </SettingsGroup>
            <View class="w-full gap-3">
              <SettingsGroup
                title={current()?.approvalNotifications ?? t("approval_notifications_c4e2a1")}
              >
                <If when={current()}>
                  {() => <NotificationRows current={current as Accessor<DevicesState>} />}
                </If>
              </SettingsGroup>
              <If when={current()?.notificationHelp}>
                {(help) => <Text class="px-1 text-sm text-muted-foreground">{help()}</Text>}
              </If>
              <If when={current()?.pushStatus}>
                {(status) => <Text class="px-1 text-sm text-muted-foreground">{status()}</Text>}
              </If>
            </View>
            <If when={current()}>
              {() => <VoiceLanguageRow current={current as Accessor<DevicesState>} />}
            </If>
            <SettingsGroup title={current()?.aboutTitle ?? t("about_b9c1f4")}>
              <If when={current()}>
                {() => <AboutRows current={current as Accessor<DevicesState>} />}
              </If>
            </SettingsGroup>
            <If when={current()?.error}>
              {(error) => (
                <View class="w-full rounded-xl bg-danger-bg p-3">
                  <Text class="text-sm text-danger-ink">{error()}</Text>
                </View>
              )}
            </If>
          </View>
        </Scroll>
      </View>
      <If when={current()?.hasActiveDevice}>
        {() => <UnpairFooter current={current as Accessor<DevicesState>} />}
      </If>
      <AddDesktopSheet />
      <VoiceLanguageSheetScreen />
    </View>
  );
}
