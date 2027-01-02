import { Icon as NshIcon } from "nsh-icon";
import type { Tokens } from "nsh";

export type IconTone = keyof Tokens;

/** Normalizes legacy inline SVG artwork into a `data:` URI before it reaches NSH's `svg` element. */
export function iconSource(src: string): string {
  const trimmed = src.trimStart();
  // Raw SVG carries `xmlns="http://..."`, so test the leading tag rather than
  // looking for a URL scheme anywhere in the string.
  return trimmed.startsWith("<svg")
    ? `data:image/svg+xml;utf8,${encodeURIComponent(trimmed)}`
    : src;
}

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
  return (
    <NshIcon
      icon={iconSource(props.icon ?? props.svg ?? "")}
      size={props.size ?? 16}
      strokeWidth={props.strokeWidth}
      label={props.label}
      class={["text-" + (props.tone ?? "foreground"), props.class ?? ""].join(" ")}
    />
  );
}
