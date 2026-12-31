import { signal, Text, View } from "nsh";
import { Select as BaseSelect } from "nsh/base";
import { Icon } from "./Icon";
import { icons } from "./icons";

export type Option = { value: string; label: string };

/** A full-width outlined select. `optionTestID` names each row for tests. */
export function Select(props: {
  testID: string;
  label: string;
  value: string;
  options: Option[];
  optionTestID: (value: string) => string;
  emptyText: string;
  onChange: (value: string) => void;
}) {
  const open = signal(false);
  const current = () => props.options.find((option) => option.value === props.value)?.label ?? "";
  return (
    <BaseSelect
      items={props.options.map((option) => ({ value: option.value, title: option.label }))}
      value={props.value}
      open={open()}
      onOpenChange={(event) => open.set(event.open)}
      onChange={({ value }) => value !== null && props.onChange(value)}
      accessibilityLabel={props.label}
      class="w-full"
      itemClass="rounded-lg focus:bg-accent"
      popupClass="rounded-[14px] border border-border bg-popover p-1.5 shadow-md"
      empty={
        <View class="p-2.5">
          <Text class="text-[12.5px] text-muted-foreground">{props.emptyText}</Text>
        </View>
      }
      renderItem={(entry) => {
        const selected = () => entry.value === props.value;
        return (
          <View
            testID={props.optionTestID(entry.value)}
            class={`w-full flex-row items-center gap-2 rounded-lg p-2 hover:bg-foreground/6 active:opacity-70 ${
              selected() ? "bg-accent" : ""
            }`}
          >
            <Text class="truncate min-w-0 flex-1 text-[13px] font-medium text-foreground">
              {entry.title}
            </Text>
            <View class={selected() ? "opacity-100" : "opacity-0"}>
              <Icon svg={icons.check} tone="accent-ink" />
            </View>
          </View>
        );
      }}
      trigger={
        <View
          testID={props.testID}
          class="h-[38px] w-full min-w-0 flex-row items-center gap-2 rounded-[9px] border border-input bg-card px-3 hover:bg-muted/55 active:opacity-75"
        >
          <Text class="truncate min-w-0 flex-1 text-[13.5px] font-medium text-card-foreground">
            {current()}
          </Text>
          <Icon svg={open() ? icons.chevronUp : icons.chevronDown} size={14} tone="muted-foreground" />
        </View>
      }
    />
  );
}
