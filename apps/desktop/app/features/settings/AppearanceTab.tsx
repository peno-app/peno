import { t } from "nsh/i18n";
import { Image, Text, View } from "nsh";
import { Radio, RadioGroup } from "nsh/base";
import { Icon, icons, SectionDescription, SectionTitle } from "../../ui";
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
      <SectionTitle>{t("theme_a1ee7c")}</SectionTitle>
      <SectionDescription>
        {t("choose_a_light_or_dark_workspace_or_follow_your__69450e")}
      </SectionDescription>
      <RadioGroup axis="horizontal" accessibilityLabel={t("theme_a1ee7c")} class="mt-[33px] w-full flex-row gap-4">
        <ThemeOption choice="system" label={t("system_1103b9")} selected={props.state.theme === "system"} />
        <ThemeOption choice="light" label={t("light_e5f4fb")} selected={props.state.theme === "light"} />
        <ThemeOption choice="dark" label={t("dark_fb5ce0")} selected={props.state.theme === "dark"} />
      </RadioGroup>
    </View>
  );
}
