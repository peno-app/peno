import { Icon as NshIcon } from "nsh-icon";
import type { Tokens } from "nsh";

export type IconTone = keyof Tokens;

/** A Lucide icon (or `currentColor` SVG artwork) tinted with a theme token. */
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
  const source = () => {
    const src = props.icon ?? props.svg ?? "";
    if (!src || src.includes("://")) return src;
    // Some Rust bridges still pass inline SVG artwork markup instead of a data URI.
    const trimmed = src.trimStart();
    return trimmed.startsWith("<svg")
      ? `data:image/svg+xml;utf8,${encodeURIComponent(trimmed)}`
      : src;
  };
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
