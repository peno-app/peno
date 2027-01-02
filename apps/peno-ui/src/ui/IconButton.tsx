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
  /** A filled button for a pane's main action. */
  variant?: "quiet" | "primary";
  /** Fits inside a field. */
  compact?: boolean;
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
        class={`items-center justify-center active:opacity-65 disabled:opacity-50 focus-visible:outline-2 focus-visible:outline-ring ${
          props.compact ? "size-6 rounded-md" : "size-[34px] rounded-[10px]"
        } ${props.variant === "primary" ? "bg-primary hover:opacity-90" : "hover:bg-foreground/8"}`}
      >
        <View class={props.spinning ? "animate-spin motion-reduce:animate-none" : ""}>
          <Icon
            svg={props.icon}
            size={props.compact ? 14 : 18}
            tone={props.variant === "primary" ? "primary-foreground" : "muted-foreground"}
          />
        </View>
      </Button>
    </View>
  );
}
