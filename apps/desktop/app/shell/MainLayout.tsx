import { t } from "nsh/i18n";
import { Text, View } from "nsh";
import { titleBar } from "nsh/desktop";
import { MainShell, type ShellState } from "peno/native";
import { live } from "../lib/live";
import { Rail } from "./Rail";
import { SnapshotAnchor } from "./SnapshotAnchor";
import { WorkspaceDropZone } from "./WorkspaceDropZone";
import { BotsWelcome } from "../features/bots/BotsWelcome";
import { ChatPage } from "../features/chat/ChatPage";
import { AutomationsPage } from "../features/automations/AutomationsPage";
import { RemotePage } from "../features/remote/RemotePage";
import { DirectoryPane } from "../features/sidebar/DirectoryPane";
import { DropPreview, FolderNotice } from "../features/overlays/FolderDrop";
import { ImageViewer } from "../features/overlays/ImageViewer";
import { BotDialog } from "../features/editors/BotDialog";
import { UsagePage } from "../features/usage/UsagePage";
import { Button } from "../ui";

const shell = live<ShellState>(() => MainShell.state());

function DaemonErrorBanner(props: { message: string }) {
  return (
    <View
      testID="daemon-error-banner"
      role="alert"
      class="w-full shrink-0 flex-row items-center gap-3 border-b border-destructive/35 bg-card py-2 pl-4"
      style={{ paddingRight: 16 + titleBar().right }}
    >
      <View class="min-w-0 flex-1">
        <Text class="w-full text-xs leading-[18px] text-foreground">{props.message}</Text>
      </View>
      <Button testID="daemon-error-restart" variant="outline" size="sm" onPress={() => MainShell.restart()}>
        {t("restart_3cbd5b")}
      </Button>
    </View>
  );
}

export function MainLayout() {
  const page = () => shell()?.page ?? "chat";
  return (
    <WorkspaceDropZone>
      <If when={shell()?.daemonError}>{(message) => <DaemonErrorBanner message={message()} />}</If>
      <View class="w-full flex-1 flex-row overflow-hidden">
        <Rail destination={shell()?.destination ?? "sessions"} folded={shell()?.folded ?? false} />
        <DirectoryPane />
        <View testID="main-pane" class="relative h-full min-w-0 flex-1 flex-col bg-background">
          <If when={page() === "chat"}>
            <ChatPage />
          </If>
          <If when={page() === "bots"}>
            <BotsWelcome hasBots={shell()?.hasBots ?? false} />
          </If>
          <If when={page() === "usage"}>
            <UsagePage />
          </If>
          <If when={page() === "schedule"}>
            <AutomationsPage />
          </If>
          <If when={page() === "remote"}>
            <RemotePage />
          </If>
          <DropPreview zone="pane" />
        </View>
      </View>
      <SnapshotAnchor />
      <BotDialog />
      <ImageViewer />
      <FolderNotice />
    </WorkspaceDropZone>
  );
}
