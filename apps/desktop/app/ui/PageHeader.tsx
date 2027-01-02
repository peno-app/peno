import { Text, View, type JSX } from "nsh";
import { titleBar } from "nsh/desktop";
import { Icon } from "../../../peno-ui/src/ui/Icon.tsx";

/** The title row of a management page, clear of the native caption buttons. */
export function PageHeader(props: { icon: string; title: string; children?: JSX.Element }) {
  return (
    <View
      desktop={{ windowDrag: true }}
      class="w-full min-h-[66px] shrink-0 flex-row items-center gap-3 border-b border-border pl-6"
      style={{ paddingRight: 20 + titleBar().right }}
    >
      <Icon svg={props.icon} size={20} />
      <Text role="header" accessibilityLevel={1} class="truncate min-w-0 flex-1 text-base font-medium text-foreground">
        {props.title}
      </Text>
      <View desktop={{ windowDrag: false }} class="flex-row items-center gap-3">
        {props.children}
      </View>
    </View>
  );
}
