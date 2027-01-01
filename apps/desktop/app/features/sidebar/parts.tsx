import { Text, View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { tr } from "../../lib/i18n";
import { Button, Icon, icons } from "../../ui";

/** A navigation row of the directory pane. */
export function Row(props: {
  testID: string;
  label: string;
  selected?: boolean;
  /** Draws the eye to a row that is not selected. */
  highlighted?: boolean;
  onPress: () => void;
  children: JSX.Element;
}) {
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={props.label}
      accessibilityState={{ selected: props.selected ?? false }}
      onPress={() => props.onPress()}
      class={`h-9 w-full flex-row items-center gap-2 rounded-[10px] px-2.5 transition-colors motion-reduce:transition-none active:bg-foreground/12 focus-visible:outline-2 focus-visible:outline-ring ${
        props.selected ? "bg-sidebar-accent" : props.highlighted ? "bg-secondary" : "hover:bg-foreground/6"
      }`}
      style={{ borderCurve: "continuous" }}
    >
      {props.children}
    </BaseButton>
  );
}

export function SectionHeader(props: { title: string; children?: JSX.Element }) {
  return (
    <View class="w-full flex-row items-center gap-1 px-4 py-2">
      <Text class="flex-1 text-[13px] font-medium text-muted-foreground">{props.title}</Text>
      {props.children}
    </View>
  );
}

export function resultCount(count: number): string {
  return tr(count === 1 ? "1 result" : `${count} results`, `${count} 条结果`);
}

export function SearchEmpty(props: { hint: string; onClear: () => void }) {
  return (
    <View testID="sidebar-search-empty" class="items-center gap-4 px-4 pt-16 pb-8">
      <Icon svg={icons.search} size={27} tone="muted-foreground" />
      <Text class="text-base font-medium text-sidebar-foreground">{tr("No matches", "没有匹配的结果")}</Text>
      <Text class="text-center text-sm leading-[21px] text-muted-foreground">{props.hint}</Text>
      <Button testID="sidebar-search-empty-clear" variant="outline" onPress={props.onClear}>
        {tr("Clear search", "清除搜索")}
      </Button>
    </View>
  );
}
