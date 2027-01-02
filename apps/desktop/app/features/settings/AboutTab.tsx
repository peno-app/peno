import { t } from "nsh/i18n";
import { Image, openUrl, Text, View } from "nsh";
import { About, type AboutState } from "peno/native";
import logo from "../../../assets/logo.png";
import { live } from "../../lib/live";
import {
  Button,
  type ButtonVariant,
  Card,
  Markdown,
  ProgressBar,
  SectionDescription,
  SectionTitle,
} from "../../ui";

const about = live<AboutState>(() => About.state());

function status(state: AboutState): string {
  const version = state.updateVersion;
  switch (state.phase) {
    case "unsupported":
      return t("update_checks_are_available_in_packaged_builds_910b58");
    case "checking":
      return t("checking_for_updates_61de71");
    case "upToDate":
      return t("you_re_up_to_date_4859ef");
    case "available":
      return version
        ? t("version_version_is_available_281342", { version: version })
        : t("a_new_version_is_available_933b6d");
    case "downloading":
      return version
        ? t("downloading_version_version_7e3787", { version: version })
        : t("downloading_update_dd47ed");
    case "installing":
      return t("installing_update_1c7958");
    case "restarting":
      return t("restarting_to_finish_the_update_5f244f");
    case "failed":
      return `${t("update_failed_84ed4e")}: ${state.error ?? ""}`;
    default:
      return t("check_github_releases_for_a_newer_version_8dd100");
  }
}

function actionLabel(state: AboutState): string {
  switch (state.phase) {
    case "available":
      return t("update_and_restart_31a4cb");
    case "failed":
      return t("try_again_761246");
    case "upToDate":
      return t("check_again_b07fb0");
    case "checking":
      return t("checking_19e91a");
    case "downloading":
      return state.percent != null ? `${state.percent.toFixed(0)}%` : t("downloading_9b680f");
    case "installing":
    case "restarting":
      return t("updating_b07cbc");
    default:
      return t("check_now_75889b");
  }
}

function actionVariant(phase: string): ButtonVariant {
  switch (phase) {
    case "available":
      return "primary";
    case "unsupported":
    case "checking":
    case "downloading":
    case "installing":
    case "restarting":
      return "secondary";
    default:
      return "outline";
  }
}

const actionDisabled = (state: AboutState) =>
  ["unsupported", "checking", "downloading", "installing", "restarting"].includes(state.phase) ||
  (state.phase === "available" && (state.installAccess !== "writable" || state.busySessions));

/** Why the update cannot be installed in place, with a manual download. */
function InstallBlocked(props: { state: AboutState }) {
  const message = () =>
    props.state.installAccess === "translocated"
      ? t("peno_is_running_from_a_temporary_read_only_copy__4ef0bf")
      : `${t("updates_can_t_be_installed_because_this_folder_i_d7d0b6")} ${props.state.blockedDirectory ?? ""}`;
  return (
    <View class="w-full gap-2">
      <Text testID="update-install-blocked" class="text-sm leading-[21px] text-muted-foreground">
        {message()}
      </Text>
      <Text testID="update-install-path" class="text-xs leading-[18px] text-muted-foreground select-text">
        {props.state.appPath ?? ""}
      </Text>
      <If when={props.state.downloadUrl}>
        {(url) => (
          <Button testID="update-download" variant="outline" size="sm" onPress={() => void openUrl(url())}>
            {t("download_update_c2a79e")}
          </Button>
        )}
      </If>
    </View>
  );
}

function UpdatesCard(props: { state: AboutState }) {
  const unchecked = () => props.state.phase === "unsupported" || props.state.phase === "idle";
  return (
    <Card class="min-h-[138px] gap-3 p-[19px]">
      <View class="flex-row items-center gap-3">
        <View class="flex-1">
          <SectionTitle>{t("software_update_0f274f")}</SectionTitle>
        </View>
        <View class="min-w-[174px]">
          <Button
            testID="update-action"
            variant={actionVariant(props.state.phase)}
            disabled={actionDisabled(props.state)}
            accessibilityLabel={unchecked() ? t("check_for_updates_94495a") : actionLabel(props.state)}
            onPress={() => {
              if (props.state.phase === "available") About.installUpdate();
              else if (props.state.phase !== "unsupported") About.checkForUpdates();
            }}
          >
            {actionLabel(props.state)}
          </Button>
        </View>
      </View>
      <Text
        testID="update-status"
        class={`text-sm leading-[21px] ${props.state.phase === "failed" ? "text-destructive" : "text-muted-foreground"}`}
      >
        {status(props.state)}
      </Text>
      <If when={props.state.phase === "downloading"}>
        <ProgressBar testID="update-progress" value={props.state.percent ?? null} />
      </If>
      <If when={props.state.phase === "available"}>
        <View class="w-full gap-3">
          <If when={props.state.installAccess !== "writable"}>
            <InstallBlocked state={props.state} />
          </If>
          <If when={props.state.installAccess === "writable" && props.state.busySessions}>
            <SectionDescription>
              {t("finish_running_sessions_before_updating_8a4f62")}
            </SectionDescription>
          </If>
          <If when={props.state.notes}>{(notes) => <Markdown testID="update-notes" source={notes()} />}</If>
        </View>
      </If>
    </Card>
  );
}

export function AboutTab() {
  const version = (state: AboutState) => {
    const text = `${t("version_12db55")} ${state.version ?? ""}`;
    return state.build != null ? `${text}  ·  ${t("build_b0442d")} ${state.build}` : text;
  };
  return (
    <If when={about()}>
      {(state) => (
        <View class="w-full items-center pt-[69px]">
          <Image testID="about-logo" src={logo} class="size-[92px]" />
          <Text class="mt-[23px] text-[32px] leading-10 font-semibold text-foreground">Peno</Text>
          <If when={state().version}>
            <Text testID="about-version" class="mt-3.5 text-sm leading-5 text-muted-foreground select-text">
              {version(state())}
            </Text>
          </If>
          <View class="mt-[62px] w-full">
            <UpdatesCard state={state()} />
          </View>
        </View>
      )}
    </If>
  );
}
