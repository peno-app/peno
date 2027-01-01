import {
  cleanup,
  computed,
  effect,
  Image,
  keymap,
  Overlay,
  Scroll,
  signal,
  Text,
  View,
  type InputRef,
  type JSX,
  type ScrollRef,
  type ViewRef,
} from "nsh";
import { Button as BaseButton, Input } from "nsh/base";
import {
  Composer as ComposerBridge,
  type AddMenuItem,
  type ComposerAttachment,
  type ComposerState,
} from "peno/native";
import { tr } from "../../lib/i18n";
import { live } from "../../lib/live";
import { Icon } from "../../ui";

const composer = live<ComposerState>(() => ComposerBridge.state());

const SKILL_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 21.73a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73z"/><path d="M12 22V12"/><path d="m3.3 7 8.7 5 8.7-5"/><path d="m7.5 4.27 9 5.15"/></svg>';
const FILE_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/></svg>';

interface DroppedPayload {
  name: string;
  mime: string;
  data: Uint8Array;
}

async function readDropped(files: File[]): Promise<DroppedPayload[]> {
  const payloads: DroppedPayload[] = [];
  for (const file of files) {
    const bytes = await file.bytes();
    payloads.push({ name: file.name, mime: file.type, data: bytes });
  }
  return payloads;
}

function AttachmentChip(props: { attachment: ComposerAttachment }) {
  const attachment = () => props.attachment;
  return (
    <View
      testID={`attachment-chip-${attachment().id}`}
      class="flex-row items-center gap-1.5 rounded-lg border border-border bg-background p-1 pr-1.5"
    >
      <If
        when={attachment().image && attachment().preview !== null}
        else={
          <View class="size-11 flex-none items-center justify-center rounded-md bg-muted">
            <Icon svg={FILE_ICON} size={14} tone="muted-foreground" />
          </View>
        }
      >
        <BaseButton
          testID={`attachment-preview-${attachment().id}`}
          accessibilityLabel={`${tr("Preview image", "预览图片")} ${attachment().name}`}
          onPress={() => ComposerBridge.previewAttachment(attachment().id)}
          class="size-11 flex-none overflow-hidden rounded-lg hover:opacity-92 active:opacity-75 focus-visible:outline-2 focus-visible:outline-ring"
        >
          <Image
            src={attachment().preview ?? ""}
            accessibilityLabel={attachment().name}
            class="size-full object-cover"
          />
        </BaseButton>
      </If>
      <View class="flex-col">
        <Text class="max-w-[120px] truncate text-[11px] text-foreground">
          {attachment().name}
        </Text>
        <Text class="text-[10px] text-muted-foreground">{attachment().size}</Text>
      </View>
      <BaseButton
        testID={`attachment-remove-${attachment().id}`}
        accessibilityLabel={`${tr("Remove attachment", "移除附件")} ${attachment().name}`}
        onPress={() => ComposerBridge.removeAttachment(attachment().id)}
        class="size-6 flex-none items-center justify-center rounded-md hover:bg-foreground/6 active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring"
      >
        <Text class="text-[13px] text-muted-foreground">×</Text>
      </BaseButton>
    </View>
  );
}

function TriggerRows(props: { items: AddMenuItem[]; highlight: number }) {
  return (
    <View role="listbox" class="w-full flex-col gap-px p-1">
      <Each of={props.items} key={(item) => `${item.group ?? ""}:${item.label}`}>
        {(item, index) => (
          <>
            <If when={item().groupLabel !== null}>
              <View
                testID={`trigger-group-${item().group ?? ""}`}
                class="h-5 items-center px-2"
              >
                <Text class="text-[10.5px] font-semibold text-muted-foreground">
                  {item().groupLabel ?? ""}
                </Text>
              </View>
            </If>
            <BaseButton
              testID={`trigger-option-${index()}`}
              accessibilityLabel={
                item().detail === ""
                  ? item().label
                  : `${item().label} — ${item().detail}`
              }
              selected={index() === props.highlight}
              onPress={() => ComposerBridge.pickTrigger(index())}
              class={`h-8 w-full flex-row items-center gap-2 rounded-lg px-2 transition-colors motion-reduce:transition-none focus-visible:outline-2 focus-visible:outline-ring ${
                index() === props.highlight ? "bg-accent" : "hover:bg-foreground/6"
              }`}
            >
              <If when={item().skill}>
                <Icon svg={SKILL_ICON} size={13} tone="muted-foreground" />
              </If>
              <Text class="flex-none truncate font-mono text-xs font-medium text-foreground">
                {item().label}
              </Text>
              <Text class="min-w-0 flex-1 truncate text-[11px] text-muted-foreground">
                {item().detail}
              </Text>
            </BaseButton>
          </>
        )}
      </Each>
    </View>
  );
}

const focusGeneration = computed(() => composer()?.focusGeneration ?? 0);
const focusCaret = computed(() => composer()?.focusCaret ?? 0);
const escapeActive = computed(() => {
  const current = composer();
  return Boolean(current?.voiceActive) || current?.trigger !== null && current?.trigger !== undefined;
});
const triggerItems = computed(() => composer()?.trigger?.items ?? []);
const triggerHighlight = computed(() => composer()?.trigger?.highlight ?? 0);

function triggerMenuHeight(items: AddMenuItem[]): number {
  let y = 4;
  let placed = false;
  let lastGroup = "";
  for (const item of items) {
    if (item.groupLabel !== null) {
      if (placed) y += 1;
      y += 20;
      placed = true;
      lastGroup = item.group ?? "";
    }
    if (placed) y += 1;
    y += 32;
    placed = true;
  }
  void lastGroup;
  return items.length === 0 ? 0 : y + 4;
}

function triggerRowOffset(items: AddMenuItem[], index: number): { top: number; bottom: number } {
  let y = 4;
  let placed = false;
  for (let current = 0; current <= index && current < items.length; current += 1) {
    const item = items[current];
    if (item.groupLabel !== null) {
      if (placed) y += 1;
      y += 20;
      placed = true;
    }
    if (placed) y += 1;
    const top = y;
    y += 32;
    placed = true;
    if (current === index) return { top, bottom: y };
  }
  return { top: 0, bottom: 0 };
}

/** Composer card: drop target, attachments, input, inline suggestions and controls. */
export function ComposerInputArea(props: { children?: JSX.Element }) {
  const state = () => composer();
  const height = signal(0);
  const scrollOffset = signal(0);
  let input: InputRef | undefined;
  let cardRef: ViewRef | undefined;
  let scrollRef: ScrollRef | undefined;
  let lastFocus = 0;

  effect(() => {
    const generation = focusGeneration();
    if (generation === lastFocus) return;
    lastFocus = generation;
    const caret = focusCaret();
    input?.focus();
    input?.setSelection(caret);
  });

  effect(() => {
    const bindings = [
      keymap.bind("mod+enter", () => ComposerBridge.submitOppositeMode(), {
        when: "always",
        overFocused: true,
      }),
      keymap.bind("mod+shift+enter", () => ComposerBridge.promoteFirstQueued(), {
        when: "always",
        overFocused: true,
      }),
    ];
    cleanup(() => bindings.forEach((unbind) => unbind()));
  });

  effect(() => {
    if (!escapeActive()) return;
    const unbind = keymap.bind(
      "escape",
      () => {
        const current = state();
        if (current?.voiceActive) ComposerBridge.cancelVoice();
        else if (current?.trigger) ComposerBridge.dismissTrigger();
      },
      { when: "always" },
    );
    cleanup(unbind);
  });

  effect(() => {
    const items = triggerItems();
    if (items.length === 0) return;
    const unbind = [
      keymap.bind("down", () => ComposerBridge.moveTrigger(true), {
        when: "always",
        repeat: true,
      }),
      keymap.bind("up", () => ComposerBridge.moveTrigger(false), {
        when: "always",
        repeat: true,
      }),
      keymap.bind(
        "tab",
        () => {
          const trigger = state()?.trigger;
          if (trigger && trigger.items.length > 0) {
            ComposerBridge.pickTrigger(trigger.highlight);
          }
        },
        { when: "always" },
      ),
    ];
    cleanup(() => unbind.forEach((remove) => remove()));
  });

  effect(() => {
    const items = triggerItems();
    const highlight = triggerHighlight();
    if (items.length === 0) return;
    const content = triggerMenuHeight(items);
    const viewport = Math.min(content, 240);
    const index = Math.min(highlight, items.length - 1);
    const { top, bottom } = triggerRowOffset(items, index);
    const offset = scrollOffset();
    let target = offset;
    if (top < offset) target = top;
    else if (bottom > offset + viewport) target = bottom - viewport;
    const maxOffset = Math.max(content - viewport, 0);
    const clamped = Math.min(Math.max(target, 0), maxOffset);
    if (Math.abs(clamped - offset) > 0.5) {
      scrollOffset.set(clamped);
      scrollRef?.scrollTo({ y: clamped, animated: false });
    }
  });

  const dropLabel = () => {
    const current = state();
    if (current?.dropLabel !== null && current?.dropLabel !== undefined) {
      return current.dropLabel;
    }
    return current?.dropActive
      ? tr("Drop files here to attach them", "将文件拖到此处以添加附件")
      : null;
  };
  const borderClass = () =>
    dropLabel() !== null
      ? "border-brand"
      : state()?.voiceActive
        ? "border-brand/55"
        : "border-input/85";

  return (
    <View
      testID="composer-card"
      ref={cardRef}
      class={`w-full flex-col rounded-[20px] border bg-card transition-colors duration-180 ease-out motion-reduce:duration-0 focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-ring ${borderClass()}`}
      style={{ borderCurve: "continuous" }}
      onFileDragEnter={(event) =>
        ComposerBridge.dragEnter(event.uris, event.links)
      }
      onFileDragLeave={() => ComposerBridge.dragLeave()}
      onFileDrop={(event) => {
        const files = event.files
          .map((entry) => entry.file)
          .filter((file): file is File => file !== null);
        const tooLarge = event.files
          .filter((entry) => entry.status === "tooLarge")
          .map((entry) => entry.name);
        if (files.length === 0) {
          ComposerBridge.dropFiles(event.uris, event.links, event.files.length > 0, [], tooLarge);
          return;
        }
        void readDropped(files).then((payloads) =>
          ComposerBridge.dropFiles(event.uris, event.links, true, payloads, tooLarge),
        );
      }}
    >
      <View class="w-full flex-col">
        <If when={dropLabel() !== null}>
          <View class="w-full px-4 pt-2">
            <View class="w-full rounded-lg border border-brand/60 bg-accent px-2.5 py-2">
              <Text class="text-xs text-foreground">{dropLabel() ?? ""}</Text>
            </View>
          </View>
        </If>
        <If when={(state()?.attachments.length ?? 0) > 0}>
          <View
            testID="composer-attachments"
            class="w-full flex-row flex-wrap items-center gap-1.5 px-4 pt-2"
          >
            <Each of={state()?.attachments ?? []} key={(attachment) => String(attachment.id)}>
              {(attachment) => <AttachmentChip attachment={attachment()} />}
            </Each>
          </View>
        </If>
        <If when={state()?.notice !== null && state()?.notice !== undefined}>
          <View class="w-full px-4 pt-2">
            <Text
              role="alert"
              accessibilityLiveRegion="assertive"
              class="w-full text-[11px] text-destructive"
            >
              {state()?.notice ?? ""}
            </Text>
          </View>
        </If>
        <View
          testID="composer-input-area"
          accessible={false}
          class="w-full cursor-text px-[21px] pt-[18px] pb-[20px]"
          onPress={() => input?.focus()}
        >
          <Input
            ref={input}
            testID="composer-input"
            value={state()?.draft ?? ""}
            accessibilityValue={{ text: state()?.draft ?? "" }}
            accessibilityLabel={state()?.inputLabel ?? ""}
            placeholder={state()?.placeholder ?? ""}
            multiline
            submitBehavior="submit"
            autoCapitalize="none"
            autoCorrect={false}
            onChange={(event) => ComposerBridge.setDraft(event.value)}
            onSelectionChange={(event) => ComposerBridge.setCaret(event.end)}
            onSubmit={({ text }) => ComposerBridge.submitText(text)}
            onContentSizeChange={(event) => height.set(event.size.height)}
            onPaste={(event) => {
              const uris = event.uris;
              const tooLarge = event.tooLarge.map((file) => file.name);
              const files = event.files;
              if (files.length === 0) {
                ComposerBridge.pasteFiles(uris, tooLarge, []);
                return;
              }
              void readDropped(files).then((payloads) =>
                ComposerBridge.pasteFiles(uris, tooLarge, payloads),
              );
            }}
            class="w-full bg-transparent text-base text-foreground"
            style={{ height: Math.min(Math.max(height(), 22), 180) }}
          />
        </View>
      </View>
      {props.children}
      <If
        when={state()?.trigger !== null && state()?.trigger !== undefined}
      >
        <Overlay
          testID="composer-trigger-menu"
          anchor={cardRef}
          placement="top"
          align="start"
          offset={8}
          margin={8}
          class="w-[400px] flex-col rounded-xl border border-border/55 bg-card shadow-md"
          onCancel={() => ComposerBridge.dismissTrigger()}
          onPressOutside={() => ComposerBridge.dismissTrigger()}
        >
          <If
            when={(state()?.trigger?.items.length ?? 0) > 0}
            else={
              <View role="listbox" class="w-full px-2.5 py-2">
                <Text class="text-[11.5px] text-muted-foreground">
                  {state()?.trigger?.empty ?? ""}
                </Text>
              </View>
            }
          >
            <Scroll
              ref={scrollRef}
              class="max-h-[240px] w-full"
              onScroll={(event) => scrollOffset.set(event.offset.y)}
            >
              <TriggerRows
                items={state()?.trigger?.items ?? []}
                highlight={state()?.trigger?.highlight ?? 0}
              />
            </Scroll>
          </If>
        </Overlay>
      </If>
    </View>
  );
}
