import { Text } from "nsh";

export function SectionTitle(props: { children: string }) {
  return (
    <Text role="header" accessibilityLevel={2} class="text-base leading-[22px] font-semibold text-foreground">
      {props.children}
    </Text>
  );
}

export function SectionDescription(props: { children: string }) {
  return <Text class="text-sm leading-[21px] text-muted-foreground">{props.children}</Text>;
}

export function FieldLabel(props: { children: string }) {
  return <Text class="text-sm leading-5 font-medium text-foreground">{props.children}</Text>;
}

export function HelpText(props: { children: string }) {
  return <Text class="text-[13px] leading-5 text-muted-foreground">{props.children}</Text>;
}
