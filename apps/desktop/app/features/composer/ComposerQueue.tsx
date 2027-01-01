import { t } from "nsh/i18n";
import { Scroll, signal, Text, View } from "nsh";
import { Button as BaseButton, Tooltip } from "nsh/base";
import { Composer as ComposerBridge, type ComposerState } from "peno/native";
import { live } from "../../lib/live";
import { Icon, icons } from "../../ui";

const composer = live<ComposerState>(() => ComposerBridge.state());

const CLOCK_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg>';
const PAPERCLIP_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48"/></svg>';

function Tip(props: { label: () => string; children: any }) {
  return (
    <View
      class="flex-none"
      tooltip={
        <Tooltip
          placement="top"
          offset={6}
          class="rounded-[7px] border border-border bg-card px-[9px] py-1.5"
        >
          <Text class="text-xs text-foreground">{props.label()}</Text>
        </Tooltip>
      }
    >
      {props.children}
    </View>
  );
}

/** Queued follow-ups shown above the composer. */
export function ComposerQueue() {
  const state = () => composer()?.queue;
  const showAll = signal(false);
  const expandedLong = signal<string[]>([]);
  const visible = () => {
    const items = state()?.items ?? [];
    return showAll() ? items : items.slice(0, 3);
  };
  const isExpanded = (id: string) => expandedLong().includes(id);
  const toggleLong = (id: string) => {
    const current = expandedLong();
    expandedLong.set(
      current.includes(id) ? current.filter((value) => value !== id) : [...current, id],
    );
  };
  return (
    <View
      testID="composer-queue"
      class="w-full flex-col gap-1.5 rounded-xl bg-muted px-4 py-2"
    >
      <View class="w-full flex-row items-center justify-between gap-2">
        <View
          testID="composer-queued"
          role="status"
          accessibilityLiveRegion="polite"
          class="min-w-0 flex-row items-center gap-3"
        >
          <Icon svg={CLOCK_ICON} size={17} tone="muted-foreground" />
          <Text class="flex-none text-xs font-semibold text-muted-foreground">
            {t("queued_count_df7364", { count: state()?.total ?? 0 })}
          </Text>
          <Text class="truncate text-[11px] text-muted-foreground/80">
            {state()?.paused
              ? t("queue_paused_after_stopping_a9779b")
              : state()?.idle
                ? t("ready_to_send_2e0f50")
                : t("after_this_turn_192b70")}
          </Text>
        </View>
        <If when={(state()?.total ?? 0) > 3}>
          <BaseButton
            testID="composer-queue-toggle"
            accessibilityLabel={
              showAll()
                ? t("show_fewer_cd6b7b")
                : t("show_all_count_queued_116501", { count: state()?.total ?? 0 })
            }
            onPress={() => showAll.set(!showAll())}
            class="h-6 flex-none items-center justify-center rounded-md px-1.5 transition-colors motion-reduce:transition-none hover:bg-foreground/6 active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring"
          >
            <Text class="text-xs font-medium text-muted-foreground">
              {showAll()
                ? t("show_fewer_cd6b7b")
                : t("show_all_count_queued_116501", { count: state()?.total ?? 0 })}
            </Text>
          </BaseButton>
        </If>
      </View>
      <If when={state()?.paused}>
        <View class="w-full flex-row items-center justify-between gap-2">
          <Text class="text-[11.5px] text-muted-foreground">
            {t("queue_paused_after_stopping_d9f4eb")}
          </Text>
          <BaseButton
            testID="composer-queue-resume"
            accessibilityLabel={t("resume_4f32ec")}
            disabled={state()?.readOnly ?? false}
            onPress={() => ComposerBridge.resumeQueue()}
            class="h-6 flex-none items-center justify-center rounded-md border border-input/70 bg-card px-1.5 transition-colors motion-reduce:transition-none hover:bg-muted active:opacity-70 disabled:opacity-50 focus-visible:outline-2 focus-visible:outline-ring"
          >
            <Text class="text-xs font-medium text-foreground">{t("resume_4f32ec")}</Text>
          </BaseButton>
        </View>
      </If>
      <Scroll testID="composer-queue-scroll" class="max-h-[196px] w-full">
        <Each of={visible()} key={(item) => String(item.id)}>
          {(item, index) => {
            const id = () => String(item().id);
            const expanded = () => isExpanded(id());
            const steerName = () => state()?.steerLabel ?? "";
            return (
              <View
                testID={`composer-queue-item-${index()}`}
                class="group w-full flex-row items-start gap-2 rounded-[8px] px-1 py-[3px] hover:bg-foreground/4"
              >
                <View class="min-w-0 flex-1 flex-col gap-0.5">
                  <If when={item().text !== ""}>
                    <View class="w-full flex-col gap-px">
                      <Text
                        class={`w-full select-text text-xs leading-[17px] text-foreground ${
                          item().isLong && !expanded() ? "max-h-[34px] overflow-hidden" : ""
                        }`}
                      >
                        {item().text}
                      </Text>
                      <If when={item().isLong}>
                        <BaseButton
                          testID={`composer-queue-expand-${index()}`}
                          accessibilityLabel={
                            expanded()
                              ? t("show_less_a5a63d")
                              : t("show_more_8c4bd0")
                          }
                          onPress={() => toggleLong(id())}
                          class="h-6 flex-none items-center justify-center self-start rounded-md px-1.5 hover:bg-foreground/6 active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring"
                        >
                          <Text class="text-xs font-medium text-muted-foreground">
                            {expanded()
                              ? t("show_less_a5a63d")
                              : t("show_more_8c4bd0")}
                          </Text>
                        </BaseButton>
                      </If>
                    </View>
                  </If>
                  <If when={item().attachmentLabel !== ""}>
                    <View class="min-w-0 w-full flex-row items-center gap-1">
                      <Icon svg={PAPERCLIP_ICON} size={11} tone="muted-foreground" />
                      <View class="min-w-0 flex-1">
                        <Text class="w-full truncate text-[10.5px] text-muted-foreground">
                          {item().attachmentLabel}
                        </Text>
                      </View>
                    </View>
                  </If>
                </View>
                <If when={!(state()?.readOnly ?? false)}>
                  <View class="flex-none flex-row items-center gap-0.5 pt-px">
                    <If when={state()?.idle}>
                      <Tip
                        label={() =>
                          t("send_this_queued_message_now_3151ad")
                        }
                      >
                        <BaseButton
                          testID={`composer-queue-steer-${index()}`}
                          accessibilityLabel={t("send_now_09ebbf")}
                          onPress={() => ComposerBridge.promoteQueued(item().id)}
                          class="h-6 items-center justify-center rounded-md px-1.5 hover:bg-foreground/6 active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring"
                        >
                          <Text class="text-xs font-medium text-muted-foreground">
                            {t("send_now_09ebbf")}
                          </Text>
                        </BaseButton>
                      </Tip>
                    </If>
                    <If
                      when={
                        !(state()?.idle ?? true) &&
                        ((state()?.canSteer ?? false) || item().steering)
                      }
                    >
                      <If
                        when={item().steering}
                        else={
                          <Tip label={() => state()?.steerHint ?? ""}>
                            <BaseButton
                              testID={`composer-queue-steer-${index()}`}
                              accessibilityLabel={steerName()}
                              disabled={state()?.paused ?? false}
                              onPress={() => ComposerBridge.promoteQueued(item().id)}
                              class="h-6 items-center justify-center rounded-md px-1.5 hover:bg-foreground/6 active:opacity-70 disabled:opacity-50 focus-visible:outline-2 focus-visible:outline-ring"
                            >
                              <Text class="text-xs font-medium text-muted-foreground">
                                {steerName()}
                              </Text>
                            </BaseButton>
                          </Tip>
                        }
                      >
                        <BaseButton
                          testID={`composer-queue-steer-${index()}`}
                          accessibilityLabel={t("steering_755585")}
                          disabled
                          class="h-6 items-center justify-center rounded-md px-1.5 disabled:opacity-50"
                        >
                          <Text class="text-xs font-medium text-muted-foreground">
                            {t("steering_755585")}
                          </Text>
                        </BaseButton>
                      </If>
                    </If>
                    <If when={!item().steering}>
                      <View class="flex-none flex-row items-center gap-0.5 opacity-55 transition-opacity motion-reduce:transition-none group-hover:opacity-100 group-focus-within:opacity-100">
                        <Tip label={() => t("edit_in_composer_07afa9")}>
                          <BaseButton
                            testID={`composer-queue-edit-${index()}`}
                            accessibilityLabel={t("edit_in_composer_07afa9")}
                            onPress={() => ComposerBridge.withdrawQueued(item().id)}
                            class="size-6 items-center justify-center rounded-md hover:bg-foreground/6 active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring"
                          >
                            <Icon svg={icons.pencil} size={13} tone="muted-foreground" />
                          </BaseButton>
                        </Tip>
                        <Tip label={() => t("remove_from_queue_7006dd")}>
                          <BaseButton
                            testID={`composer-queue-remove-${index()}`}
                            accessibilityLabel={t("remove_from_queue_7006dd")}
                            onPress={() => ComposerBridge.removeQueued(item().id)}
                            class="size-6 items-center justify-center rounded-md hover:bg-foreground/6 active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring"
                          >
                            <Icon svg={icons.close} size={13} tone="muted-foreground" />
                          </BaseButton>
                        </Tip>
                      </View>
                    </If>
                  </View>
                </If>
              </View>
            );
          }}
        </Each>
      </Scroll>
    </View>
  );
}
