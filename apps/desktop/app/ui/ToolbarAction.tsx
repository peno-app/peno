import { Text, View } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "../../../peno-ui/src/ui/Icon.tsx";

/** Toolbar actions keep their accessible label when a narrow header hides the text. */
export function ToolbarAction(props: {
  testID: string;
  icon: string;
  label: string;
  accessibilityLabel?: string;
  compact?: boolean;
  primary?: boolean;
  disabled?: boolean;
  busy?: boolean;
  expanded?: boolean;
  spinning?: boolean;
  onPress?: () => void;
}) {
  const tone = () => {
    if (props.primary) return "border-transparent bg-primary hover:opacity-90";
    if (props.expanded) return "border-transparent bg-accent";
    return "border-input bg-card hover:bg-muted";
  };
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={props.accessibilityLabel ?? props.label}
      disabled={props.disabled ?? false}
      busy={props.busy ?? false}
      expanded={props.expanded ?? null}
      onPress={() => props.onPress?.()}
      class={`min-h-[34px] flex-row items-center justify-center gap-2 rounded-[9px] border px-3 transition-colors motion-reduce:transition-none active:opacity-75 disabled:opacity-50 focus-visible:outline-2 focus-visible:outline-ring ${tone()}`}
    >
      <View class={props.spinning ? "animate-spin motion-reduce:animate-none" : ""}>
        <Icon svg={props.icon} tone={props.primary ? "primary-foreground" : props.expanded ? "accent-ink" : "foreground"} />
      </View>
      <Text
        class={`text-[13px] font-medium ${props.compact ? "hidden" : ""} ${props.primary ? "text-primary-foreground" : props.expanded ? "text-accent-ink" : "text-foreground"}`}
      >
        {props.label}
      </Text>
    </BaseButton>
  );
}
