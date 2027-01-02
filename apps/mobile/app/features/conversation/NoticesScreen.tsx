import { Image, Scroll, Text, View, windowSize, type Accessor } from "nsh";
import { Progress } from "nsh/base";
import {
  Notices,
  type ApprovalView,
  type AttachmentCardView,
  type AttachmentStripView,
  type NoticesState,
  type QueuedItemView,
  type QueuedView,
} from "peno-mobile/native";
import { live } from "../../lib/live";
import { ACCENT_TONE, DANGER_TONE, INK_TONE, MUTED_TONE, iconData, rawIconData } from "../../lib/icons";

const state = live<NoticesState>(() => Notices.state());

const SHIELD_ICON = rawIconData(
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1zM9 12l2 2 4-4"/></svg>',
  ACCENT_TONE,
);

function Approval(props: { approval: Accessor<ApprovalView> }) {
  const approval = () => props.approval();
  const disabled = () => approval().disabled;
  const action = (testID: string, label: string, decision: string, kind: string) => (
    <View
      testID={testID}
      role="button"
      accessibilityLabel={label}
      disabled={disabled()}
      onPress={() => void Notices.respond(decision)}
      class="min-h-[44px] items-center justify-center rounded-[14px] px-2 py-2 active:opacity-80"
      classList={{
        "bg-primary flex-1": kind === "allow_once",
        "bg-danger-bg flex-1": kind === "deny",
        "w-full": kind === "allow_always",
        "opacity-50": disabled(),
      }}
    >
      <Text
        class="text-center text-base font-medium"
        classList={{
          "text-primary-foreground": kind === "allow_once",
          "text-destructive": kind === "deny",
          "text-muted-foreground": kind === "allow_always",
        }}
      >
        {label}
      </Text>
    </View>
  );
  return (
    <View
      testID="chat-approval-panel"
      class="mx-0.5 gap-2 rounded-[20px] border-[1.5px] border-accent-line bg-card px-4 pb-2 pt-4"
    >
      <View class="flex-row items-center gap-3 pb-2">
        <Image src={SHIELD_ICON} accessible={false} class="size-[22px]" />
        <Text
          role="header"
          accessibilityLiveRegion="polite"
          class="min-w-0 flex-1 text-[17px] font-semibold text-foreground"
        >
          {approval().title}
        </Text>
      </View>
      <View testID="chat-approval-summary" class="mb-2 w-full rounded-[10px] bg-side px-3 py-3">
        <Text class="font-mono text-sm leading-[21px] text-foreground">{approval().summary}</Text>
      </View>
      <View class="w-full flex-row gap-[10px]">
        {action("chat-deny", approval().denyLabel, "deny", "deny")}
        {action("chat-allow-once", approval().allowOnceLabel, "allow_once", "allow_once")}
      </View>
      <If when={approval().allowAlways}>
        {() => action("chat-allow-always", approval().allowAlwaysLabel, "allow_always", "allow_always")}
      </If>
    </View>
  );
}

function QueueAction(props: {
  testID: string;
  label: string;
  accessibilityLabel: string;
  disabled: boolean;
  onPress: () => void;
}) {
  return (
    <View
      testID={props.testID}
      role="button"
      accessibilityLabel={props.accessibilityLabel}
      disabled={props.disabled}
      onPress={props.onPress}
      class="min-h-[48px] items-center justify-center rounded-[14px] bg-muted px-3 active:opacity-80"
      classList={{ "opacity-50": props.disabled }}
    >
      <Text class="text-sm font-medium text-foreground">{props.label}</Text>
    </View>
  );
}

function QueuedRow(props: { item: Accessor<QueuedItemView> }) {
  const item = () => props.item();
  const disabled = () => state()?.approval?.disabled ?? false;
  return (
    <View class="w-full gap-1">
      <View class="w-full flex-row gap-2">
        <View class="mt-2 size-1 shrink-0 rounded-full bg-accent-ink" />
        <Text class="min-w-0 flex-1 text-[15px] leading-5 text-foreground">{item().text}</Text>
      </View>
      <If when={item().attachmentsLabel !== ""}>
        {() => (
          <Text class="w-full pl-3 text-sm text-muted-foreground">{item().attachmentsLabel}</Text>
        )}
      </If>
      <If when={item().key !== ""}>
        {() => (
          <View testID={`chat-queue-actions-${item().id}`} class="w-full flex-row flex-wrap items-center gap-1 pl-3">
            <If when={item().steering}>
              {() => (
                <Text
                  testID={`chat-queue-steering-${item().id}`}
                  class="text-sm font-medium text-muted-foreground"
                >
                  {item().steeringLabel}
                </Text>
              )}
            </If>
            <If when={!item().steering}>
              {() => (
                <View class="flex-row flex-wrap items-center gap-1">
                  <If when={item().editable}>
                    {() => (
                      <QueueAction
                        testID={`chat-queue-edit-${item().id}`}
                        label={item().editLabel}
                        accessibilityLabel={item().editAccessibility}
                        disabled={disabled()}
                        onPress={() => void Notices.withdrawQueued(item().id)}
                      />
                    )}
                  </If>
                  <If when={item().canSend}>
                    {() => (
                      <QueueAction
                        testID={`chat-queue-send-${item().id}`}
                        label={item().sendLabel}
                        accessibilityLabel={item().sendAccessibility}
                        disabled={disabled() || item().sendDisabled}
                        onPress={() => void Notices.promoteQueued(item().id)}
                      />
                    )}
                  </If>
                  <QueueAction
                    testID={`chat-queue-remove-${item().id}`}
                    label={item().removeLabel}
                    accessibilityLabel={item().removeAccessibility}
                    disabled={disabled()}
                    onPress={() => void Notices.removeQueued(item().id)}
                  />
                </View>
              )}
            </If>
          </View>
        )}
      </If>
    </View>
  );
}

function QueuedPanel(props: { queued: Accessor<QueuedView> }) {
  const queued = () => props.queued();
  return (
    <View testID="chat-queued" class="w-full gap-2 rounded-[22px] bg-side px-4 py-3">
      <View class="flex-row items-center gap-2">
        <Image src={iconData("clock", ACCENT_TONE)} accessible={false} class="size-5" />
        <Text accessibilityLiveRegion="polite" class="flex-1 text-sm font-medium text-foreground">
          {queued().title}
        </Text>
      </View>
      <Text class="text-sm text-muted-foreground">{queued().hint}</Text>
      <If when={queued().paused}>
        {() => (
          <View testID="chat-queue-paused" class="w-full flex-row items-center justify-between gap-2">
            <Text class="min-w-0 flex-1 text-sm text-muted-foreground">{queued().pausedHint}</Text>
            <QueueAction
              testID="chat-queue-resume"
              label={queued().resumeLabel}
              accessibilityLabel={queued().resumeLabel}
              disabled={false}
              onPress={() => void Notices.resumeQueue()}
            />
          </View>
        )}
      </If>
      <Each of={queued().items} key={(item) => item.key}>
        {(item) => <QueuedRow item={item} />}
      </Each>
    </View>
  );
}

function AttachmentStrip(props: { attachments: Accessor<AttachmentStripView> }) {
  const attachments = () => props.attachments();
  return (
    <View testID="chat-attachments" class="w-full gap-1 rounded-[22px] bg-side p-3">
      <Scroll horizontal class="h-[68px] w-full">
        <View class="flex-row gap-3">
          <Each of={attachments().cards} key={(card, index) => `${index}`}>
            {(card, index) => (
              <AttachmentDraftCard
                file={card}
                index={index()}
                disabled={state()?.approval?.disabled ?? false}
              />
            )}
          </Each>
        </View>
      </Scroll>
      <If when={attachments().uploadProgress != null}>
        {() => (
          <Progress
            testID="chat-upload-progress"
            accessibilityLabel={attachments().uploadLabel}
            value={attachments().uploadProgress ?? 0}
            class="w-full"
          />
        )}
      </If>
    </View>
  );
}

function AttachmentDraftCard(props: {
  file: Accessor<AttachmentCardView>;
  index: number;
  disabled: boolean;
}) {
  const file = () => props.file();
  return (
    <View class="w-[224px] flex-row items-center gap-2">
      <View
        testID="chat-attachment-preview"
        role="button"
        accessibilityLabel={file().label}
        onPress={() => void Notices.openAttachment(props.index)}
        class="w-[224px] max-w-full flex-row items-center gap-2 rounded-[18px] bg-card p-2 active:opacity-70"
      >
        <If when={file().image != null}>
          {() => (
            <Image
              testID="chat-draft-image"
              src={file().image ?? ""}
              class="size-[68px] shrink-0 rounded-[14px] object-cover"
            />
          )}
        </If>
        <If when={file().image == null}>
          {() => (
            <View class="size-12 shrink-0 items-center justify-center rounded-[14px] bg-muted">
              <Image src={iconData("file", ACCENT_TONE)} accessible={false} class="size-[22px]" />
            </View>
          )}
        </If>
        <View class="min-w-0 flex-1 gap-0.5">
          <Text class="truncate text-[15px] font-medium text-foreground">{file().name}</Text>
          <Text class="text-sm text-muted-foreground">{file().size}</Text>
        </View>
      </View>
      <View
        testID={`chat-attachment-remove-${file().id}`}
        role="button"
        accessibilityLabel={file().removeLabel}
        disabled={props.disabled}
        onPress={() => void Notices.removeAttachment(Number(file().id))}
        class="size-12 shrink-0 items-center justify-center rounded-full active:opacity-70"
      >
        <Image src={iconData("close", MUTED_TONE)} accessible={false} class="size-4" />
      </View>
    </View>
  );
}

export function NoticesScreen() {
  const current = () => state();
  return (
    <Scroll
      testID="chat-notices"
      class="w-full shrink min-h-0"
      style={{ minHeight: 1, maxHeight: Math.max(96, windowSize().height * 0.46) }}
    >
      <View class="w-full gap-3">
        <If when={current()?.queued != null}>
          {() => <QueuedPanel queued={() => current()!.queued!} />}
        </If>
        <If when={current()?.approval != null}>
          {() => <Approval approval={() => current()!.approval!} />}
        </If>
        <If when={(current()?.error ?? "") !== ""}>
          {() => (
            <View class="my-1 w-full rounded-[12px] border border-danger-ink/16 bg-danger-bg px-3 py-2">
              <Text testID="chat-error" class="text-[13.5px] leading-[19px] text-destructive">
                {current()?.error}
              </Text>
            </View>
          )}
        </If>
        <If when={(current()?.readOnlyTitle ?? "") !== ""}>
          {() => (
            <View testID="chat-read-only" class="mx-1 gap-3 rounded-[18px] bg-side p-4">
              <View class="flex-row items-center gap-3">
                <Image src={iconData("eye", MUTED_TONE)} accessible={false} class="size-5" />
                <Text class="text-base font-medium text-foreground">
                  {current()?.readOnlyTitle}
                </Text>
              </View>
              <Text class="text-[15px] leading-5 text-muted-foreground">
                {current()?.readOnlyDetail}
              </Text>
            </View>
          )}
        </If>
        <If when={current()?.writable === true}>
          {() => (
            <View class="w-full gap-3">
              <If when={(current()?.permissionNotice ?? "") !== ""}>
                {() => (
                  <View
                    role={current()?.permissionDetails === true ? "button" : undefined}
                    testID={current()?.permissionDetails === true ? "chat-permission-details" : undefined}
                    accessibilityHint={current()?.permissionDetails === true ? current()?.permissionHint : undefined}
                    onPress={
                      current()?.permissionDetails === true
                        ? () => void Notices.openPermissionDetails()
                        : undefined
                    }
                    class="min-h-[72px] w-full flex-row items-center gap-3 rounded-[22px] bg-accent px-4 py-3"
                  >
                    <Image src={SHIELD_ICON} accessible={false} class="size-5" />
                    <Text
                      testID="chat-permission-notice"
                      accessibilityLiveRegion="polite"
                      class="min-w-0 flex-1 text-[15px] leading-5 text-foreground"
                    >
                      {current()?.permissionNotice}
                    </Text>
                  </View>
                )}
              </If>
              <If when={current()?.attachments != null}>
                {() => <AttachmentStrip attachments={() => current()!.attachments!} />}
              </If>
              <If when={(current()?.fileStatus ?? "") !== ""}>
                {() => (
                  <Text accessibilityLiveRegion="polite" class="text-sm text-muted-foreground">
                    {current()?.fileStatus}
                  </Text>
                )}
              </If>
              <If when={(current()?.voiceNotice ?? "") !== ""}>
                {() => (
                  <View
                    testID="chat-voice-notice"
                    accessibilityLiveRegion="polite"
                    class="min-h-[72px] w-full flex-row items-center gap-3 rounded-[22px] px-4 py-3"
                    classList={{
                      "bg-danger-bg": current()?.voiceDenied === true,
                      "bg-side": current()?.voiceDenied !== true,
                    }}
                  >
                    <Image
                      src={iconData("mic", current()?.voiceDenied === true ? DANGER_TONE : MUTED_TONE)}
                      accessible={false}
                      class="size-5"
                    />
                    <Text class="min-w-0 flex-1 text-[15px] leading-5 text-foreground">
                      {current()?.voiceNotice}
                    </Text>
                    <If when={current()?.voiceDenied === true}>
                      {() => (
                        <View
                          testID="chat-voice-open-settings"
                          role="button"
                          accessibilityLabel={current()?.voiceSettingsLabel ?? ""}
                          onPress={() => void Notices.openVoiceSettings()}
                          class="items-center justify-center px-1 active:opacity-70"
                        >
                          <Text class="text-sm font-medium text-destructive">
                            {current()?.voiceSettingsLabel}
                          </Text>
                        </View>
                      )}
                    </If>
                  </View>
                )}
              </If>
            </View>
          )}
        </If>
      </View>
    </Scroll>
  );
}
