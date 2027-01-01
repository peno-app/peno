import { Progress } from "nsh/base";

/** A thin progress bar. `null` means the extent is unknown. */
export function ProgressBar(props: { testID: string; value: number | null }) {
  return (
    <Progress
      testID={props.testID}
      value={props.value ?? 0}
      indeterminate={props.value === null}
      class="w-full"
      trackClass="h-1.5 w-full overflow-hidden rounded-full bg-muted"
      indicatorClass={`h-full rounded-full bg-brand-accent ${props.value === null ? "w-1/3" : ""}`}
    />
  );
}
