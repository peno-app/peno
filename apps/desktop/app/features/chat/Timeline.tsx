import { t } from "nsh/i18n";
import { computed, List, signal, Text, View, type ListRef } from "nsh";
import { Chat, type RowMeta, type RowView, type TimelineIndex } from "peno/native";
import { live } from "../../lib/live";
import { share } from "../../lib/share";
import { Icon, icons } from "../../ui";
import { TimelineRow } from "./RowParts";

const pushed = live<TimelineIndex>(() => Chat.rows());
// Unchanged rows keep their identity, so a delta to one item updates one row.
const index = computed<TimelineIndex | undefined>((previous) => {
  const next = pushed();
  return next && share(previous, next);
});

const rowCache = new Map<string, () => RowView | undefined>();
function rowState(key: string): () => RowView | undefined {
  let read = rowCache.get(key);
  if (!read) {
    const source = live<RowView>(() => Chat.row(key));
    read = () => source();
    rowCache.set(key, read);
  }
  return read;
}

/** Same 92% / 792px centred column the composer and pre-migration timeline use. */
const CHAT_COLUMN = "w-[92%] max-w-[792px] min-w-0 self-center";

function Cell(props: { meta: RowMeta }) {
  const read = () => rowState(props.meta.key);
  return (
    <View class="w-full">
      <View class={CHAT_COLUMN}>
        <TimelineRow meta={props.meta} view={read()()} />
      </View>
    </View>
  );
}

function Pending(props: { label: string }) {
  return (
    <View testID="assistant-pending" class="w-full py-1">
      <View role="status" accessibilityLiveRegion="polite" class={`${CHAT_COLUMN} flex-row items-center gap-2 px-1 py-1`}>
        <View class="flex-row items-center gap-[3px]">
          <View class="size-1 rounded-full bg-brand-accent opacity-70" />
          <View class="size-1 rounded-full bg-brand-accent" />
          <View class="size-1 rounded-full bg-brand-accent opacity-70" />
        </View>
        <Text class="text-[13px] text-muted-foreground">{props.label || t("thinking_d03829")}</Text>
      </View>
    </View>
  );
}

const FOLLOW_THRESHOLD = 120;

export function Timeline() {
  const atEnd = signal(true);
  let list: ListRef | undefined;
  const rows = () => index()?.rows ?? [];
  const pending = () => index()?.pending ?? false;
  return (
    <View class="relative min-h-0 w-full flex-1 flex-col">
      <List<RowMeta>
        testID="conversation-timeline"
        each={rows()}
        keyExtractor={(item) => item.key}
        estimatedItemSize={96}
        initialScrollAtEnd
        maintainVisibleContentPosition={{ autoscrollToBottomThreshold: FOLLOW_THRESHOLD }}
        ref={(node) => {
          list = node;
        }}
        onScroll={(event) => {
          const distance =
            event.contentSize.height - (event.offset.y + event.size.height);
          atEnd.set(distance <= FOLLOW_THRESHOLD);
        }}
        footer={pending() ? <Pending label={index()?.pendingLabel ?? ""} /> : undefined}
        empty={
          <View class="w-full items-center gap-2 pt-20">
            <Text class="text-[15px] font-semibold text-foreground">
              {t("start_a_new_conversation_5f2f70")}
            </Text>
            <Text class="text-[13px] text-muted-foreground">
              {t("send_a_message_below_to_start_the_conversation_ee4644")}
            </Text>
          </View>
        }
        class="min-h-0 w-full flex-1"
      >
        {(item) => <Cell meta={item()} />}
      </List>
      <If when={!atEnd()}>
        <View class="absolute bottom-2.5 left-0 right-0 flex-row justify-center" style={{ pointerEvents: "none" }}>
          <View
            role="button"
            accessibilityLabel={t("jump_to_latest_message_12631f")}
            onPress={() => list?.scrollToEnd()}
            class="pointer-events-auto flex-row items-center gap-[5px] rounded-lg border border-border bg-card px-3 py-1.5 shadow-sm hover:bg-accent active:opacity-70"
          >
            <Icon svg={icons.chevronDown} size={14} tone="accent-ink" />
            <Text class="text-xs text-card-foreground">{t("jump_to_latest_a1db53")}</Text>
          </View>
        </View>
      </If>
    </View>
  );
}
