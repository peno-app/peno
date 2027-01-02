import {
  Image,
  Scroll,
  Text,
  View,
  createMotion,
  reduceMotion,
  type Accessor,
} from "nsh";
import {
  PairingArt,
  Progress,
  type ProgressState,
} from "peno-mobile/native";
import { live } from "../../lib/live";
import {
  BUTTON_TONE,
  DANGER_TONE,
  INK_TONE,
  MUTED_TONE,
  iconData,
  rawIconData,
} from "../../lib/icons";

const state = live<ProgressState>(() => Progress.state());
const current = (): ProgressState | undefined => state();

/// Peno brand signal mark as an SVG data URI (artwork, not a UI icon).
const SIGNAL_MARK =
  "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'%3E%3Cpath d='M14.5 3.65A8.6 8.6 0 1 0 20.4 11' stroke='currentColor' stroke-linecap='round' stroke-width='2.3' fill='none'/%3E%3Ccircle cx='18.6' cy='6.24' r='2.42' fill='%23ff8001'/%3E%3C/svg%3E";

function Spinner(props: { size: number; reduceMotion: boolean }) {
  const spin = createMotion();
  if (!props.reduceMotion) {
    void spin.play("spin", { duration: 1000, iterations: "infinite" });
  }
  return (
    <View
      accessible={false}
      class="self-center"
      style={{ ...spin.style, width: props.size, height: props.size }}
    >
      <Image
        src={rawIconData(SIGNAL_MARK, INK_TONE)}
        class="size-full"
        accessible={false}
      />
    </View>
  );
}

function ProgressAction(props: {
  testID: string;
  label: string;
  accessibilityLabel?: string;
  accessibilityHint?: string;
  variant: "primary" | "quiet" | "ghost" | "danger";
  disabled?: boolean;
  expanded?: boolean;
  icon?: "update" | "check";
  onPress: () => void;
}) {
  return (
    <View
      testID={props.testID}
      role="button"
      accessibilityLabel={props.accessibilityLabel}
      accessibilityHint={props.accessibilityHint}
      accessibilityState={{ disabled: props.disabled, expanded: props.expanded }}
      class="w-full flex-row items-center justify-center gap-2 rounded-2xl px-4 py-2"
      classList={{
        "bg-primary": props.variant === "primary",
        "bg-muted": props.variant === "quiet",
        "bg-background": props.variant === "ghost",
        "bg-danger-bg": props.variant === "danger",
        "opacity-100": props.disabled === true,
      }}
      style={{ minHeight: 52 }}
      onPress={props.onPress}
    >
      {props.icon && (
        <Image
          src={iconData(props.icon, props.variant === "primary" ? BUTTON_TONE : MUTED_TONE)}
          class="size-5"
          accessible={false}
        />
      )}
      <Text
        class="text-base font-semibold text-center"
        classList={{
          "text-primary-foreground": props.variant === "primary",
          "text-destructive": props.variant === "danger",
          "text-foreground": props.variant !== "primary" && props.variant !== "danger",
        }}
      >
        {props.label}
      </Text>
    </View>
  );
}

function RecentActivity(props: { current: Accessor<ProgressState> }) {
  const current = props.current;
  return (
    <View class="w-full gap-2 rounded-2xl bg-side px-4 py-2">
      <View class="w-full flex-row items-center gap-2">
        <Text class="min-w-0 flex-1 text-base font-medium text-foreground">
          {current().diagTitle}
        </Text>
        <View
          testID="chat-reconnect-copy-log"
          role="button"
          accessibilityLabel={current().diagCopyLabel}
          accessibilityState={{ disabled: !current().diagCopyEnabled }}
          class="size-10 items-center justify-center rounded-lg"
          onPress={() => Progress.copyDiag()}
        >
          <Image
            src={iconData(current().diagCopied ? "check" : "copy", MUTED_TONE)}
            class="size-5"
            accessible={false}
          />
        </View>
      </View>
      <View class="h-px w-full bg-border" />
      <View class="w-full gap-2 pb-2">
        <If when={current().diagEntries.length === 0}>
          {() => <Text class="text-sm text-muted-foreground">{current().diagEmptyLabel}</Text>}
        </If>
        <Each of={current().diagEntries} key={(entry, index) => `${entry.time}-${index}`}>
          {(entry) => (
            <View class="w-full flex-row gap-3">
              <Text class="font-mono text-sm text-muted-foreground">{entry().time}</Text>
              <Text class="min-w-0 flex-1 text-sm text-foreground">
                {entry().event}
              </Text>
            </View>
          )}
        </Each>
      </View>
    </View>
  );
}

function ProgressContent(props: { current: Accessor<ProgressState> }) {
  const current = props.current;
  return (
    <Scroll class="w-full flex-1" keyboardDismissMode="on-drag">
      <View
        class="w-full max-w-[520px] self-center pb-[calc(env(safe-area-inset-bottom)+8px)]"
        style={{ paddingLeft: current().compact ? 16 : 24, paddingRight: current().compact ? 16 : 24 }}
      >
        <View class="w-full gap-8 pt-12" classList={{ "gap-4 pt-2": current().compact }}>
          <PairingArt />
          <If when={!current().reconnecting}>
            {() => (
              <>
                <View class="w-full gap-3" accessibilityLiveRegion="polite">
                  <Text role="header" class="text-center text-[27px] font-semibold text-foreground">
                    {current().title}
                  </Text>
                  <Text class="text-center text-base text-muted-foreground">
                    {current().hint}
                  </Text>
                </View>
                <If when={current().sasCode.length > 0}>
                  {() => (
                    <View class="w-full rounded-2xl bg-side py-6">
                      <Text
                        testID={current().verifying ? "chat-code" : "chat-waiting-code"}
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
                      <ProgressAction
                        testID="chat-confirm"
                        label={current().confirmLabel}
                        accessibilityLabel={current().confirmAccessibility}
                        accessibilityHint={current().confirmHint}
                        variant="primary"
                        icon="check"
                        onPress={() => Progress.confirm()}
                      />
                    )}
                  </If>
                  <If when={!current().verifying}>
                    {() => (
                      <View class="w-full py-6">
                        <Spinner
                          size={current().waiting ? 28 : 48}
                          reduceMotion={current().reduceMotion}
                        />
                      </View>
                    )}
                  </If>
                  <ProgressAction
                    testID="chat-cancel"
                    label={current().cancelLabel}
                    variant={current().verifying ? "ghost" : "quiet"}
                    onPress={() => Progress.cancel()}
                  />
                </View>
              </>
            )}
          </If>
          <If when={current().reconnecting}>
            {() => (
              <>
                <View class="w-full gap-2" accessibilityLiveRegion="polite">
                  <Text role="header" class="text-center text-[27px] font-semibold text-foreground">
                    {current().title}
                  </Text>
                  <Text
                    testID="chat-reconnect-reason"
                    class="text-center text-base text-muted-foreground"
                  >
                    {current().reconnectReason}
                  </Text>
                  <Text
                    testID="chat-reconnect-detail"
                    class="text-center text-sm text-muted-foreground"
                  >
                    {current().reconnectDetail}
                  </Text>
                </View>
                <If when={current().logOpen}>
                  {() => <RecentActivity current={current} />}
                </If>
                <If when={!current().logOpen}>
                  {() => (
                    <View class="w-full py-4">
                      <Spinner size={48} reduceMotion={current().reduceMotion} />
                    </View>
                  )}
                </If>
                <View class="w-full gap-2">
                  <ProgressAction
                    testID="chat-retry-now"
                    label={current().retryNowLabel}
                    variant={current().retryNowEnabled ? "primary" : "quiet"}
                    disabled={!current().retryNowEnabled}
                    icon="update"
                    onPress={() => Progress.retryNow()}
                  />
                  <ProgressAction
                    testID="chat-reconnect-log-toggle"
                    label={current().logToggleLabel}
                    variant="ghost"
                    expanded={current().logOpen}
                    onPress={() => Progress.toggleLog()}
                  />
                  <ProgressAction
                    testID="chat-forget"
                    label={current().forgetLabel}
                    variant="danger"
                    onPress={() => Progress.confirmForget()}
                  />
                </View>
              </>
            )}
          </If>
        </View>
      </View>
    </Scroll>
  );
}

/** The connecting, SAS verification and reconnecting states over the Rust bridge. */
export function ProgressScreen() {
  return (
    <If when={current()}>
      {() => <ProgressContent current={current as Accessor<ProgressState>} />}
    </If>
  );
}
