import { t } from "nsh/i18n";
import { computed, effect, Image, Scroll, Text, View, type JSX } from "nsh";
import { Dialog, Input, Radio, RadioGroup } from "nsh/base";
import { live } from "../../lib/live";
import { Button, Icon, IconButton, icons } from "../../ui";
import { WorkspaceSettings, type WorkspaceSettingsState } from "peno/native";
import { signal } from "nsh";

const workspace = live<WorkspaceSettingsState>(() => WorkspaceSettings.state());

function current(): WorkspaceSettingsState | undefined {
  const state = workspace();
  return state?.open ? state : undefined;
}

function SectionCard(props: {
  title: string;
  description: string;
  children?: JSX.Element;
}) {
  return (
    <View class="w-full min-w-0 gap-4 rounded-2xl border border-border bg-sidebar p-5">
      <View class="w-full gap-1">
        <Text role="header" accessibilityLevel={2} class="text-sm font-semibold text-foreground">
          {props.title}
        </Text>
        <Text class="text-sm text-muted-foreground">{props.description}</Text>
      </View>
      {props.children}
    </View>
  );
}

function DialogBody(props: { state: WorkspaceSettingsState }) {
  const draft = signal(props.state.displayName);
  const busy = signal(false);
  const notice = signal<string>();
  // A memo, so an icon change never replaces the name being typed.
  const savedName = computed(() => props.state.displayName);
  effect(() => {
    draft.set(savedName());
  });

  const applyName = (raw: string) => {
    WorkspaceSettings.rename(props.state.workspaceId, raw);
  };
  const close = () => {
    applyName(draft());
    WorkspaceSettings.close();
  };
  const clearNotice = () => notice.set(undefined);

  const upload = async () => {
    clearNotice();
    try {
      await WorkspaceSettings.uploadIcon(props.state.workspaceId);
    } catch (error) {
      notice.set(error instanceof Error ? error.message : String(error));
    }
  };
  const discover = async () => {
    clearNotice();
    busy.set(true);
    try {
      const found = await WorkspaceSettings.refreshIconFromGithub(props.state.workspaceId);
      if (!found) {
        notice.set(t("no_github_remote_found_for_this_workspace_d9f20d"));
      }
    } catch (error) {
      notice.set(error instanceof Error ? error.message : String(error));
    } finally {
      busy.set(false);
    }
  };

  const selectedIcon = () =>
    props.state.iconKind === "builtin" ? props.state.iconId : undefined;
  const folderIcon = () => props.state.icons.find((icon) => icon.id === "folder")?.svg ?? "";
  const hasIcon = () => props.state.iconKind !== "none";

  return (
    <View class="h-full w-full min-w-0 flex-col overflow-hidden text-foreground">
      <View class="h-16 w-full shrink-0 flex-row items-center gap-3 border-b border-border px-6">
        <Text role="header" accessibilityLevel={1} class="min-w-0 flex-1 text-[20px] font-semibold text-foreground">
          {t("workspace_settings_011887")}
        </Text>
        <IconButton
          testID="workspace-settings-dismiss"
          label={t("close_59a26f")}
          icon={icons.close}
          onPress={() => WorkspaceSettings.close()}
        />
      </View>
      <Scroll testID="workspace-settings-body" class="min-h-0 w-full flex-1">
        <View class="w-full max-w-[600px] self-center gap-4 px-6 py-5">
          <View class="w-full flex-row items-center gap-4">
            <View class="h-[52px] w-[52px] shrink-0 items-center justify-center rounded-xl border border-border bg-sidebar text-foreground">
              <If when={props.state.iconKind === "image" && props.state.iconPath ? props.state.iconPath : null}>
                {(path) => <Image src={path()} class="h-[30px] w-[30px] rounded-md" />}
              </If>
              <If when={props.state.iconKind === "builtin" && props.state.iconId ? props.state.iconId : null}>
                {(id) => (
                  <Icon
                    svg={props.state.icons.find((icon) => icon.id === id())?.svg ?? folderIcon()}
                    size={26}
                    tone="foreground"
                  />
                )}
              </If>
              <If when={props.state.iconKind === "none"}>
                <Icon svg={folderIcon()} size={26} tone="foreground" />
              </If>
            </View>
            <View class="min-w-0 flex-1 gap-1">
              <Text class="truncate text-lg font-semibold text-foreground">{props.state.displayName}</Text>
              <Text class="truncate text-[13px] text-muted-foreground">{props.state.path}</Text>
            </View>
          </View>

          <SectionCard
            title={t("workspace_name_075895")}
            description={t("shown_in_the_sidebar_leave_blank_to_use_the_fold_658c89")}
          >
            <Input
              testID="workspace-settings-name"
              accessibilityLabel={t("workspace_name_075895")}
              value={draft()}
              placeholder={props.state.folderName}
              autoCapitalize="none"
              autoCorrect={false}
              maxLength={80}
              onChange={({ value }) => draft.set(value)}
              onSubmit={({ text }) => applyName(text)}
              class="h-[38px] w-full min-w-0 rounded-[9px] border border-input bg-card px-3 text-[13px] text-foreground focus:outline-2 focus:outline-ring"
            />
          </SectionCard>

          <SectionCard
            title={t("remembered_selection_2c40a9")}
            description={t("new_sessions_in_this_workspace_reuse_this_agent__2e3c0d")}
          >
            <View class="w-full flex-row items-center gap-3">
              <Text class="min-w-0 flex-1 text-[13px] text-muted-foreground">
                {props.state.lastSelection ?? t("no_selection_remembered_yet_ee5bed")}
              </Text>
              <If when={props.state.lastSelection}>
                <Button
                  testID="workspace-forget-selection"
                  variant="secondary"
                  onPress={() => WorkspaceSettings.clearSelection(props.state.workspaceId)}
                >
                  {t("forget_3183a4")}
                </Button>
              </If>
            </View>
          </SectionCard>

          <SectionCard
            title={t("workspace_icon_959ca6")}
            description={t("pick_a_built_in_icon_upload_an_image_or_fetch_fr_9ab754")}
          >
            <View class="w-full gap-4">
              <RadioGroup
                axis="horizontal"
                accessibilityLabel={t("workspace_icon_959ca6")}
                class="w-full flex-row flex-wrap items-center gap-3"
              >
                <Each of={props.state.icons} key={(icon) => icon.id}>
                  {(icon) => {
                    const selected = () => selectedIcon() === icon().id;
                    return (
                      <Radio
                        testID={`workspace-icon-option-${icon().id}`}
                        checked={selected()}
                        accessibilityLabel={`${t("use_icon_6d37ff")} ${icon().label}`}
                        onChange={({ checked }) => {
                          if (checked) WorkspaceSettings.setBuiltinIcon(props.state.workspaceId, icon().id);
                        }}
                        class={`h-11 w-11 items-center justify-center rounded-xl border-2 transition-colors motion-reduce:transition-none active:opacity-70 hover:bg-muted focus-visible:outline-2 focus-visible:outline-ring ${
                          selected() ? "border-ring bg-surface-subtle" : "border-border bg-card"
                        }`}
                      >
                        <Icon svg={icon().svg} size={20} tone="foreground" />
                      </Radio>
                    );
                  }}
                </Each>
              </RadioGroup>
              <View class="w-full flex-row flex-wrap items-center gap-3">
                <Button testID="workspace-icon-upload" variant="secondary" onPress={() => void upload()}>
                  {t("upload_ef78bc")}
                </Button>
                <Button
                  testID="workspace-icon-discover"
                  variant="secondary"
                  disabled={busy()}
                  accessibilityLabel={
                    busy()
                      ? t("fetching_repository_icon_29bdb1")
                      : t("use_repository_icon_f71418")
                  }
                  onPress={() => void discover()}
                >
                  {busy() ? t("fetching_9a521a") : t("from_git_38071b")}
                </Button>
                <If when={hasIcon()}>
                  <Button
                    testID="workspace-icon-reset"
                    variant="secondary"
                    onPress={() => {
                      WorkspaceSettings.clearIcon(props.state.workspaceId);
                      clearNotice();
                    }}
                  >
                    {t("clear_ba3bf7")}
                  </Button>
                </If>
              </View>
              <If when={notice()}>{(message) => (
                <Text
                  role="alert"
                  accessibilityLiveRegion="assertive"
                  class="w-full text-[13px] text-destructive"
                >
                  {message()}
                </Text>
              )}</If>
            </View>
          </SectionCard>
        </View>
      </Scroll>
      <View class="w-full shrink-0 flex-row flex-wrap items-center justify-between gap-3 border-t border-border px-6 py-4">
        <If when={hasIcon()}>
          <Button
            testID="workspace-icon-clear"
            variant="ghost"
            onPress={() => {
              WorkspaceSettings.clearIcon(props.state.workspaceId);
              clearNotice();
            }}
          >
            {t("clear_icon_61cd62")}
          </Button>
        </If>
        <View class="min-w-0 flex-1" />
        <Button testID="workspace-settings-close" variant="primary" onPress={close}>
          {t("done_6f1359")}
        </Button>
      </View>
    </View>
  );
}

export function WorkspaceSettingsDialog() {
  return (
    <Dialog
      testID="workspace-settings-dialog"
      open={current() !== undefined}
      onOpenChange={(event) => {
        if (!event.open) WorkspaceSettings.close();
      }}
      accessibilityLabel={t("workspace_settings_011887")}
      animation="fade"
      backdropClass="bg-scrim/35"
      closeOnEscape
      closeOnBackdropPress
      class="m-auto h-[732px] max-h-[94%] w-[704px] max-w-[94%] flex-col gap-0 overflow-hidden rounded-[22px] border border-border bg-card p-0 text-foreground shadow-lg"
    >
      <If when={current()}>{(state) => <DialogBody state={state()} />}</If>
    </Dialog>
  );
}
