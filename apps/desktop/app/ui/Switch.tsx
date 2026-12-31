import { Switch as BaseSwitch } from "nsh/base";

export function Switch(props: { testID: string; label: string; checked: boolean; onChange: (next: boolean) => void }) {
  return (
    <BaseSwitch
      testID={props.testID}
      accessibilityLabel={props.label}
      checked={props.checked}
      onChange={({ checked }) => props.onChange(checked)}
      class="hover:opacity-90 active:opacity-75 focus-visible:outline-2 focus-visible:outline-ring"
      trackClass="h-5 w-[34px] flex-row items-center rounded-full p-0.5 transition-colors motion-reduce:transition-none bg-switch-off checked:bg-brand-accent"
      thumbClass="size-4 rounded-full bg-white transition motion-reduce:transition-none translate-x-0 checked:translate-x-3.5 checked:bg-rail-bg"
    />
  );
}
