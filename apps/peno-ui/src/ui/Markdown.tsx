import { TextView } from "nsh/base";

/** Read-only Markdown in the secondary text style; links open outside the app. */
export function Markdown(props: { testID?: string; source: string }) {
  return (
    <TextView
      testID={props.testID}
      markdown={props.source}
      options={{ math: false, html: false }}
      selectable
      links="open"
      class="w-full gap-2 text-sm leading-[21px] text-muted-foreground"
    />
  );
}
