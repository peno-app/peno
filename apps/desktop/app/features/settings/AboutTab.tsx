import { Image, openUrl, Text, View } from "nsh";
import { About, type AboutState } from "peno/native";
import logo from "../../../assets/logo.png";
import { tr } from "../../lib/i18n";
import { live } from "../../lib/live";
import { Button, type ButtonVariant } from "../../ui/Button";
import { Card } from "../../ui/Card";
import { Markdown } from "../../ui/Markdown";
import { ProgressBar } from "../../ui/ProgressBar";
import { SectionDescription, SectionTitle } from "../../ui/typography";

const about = live<AboutState>(() => About.state());

function status(state: AboutState): string {
  const version = state.updateVersion;
  switch (state.phase) {
    case "unsupported":
      return tr("Update checks are available in packaged builds.", "正式打包版本支持检查更新。");
    case "checking":
      return tr("Checking for updates…", "正在检查更新…");
    case "upToDate":
      return tr("You're up to date.", "已是最新版本。");
    case "available":
      return version
        ? tr(`Version ${version} is available.`, `有新版本 ${version} 可用。`)
        : tr("A new version is available.", "有新版本可用。");
    case "downloading":
      return version
        ? tr(`Downloading version ${version}…`, `正在下载版本 ${version}…`)
        : tr("Downloading update…", "正在下载更新…");
    case "installing":
      return tr("Installing update…", "正在安装更新…");
    case "restarting":
      return tr("Restarting to finish the update…", "正在重启以完成更新…");
    case "failed":
      return `${tr("Update failed", "更新失败")}: ${state.error ?? ""}`;
    default:
      return tr("Check GitHub Releases for a newer version.", "从 GitHub Releases 检查新版本。");
  }
}

function actionLabel(state: AboutState): string {
  switch (state.phase) {
    case "available":
      return tr("Update and restart", "更新并重启");
    case "failed":
      return tr("Try again", "重试");
    case "upToDate":
      return tr("Check again", "再次检查");
    case "checking":
      return tr("Checking…", "检查中…");
    case "downloading":
      return state.percent != null ? `${state.percent.toFixed(0)}%` : tr("Downloading…", "下载中…");
    case "installing":
    case "restarting":
      return tr("Updating…", "更新中…");
    default:
      return tr("Check now", "立即检查");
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
      ? tr(
          "Peno is running from a temporary read-only copy. Quit Peno, move Peno.app to Applications, then reopen it to enable updates.",
          "Peno 正在从系统的临时只读副本运行。请退出应用，将 Peno.app 移到「应用程序」文件夹后重新打开，即可启用更新。",
        )
      : `${tr(
          "Updates can't be installed because this folder is not writable:",
          "无法安装更新，因为该目录不可写：",
        )} ${props.state.blockedDirectory ?? ""}`;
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
            {tr("Download update", "前往下载页面")}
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
          <SectionTitle>{tr("Software update", "软件更新")}</SectionTitle>
        </View>
        <View class="min-w-[174px]">
          <Button
            testID="update-action"
            variant={actionVariant(props.state.phase)}
            disabled={actionDisabled(props.state)}
            accessibilityLabel={unchecked() ? tr("Check for Updates", "检查更新") : actionLabel(props.state)}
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
              {tr("Finish running sessions before updating.", "请先等待运行中的会话结束再更新。")}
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
    const text = `${tr("Version", "版本")} ${state.version ?? ""}`;
    return state.build != null ? `${text}  ·  ${tr("Build", "构建")} ${state.build}` : text;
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
