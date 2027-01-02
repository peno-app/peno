import { Image, Text, View, type HeaderItem } from "nsh";
import { Menu, MenuItem, MenuSeparator } from "nsh/base";
import type { MenuItem as NativeMenuItem } from "nsh/desktop";
import { Header, type HeaderState } from "peno-mobile/native";
import {
  DANGER_TONE,
  INK_TONE,
  MUTED_TONE,
  iconData,
  rawIconData,
  type IconName,
} from "../../lib/icons";
import { live } from "../../lib/live";

const state = live<HeaderState>(() => Header.state());

const SHEET = "bg-card rounded-t-[22px] px-4 pb-[calc(env(safe-area-inset-bottom)+16px)] pt-2";
const ITEM = "min-h-[64px] w-full flex-row items-center gap-[18px] rounded-[14px] px-4";
const MORE_ICON = rawIconData(
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><circle cx="5" cy="12" r="1.9"/><circle cx="12" cy="12" r="1.9"/><circle cx="19" cy="12" r="1.9"/></svg>',
  INK_TONE,
);

/** The conversation header's title and status, driven by the Rust session state. */
export function ConversationHeaderTitle() {
  const current = () => state();
  return (
    <View class="items-center min-w-0 gap-0.5">
      <Text class="truncate text-[17px] font-semibold text-foreground">{current()?.title}</Text>
      <View class="flex-row items-center gap-[5px]">
        <If when={current()?.showDot === true}>
          {() => (
            <View
              accessible={false}
              class="size-1.5 rounded-full"
              classList={{
                "bg-destructive": current()?.dotTone === "approval",
                "bg-brand": current()?.dotTone === "running",
                "bg-accent-ink": current()?.dotTone === "loading",
                "bg-muted-foreground": current()?.dotTone === "idle",
              }}
            />
          )}
        </If>
        <Text
          testID="chat-status"
          class="min-w-0 shrink truncate text-[13px]"
          classList={{
            "text-destructive": current()?.statusTone === "approval",
            "text-accent-ink":
              current()?.statusTone === "running" || current()?.statusTone === "loading",
            "text-muted-foreground": current()?.statusTone === "muted",
          }}
        >
          {current()?.status}
        </Text>
      </View>
    </View>
  );
}

function Action(props: {
  testID: string;
  label: string;
  icon: IconName;
  destructive?: boolean;
  disabled: boolean;
  onSelect: () => void;
}) {
  return (
    <MenuItem
      testID={props.testID}
      destructive={props.destructive}
      disabled={props.disabled}
      class={ITEM}
      onSelect={props.onSelect}
    >
      <Image
        src={iconData(props.icon, props.destructive ? DANGER_TONE : MUTED_TONE)}
        accessible={false}
        class="size-[21px] shrink-0"
      />
      <Text
        class={`min-w-0 flex-1 text-base font-medium ${
          props.destructive ? "text-destructive" : "text-foreground"
        }`}
      >
        {props.label}
      </Text>
    </MenuItem>
  );
}

/**
 * Native iOS trailing bar button: the system ellipsis with a UIMenu of session
 * actions (iOS 26 draws it in a Liquid Glass capsule). The `headerRight` slot
 * below stays as the fallback for platforms that do not draw native bar items.
 */
export function conversationHeaderItems(): HeaderItem[] {
  const current = state();
  if (!current?.menuVisible) return [];
  const disabled = current.disabled === true;
  const menu: NativeMenuItem[] = [
    {
      label: current.renameLabel ?? "",
      symbol: "pencil",
      disabled,
      onSelect: () => Header.rename(),
    },
    {
      label: current.pinLabel ?? "",
      symbol: "pin",
      disabled,
      onSelect: () => Header.pin(),
    },
    {
      label: current.archiveLabel ?? "",
      symbol: "archivebox",
      disabled,
      onSelect: () => Header.archive(),
    },
    { type: "separator" },
    {
      label: current.deleteLabel ?? "",
      symbol: "trash",
      destructive: true,
      disabled,
      onSelect: () => Header.delete(),
    },
  ];
  return [
    {
      key: "chat-more",
      symbol: "ellipsis.circle",
      label: current.moreLabel,
      menu,
    },
  ];
}

/** The conversation header's trailing session actions sheet (non-iOS fallback). */
export function ConversationHeaderRight() {
  const current = () => state();
  return (
    <If when={current()?.menuVisible === true}>
      {() => (
        <Menu
          testID="chat-actions-menu"
          presentation="sheet"
          grabber={true}
          popupClass={SHEET}
          backdropClass="bg-viewer/55"
          open={current()?.menuOpen === true}
          onOpenChange={(event: { open: boolean }) => Header.setMenuOpen(event.open)}
          trigger={
            <View
              testID="chat-more"
              role="button"
              accessibilityLabel={current()?.moreLabel}
              class="size-11 items-center justify-center rounded-full active:opacity-70"
            >
              <Image src={MORE_ICON} accessible={false} class="size-[21px]" />
            </View>
          }
        >
          <View class="w-full gap-1">
            <View class="flex-row items-center justify-between px-4 py-3">
              <Text role="header" class="text-lg font-semibold text-foreground">
                {current()?.menuTitle}
              </Text>
              <View
                testID="chat-actions-menu-close"
                role="button"
                accessibilityLabel={current()?.closeLabel}
                onPress={() => Header.setMenuOpen(false)}
                class="size-9 items-center justify-center rounded-full active:opacity-70"
              >
                <Image src={iconData("close", MUTED_TONE)} accessible={false} class="size-5" />
              </View>
            </View>
            <Action
              testID="chat-rename"
              label={current()?.renameLabel ?? ""}
              icon="edit"
              disabled={current()?.disabled === true}
              onSelect={() => Header.rename()}
            />
            <Action
              testID="chat-pin"
              label={current()?.pinLabel ?? ""}
              icon="pin"
              disabled={current()?.disabled === true}
              onSelect={() => Header.pin()}
            />
            <Action
              testID="chat-archive"
              label={current()?.archiveLabel ?? ""}
              icon="archive"
              disabled={current()?.disabled === true}
              onSelect={() => Header.archive()}
            />
            <MenuSeparator class="my-1 h-px w-full bg-border" />
            <Action
              testID="chat-delete"
              label={current()?.deleteLabel ?? ""}
              icon="trash"
              destructive
              disabled={current()?.disabled === true}
              onSelect={() => Header.delete()}
            />
          </View>
        </Menu>
      )}
    </If>
  );
}
