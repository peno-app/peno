import { Image, Text, View } from "nsh";
import { Radio, RadioGroup } from "nsh/base";
import { tr } from "../../lib/i18n";
import { Icon } from "../../ui/Icon";
import { icons } from "../../ui/icons";
import { SectionDescription, SectionTitle } from "../../ui/typography";
import { themePreview, type ThemeChoice } from "./themePreview";
import { Settings, type SettingsState } from "./store";

function ThemeOption(props: { choice: ThemeChoice; label: string; selected: boolean }) {
  return (
    <Radio
      testID={`appearance-${props.choice}`}
      checked={props.selected}
      accessibilityLabel={props.label}
      onChange={({ checked }) => checked && Settings.setTheme(props.choice)}
      class={`min-h-[156px] min-w-0 flex-1 rounded-[15px] border bg-card p-[11px] transition-colors motion-reduce:transition-none hover:bg-surface-subtle hover:border-ring active:bg-muted focus-visible:outline-2 focus-visible:outline-ring ${
        props.selected ? "border-ring outline-1 outline-ring" : "border-input"
      }`}
    >
      <Image src={themePreview(props.choice)} accessible={false} class="h-[102px] w-full" />
      <View class="mt-2.5 flex-row items-center px-1">
        <Text class="min-w-0 flex-1 text-sm leading-5 font-medium text-foreground">{props.label}</Text>
        <View class={props.selected ? "opacity-100" : "opacity-0"}>
          <Icon svg={icons.check} tone="accent-ink" />
        </View>
      </View>
    </Radio>
  );
}

export function AppearanceTab(props: { state: SettingsState }) {
  return (
    <View class="w-full gap-3.5 pt-9">
      <SectionTitle>{tr("Theme", "主题")}</SectionTitle>
      <SectionDescription>
        {tr(
          "Choose a light or dark workspace, or follow your system appearance.",
          "选择浅色或深色工作区，也可以跟随系统外观。",
        )}
      </SectionDescription>
      <RadioGroup axis="horizontal" accessibilityLabel={tr("Theme", "主题")} class="mt-[33px] w-full flex-row gap-4">
        <ThemeOption choice="system" label={tr("System", "跟随系统")} selected={props.state.theme === "system"} />
        <ThemeOption choice="light" label={tr("Light", "浅色")} selected={props.state.theme === "light"} />
        <ThemeOption choice="dark" label={tr("Dark", "深色")} selected={props.state.theme === "dark"} />
      </RadioGroup>
    </View>
  );
}
