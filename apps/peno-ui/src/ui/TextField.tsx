import { Input } from "nsh/base";

/** A single-line field saved on submit and blur. */
export function TextField(props: {
  testID: string;
  label: string;
  value: string;
  placeholder: string;
  invalid?: boolean;
  onChange: (value: string) => void;
  onCommit?: () => void;
}) {
  return (
    <Input
      testID={props.testID}
      accessibilityLabel={props.label}
      accessibilityState={{ invalid: props.invalid ?? false }}
      value={props.value}
      placeholder={props.placeholder}
      autoCorrect={false}
      autoCapitalize="none"
      onChange={({ value }) => props.onChange(value)}
      onSubmit={() => props.onCommit?.()}
      onFocusOut={() => props.onCommit?.()}
      class={`h-[42px] w-full min-w-0 rounded-[9px] border bg-card px-3 font-mono text-[13px] text-foreground focus:outline-2 focus:outline-ring ${
        props.invalid ? "border-destructive" : "border-input"
      }`}
    />
  );
}
