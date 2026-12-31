import { Button } from "nsh/base";
import { Icon } from "./Icon";

export function IconButton(props: { testID: string; label: string; icon: string; onPress: () => void }) {
  return (
    <Button
      testID={props.testID}
      accessibilityLabel={props.label}
      onPress={() => props.onPress()}
      class="size-[34px] items-center justify-center rounded-[10px] hover:bg-foreground/8 active:opacity-65 focus-visible:outline-2 focus-visible:outline-ring"
    >
      <Icon svg={props.icon} size={18} tone="muted-foreground" />
    </Button>
  );
}
