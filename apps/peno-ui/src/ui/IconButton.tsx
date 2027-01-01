import { Text, View } from "nsh";
import { Button, Tooltip } from "nsh/base";
import { Icon } from "./Icon";

export function IconButton(props: {
  testID: string;
  label: string;
  icon: string;
  disabled?: boolean;
  /** Turns the glyph while work runs. */
  spinning?: boolean;
  /** Shows the label on hover. */
  tooltip?: boolean;
  onPress: () => void;
}) {
  return (
    <View
      tooltip={
        props.tooltip ? (
          <Tooltip class="rounded-lg border border-border bg-card px-[9px] py-1.5">
            <Text class="text-[13px] text-foreground">{props.label}</Text>
          </Tooltip>
        ) : undefined
      }
    >
      <Button
        testID={props.testID}
        accessibilityLabel={props.label}
        disabled={props.disabled ?? false}
        onPress={() => props.onPress()}
        class="size-[34px] items-center justify-center rounded-[10px] hover:bg-foreground/8 active:opacity-65 disabled:opacity-50 focus-visible:outline-2 focus-visible:outline-ring"
      >
        <View class={props.spinning ? "animate-spin motion-reduce:animate-none" : ""}>
          <Icon svg={props.icon} size={18} tone="muted-foreground" />
        </View>
      </Button>
    </View>
  );
}
