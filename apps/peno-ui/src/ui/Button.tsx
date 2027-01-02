import { Text } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon, type IconTone } from "./Icon";

export type ButtonVariant = "primary" | "secondary" | "outline" | "danger" | "ghost";
export type ButtonSize = "sm" | "md";

const variants: Record<ButtonVariant, { box: string; label: string }> = {
  primary: { box: "border-transparent bg-primary hover:opacity-88", label: "text-primary-foreground" },
  secondary: { box: "border-transparent bg-foreground/6 hover:bg-foreground/10", label: "text-foreground" },
  outline: { box: "border-input/70 bg-card hover:bg-muted", label: "text-foreground" },
  danger: { box: "border-transparent bg-danger-bg hover:bg-destructive/18", label: "text-danger-ink" },
  ghost: { box: "border-transparent hover:bg-foreground/6", label: "text-muted-foreground" },
};

const iconTones: Record<ButtonVariant, IconTone> = {
  primary: "primary-foreground",
  secondary: "foreground",
  outline: "foreground",
  danger: "danger-ink",
  ghost: "muted-foreground",
};

const sizes: Record<ButtonSize, { box: string; label: string }> = {
  sm: { box: "h-7 px-2.5", label: "text-xs" },
  md: { box: "h-8 px-3", label: "text-[13px]" },
};

export function Button(props: {
  testID?: string;
  variant?: ButtonVariant;
  size?: ButtonSize;
  disabled?: boolean;
  /** Defaults to the visible label. */
  accessibilityLabel?: string;
  /** A leading glyph. */
  icon?: string;
  onPress: () => void;
  children: string;
}) {
  const variant = () => variants[props.variant ?? "secondary"];
  const size = () => sizes[props.size ?? "md"];
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={props.accessibilityLabel ?? props.children}
      disabled={props.disabled ?? false}
      onPress={() => props.onPress()}
      class={`flex-row items-center justify-center gap-[7px] rounded-lg border transition-colors motion-reduce:transition-none active:opacity-70 disabled:opacity-50 focus-visible:outline-2 focus-visible:outline-ring ${size().box} ${variant().box}`}
      style={{ borderCurve: "continuous" }}
    >
      <If when={props.icon}>
        {(svg) => <Icon svg={svg()} size={14} tone={iconTones[props.variant ?? "secondary"]} />}
      </If>
      <Text class={`font-medium ${size().label} ${variant().label}`}>{props.children}</Text>
    </BaseButton>
  );
}
