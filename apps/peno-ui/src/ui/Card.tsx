import { View, type JSX } from "nsh";

export function Card(props: { class?: string; children?: JSX.Element }) {
  return (
    <View
      class={`w-full rounded-2xl border border-border bg-surface-subtle ${props.class ?? ""}`}
      style={{ borderCurve: "continuous" }}
    >
      {props.children}
    </View>
  );
}
