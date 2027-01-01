import { Image, token, type Tokens } from "nsh";

export type IconTone = keyof Tokens;

/** A one-color icon tinted with a theme token. */
export function Icon(props: { svg: string; size?: number; tone?: IconTone }) {
  return (
    <Image
      src={`data:image/svg+xml;utf8,${encodeURIComponent(props.svg.replaceAll("currentColor", "#000"))}`}
      accessible={false}
      style={{
        width: props.size ?? 16,
        height: props.size ?? 16,
        flexShrink: 0,
        tintColor: String(token(props.tone ?? "foreground")),
      }}
    />
  );
}
