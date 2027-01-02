import { Text, View } from "nsh";
import { Radio, RadioGroup } from "nsh/base";
import { Icon } from "./Icon";

export type Segment<T extends string> = { value: T; testID: string; label: string; icon?: string };

/** A segmented radio control. */
export function Segmented<T extends string>(props: {
  label: string;
  value: T;
  options: Segment<T>[];
  onChange: (value: T) => void;
}) {
  return (
    <RadioGroup
      axis="horizontal"
      accessibilityLabel={props.label}
      class="w-full flex-row gap-[3px] rounded-[13px] border border-border bg-muted p-1"
    >
      <Each of={props.options} key={(option) => option.value}>
        {(option) => {
          const selected = () => props.value === option().value;
          return (
            <Radio
              testID={option().testID}
              checked={selected()}
              accessibilityLabel={`${props.label}: ${option().label}`}
              onChange={({ checked }) => checked && props.onChange(option().value)}
              class={`flex-1 flex-row items-center justify-center gap-1.5 rounded-[9px] border px-2.5 py-2 hover:opacity-85 active:opacity-65 focus-visible:outline-2 focus-visible:outline-ring ${
                selected() ? "border-border bg-card" : "border-transparent"
              }`}
            >
              <If when={option().icon}>
                {(icon) => <Icon svg={icon()} size={14} tone={selected() ? "foreground" : "muted-foreground"} />}
              </If>
              <Text class={`text-[12.5px] font-medium ${selected() ? "text-foreground" : "text-muted-foreground"}`}>
                {option().label}
              </Text>
            </Radio>
          );
        }}
      </Each>
    </RadioGroup>
  );
}
