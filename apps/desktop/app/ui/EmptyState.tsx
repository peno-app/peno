import { Image, Text, token, View, windowSize, type JSX } from "nsh";
import { Icon } from "../../../peno-ui/src/ui/Icon.tsx";

/** The dotted illustration behind the empty page's icon. */
function emptyArt(): string {
  const color = (name: "input" | "brand-accent" | "card" | "background") => String(token(name));
  let dots = "";
  for (let i = -6; i <= 6; i += 1) {
    for (let j = -3; j <= 3; j += 1) {
      if (i * i + 3 * j * j < 42) dots += `<circle cx="${i * 20}" cy="${j * 20}" r="1.15"/>`;
    }
  }
  const outline = color("input");
  const orange = color("brand-accent");
  const paper = color("background");
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 144"><g transform="translate(128 72)"><g fill="${outline}">${dots}</g><path d="M-66 38C-113 32-101-30-38-45S79-45 84-16" stroke="${outline}" fill="none" stroke-width="1.4" stroke-dasharray="3 5"/><circle cx="-85" cy="-22" r="5" fill="${orange}" stroke="${paper}" stroke-width="1.5"/><rect x="-45" y="-41" width="90" height="82" rx="20" fill="${color("card")}" stroke="${outline}" stroke-width="1.5"/><circle cx="77" cy="-37" r="9" fill="${orange}" stroke="${paper}" stroke-width="3"/></g></svg>`;
}

/** A management page with nothing to list yet. `children` are its actions. */
export function EmptyState(props: {
  testID?: string;
  iconTestID: string;
  icon: string;
  title: string;
  description: string;
  children?: JSX.Element;
}) {
  return (
    <View
      testID={props.testID}
      class="w-full max-w-[480px] items-center justify-center gap-4 self-center py-8"
      style={{ minHeight: Math.max(windowSize().height - 130, 0) }}
    >
      <View testID={props.iconTestID} class="w-[280px] max-w-full items-center justify-center" style={{ aspectRatio: 256 / 144 }}>
        <Image
          src={`data:image/svg+xml;utf8,${encodeURIComponent(emptyArt())}`}
          accessible={false}
          class="absolute inset-0 size-full"
        />
        <Icon svg={props.icon} size={48} />
      </View>
      <Text role="header" accessibilityLevel={2} class="text-center text-[27px] font-semibold text-foreground">
        {props.title}
      </Text>
      <Text class="text-center text-base text-muted-foreground">{props.description}</Text>
      <View class="mt-4 flex-row flex-wrap justify-center gap-3">{props.children}</View>
    </View>
  );
}
