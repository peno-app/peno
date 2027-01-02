import { Icon as NshIcon } from "nsh-icon";
import type { Tokens } from "nsh";

export type IconTone = keyof Tokens;

/** A Lucide (or currentColor SVG) icon tinted with a theme token. */
export function Icon(props: {
  icon?: string;
  /** Legacy alias for `icon`; kept for dynamic icon strings from Rust bridges. */
  svg?: string;
  size?: number;
  strokeWidth?: number;
  tone?: IconTone;
  label?: string;
  class?: string;
}) {
  const source = () => props.icon ?? props.svg ?? "";
  return (
    <NshIcon
      icon={source()}
      size={props.size ?? 16}
      strokeWidth={props.strokeWidth}
      label={props.label}
      class={["text-" + (props.tone ?? "foreground"), props.class ?? ""].join(" ")}
    />
  );
}
