import { cleanup, effect, keymap, Scroll, signal, Text, View } from "nsh";
import { Button as BaseButton, Input, Popover, Tooltip } from "nsh/base";
import {
  Composer as ComposerBridge,
  type AddMenuState,
} from "peno/native";
import { tr } from "../../lib/i18n";
import { live } from "../../lib/live";
import { Icon, icons } from "../../ui";

const menu = live<AddMenuState>(() => ComposerBridge.addMenuState());

const PAPERCLIP_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48"/></svg>';
const SKILL_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 21.73a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73z"/><path d="M12 22V12"/><path d="m3.3 7 8.7 5 8.7-5"/><path d="m7.5 4.27 9 5.15"/></svg>';
const ARROW_LEFT_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 19-7-7 7-7"/><path d="M19 12H5"/></svg>';

const rowClass = (selected: boolean) =>
  `h-8 w-full flex-row items-center gap-2 rounded-lg px-2 transition-colors motion-reduce:transition-none focus-visible:outline-2 focus-visible:outline-ring ${
    selected ? "bg-accent" : "hover:bg-foreground/6"
  }`;

function RootRow(props: {
  testID: string;
  icon: string;
  label: string;
  detail: string;
  chevron: boolean;
  selected: boolean;
  onMouseMove: () => void;
  onPress: () => void;
}) {
  return (
    <BaseButton
      testID={props.testID}
      role="menuitem"
      accessibilityLabel={props.label}
      selected={props.selected}
      onMouseMove={() => props.onMouseMove()}
      onPress={props.onPress}
      class={rowClass(props.selected)}
    >
      <Icon svg={props.icon} size={14} tone="muted-foreground" />
      <Text class="min-w-0 flex-1 truncate text-xs font-medium text-foreground">
        {props.label}
      </Text>
      <If when={props.detail !== ""}>
        <Text class="flex-none text-xs text-muted-foreground">{props.detail}</Text>
      </If>
      <If when={props.chevron}>
        <Icon svg={icons.chevronRight} size={12} tone="muted-foreground" />
      </If>
    </BaseButton>
  );
}

function Picker() {
  const state = () => menu();
  const highlight = signal(0);
  const page = () => state()?.page ?? "root";
  const items = () => state()?.items ?? [];
  const title = () =>
    page() === "skills" ? tr("Skills", "技能") : tr("Commands", "命令");
  const placeholder = () =>
    page() === "skills" ? tr("Search skills…", "搜索技能…") : tr("Search commands…", "搜索命令…");
  return (
    <View class="w-full flex-col">
      <View class="w-full flex-row items-center gap-1.5 px-1.5 pt-1.5 pb-1">
        <BaseButton
          testID="add-menu-back"
          accessibilityLabel={tr("Back", "返回")}
          onPress={() => ComposerBridge.setAddMenuPage("root")}
          class="size-7 flex-none items-center justify-center rounded-md hover:bg-foreground/6 active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring"
        >
          <Icon svg={ARROW_LEFT_ICON} size={14} tone="muted-foreground" />
        </BaseButton>
        <Text class="min-w-0 flex-1 truncate text-xs font-semibold text-foreground">
          {title()}
        </Text>
      </View>
      <View class="w-full px-1.5 pb-1">
        <View class="h-[30px] w-full flex-row items-center rounded-[7px] border border-border/45 bg-background px-2">
          <Input
            testID="add-menu-search"
            autoFocus
            value={state()?.query ?? ""}
            placeholder={placeholder()}
            submitBehavior="submit"
            autoCapitalize="none"
            autoCorrect={false}
            onChange={({ value }: { value: string }) => {
              ComposerBridge.setAddMenuQuery(value);
              highlight.set(0);
            }}
            onSubmit={() => ComposerBridge.pickAddMenu(highlight())}
            class="h-[26px] w-full bg-transparent text-xs text-foreground"
          />
        </View>
      </View>
      <If
        when={(state()?.empty ?? null) === null}
        else={
          <View role="listbox" class="w-full px-2.5 py-2">
            <Text class="text-[13px] text-muted-foreground">{state()?.empty ?? ""}</Text>
          </View>
        }
      >
        <Scroll class="max-h-[240px] w-full">
          <View role="listbox" class="w-full flex-col gap-px p-1">
            <Each of={items()} key={(item) => `${item.group ?? ""}:${item.label}`}>
              {(item, index) => (
                <>
                  <If when={item().groupLabel !== null}>
                    <View
                      testID={`add-group-${item().group ?? ""}`}
                      class="h-5 items-center px-2"
                    >
                      <Text class="text-[10.5px] font-semibold text-muted-foreground">
                        {item().groupLabel ?? ""}
                      </Text>
                    </View>
                  </If>
                  <BaseButton
                    testID={`add-option-${index()}`}
                    accessibilityLabel={
                      item().detail === ""
                        ? item().label
                        : `${item().label} — ${item().detail}`
                    }
                    selected={index() === highlight()}
                    onMouseMove={() => highlight.set(index())}
                    onPress={() => ComposerBridge.pickAddMenu(index())}
                    class={rowClass(index() === highlight())}
                  >
                    <If when={item().skill}>
                      <Icon svg={SKILL_ICON} size={13} tone="muted-foreground" />
                    </If>
                    <Text class="flex-none truncate font-mono text-xs font-medium text-foreground">
                      {item().label}
                    </Text>
                    <Text class="min-w-0 flex-1 truncate text-[13px] text-muted-foreground">
                      {item().detail}
                    </Text>
                  </BaseButton>
                </>
              )}
            </Each>
          </View>
        </Scroll>
      </If>
    </View>
  );
}

/** The composer "+" menu for files, skills and commands. */
export function ComposerAddMenu() {
  const state = () => menu();
  const open = () => state()?.open ?? false;
  const page = () => state()?.page ?? "root";
  const highlight = signal(0);
  let lastKey = "";
  effect(() => {
    const key = `${open()}:${page()}`;
    if (key !== lastKey) {
      lastKey = key;
      highlight.set(0);
    }
  });
  effect(() => {
    if (!open()) return;
    const unbind = [
      keymap.bind(
        "escape",
        () => {
          const current = state();
          if (!current?.open) return;
          if (current.page === "root") ComposerBridge.setAddMenuOpen(false);
          else ComposerBridge.setAddMenuPage("root");
        },
        { when: "always" },
      ),
      keymap.bind(
        "down",
        () => {
          const current = state();
          if (!current?.open) return;
          const count = current.page === "root" ? 3 : current.items.length;
          if (count === 0) return;
          highlight.set((Math.min(highlight(), count - 1) + 1) % count);
        },
        { when: "always", repeat: true },
      ),
      keymap.bind(
        "up",
        () => {
          const current = state();
          if (!current?.open) return;
          const count = current.page === "root" ? 3 : current.items.length;
          if (count === 0) return;
          const index = Math.min(highlight(), count - 1);
          highlight.set(index === 0 ? count - 1 : index - 1);
        },
        { when: "always", repeat: true },
      ),
      keymap.bind(
        "enter",
        () => {
          const current = state();
          if (!current?.open) return;
          if (current.page === "root") {
            ComposerBridge.activateAddMenu(Math.min(highlight(), 2));
          } else if (current.items.length > 0) {
            ComposerBridge.pickAddMenu(Math.min(highlight(), current.items.length - 1));
          }
        },
        { when: "always" },
      ),
      keymap.bind(
        "tab",
        () => {
          const current = state();
          if (!current?.open || current.page === "root" || current.items.length === 0) return;
          ComposerBridge.pickAddMenu(Math.min(highlight(), current.items.length - 1));
        },
        { when: "always" },
      ),
    ];
    cleanup(() => unbind.forEach((remove) => remove()));
  });
  const selected = () => Math.min(highlight(), 2);
  return (
    <Popover
      open={open()}
      onOpenChange={(event) => ComposerBridge.setAddMenuOpen(event.open)}
      placement="top"
      align="start"
      offset={8}
      margin={8}
      closeOnEscape={false}
      onCancel={() => {
        const current = state();
        if (!current?.open) return;
        if (current.page === "root") ComposerBridge.setAddMenuOpen(false);
        else ComposerBridge.setAddMenuPage("root");
      }}
      popupClass="transition-opacity duration-150 motion-reduce:duration-0"
      popupStartingClass="opacity-0"
      popupEndingClass="opacity-0"
      trigger={
        <BaseButton
          testID="composer-add"
          accessibilityLabel={tr("Add to message", "添加到消息")}
          tooltip={
            <Tooltip
              class="rounded-[7px] border border-border bg-card px-[9px] py-1.5"
            >
              <Text class="text-[13px] text-foreground">
                {tr("Add to message", "添加到消息")}
              </Text>
            </Tooltip>
          }
          class={`size-8 flex-none items-center justify-center rounded-[8.3px] border transition-colors motion-reduce:transition-none active:opacity-75 focus-visible:outline-2 focus-visible:outline-ring ${
            open()
              ? "border-transparent bg-accent hover:border-input/85 hover:bg-accent"
              : "border-transparent bg-muted hover:border-input/85 hover:bg-border/60"
          }`}
        >
          <Icon svg={icons.plus} size={14} tone="foreground" />
        </BaseButton>
      }
    >
      <View
        testID="composer-add-panel"
        class={`flex-col rounded-2xl border border-border bg-popover shadow-md ${
          page() === "root" ? "w-[280px]" : "w-[400px]"
        }`}
      >
        <If when={page() === "root"} else={<Picker />}>
          <View role="menu" class="w-full flex-col gap-px p-1">
            <RootRow
              testID="add-menu-files"
              icon={PAPERCLIP_ICON}
              label={tr("Files or images…", "文件或图片…")}
              detail=""
              chevron={false}
              selected={selected() === 0}
              onMouseMove={() => highlight.set(0)}
              onPress={() => ComposerBridge.activateAddMenu(0)}
            />
            <View class="my-1 h-px w-full bg-border/35" />
            <RootRow
              testID="add-menu-skills"
              icon={SKILL_ICON}
              label={tr("Skills", "技能")}
              detail={(state()?.skillsCount ?? 0) > 0 ? String(state()?.skillsCount ?? 0) : ""}
              chevron
              selected={selected() === 1}
              onMouseMove={() => highlight.set(1)}
              onPress={() => ComposerBridge.activateAddMenu(1)}
            />
            <RootRow
              testID="add-menu-commands"
              icon={icons.terminal}
              label={tr("Commands", "命令")}
              detail=""
              chevron
              selected={selected() === 2}
              onMouseMove={() => highlight.set(2)}
              onPress={() => ComposerBridge.activateAddMenu(2)}
            />
          </View>
        </If>
      </View>
    </Popover>
  );
}
