import { Scroll, View } from "nsh";
import { MainShell } from "peno/native";
import { tr } from "../../lib/i18n";
import { Button, EmptyState, icons, PageHeader } from "../../ui";

/** The Bots page while no bot conversation is open. */
export function BotsWelcome(props: { hasBots: boolean }) {
  return (
    <View testID="bots-welcome" class="w-full flex-1">
      <PageHeader icon={icons.bot} title={tr("Bots", "Bot")} />
      <Scroll class="w-full flex-1">
        <View class="w-full max-w-[840px] self-center px-6">
          <EmptyState
            iconTestID="bots-empty-icon"
            icon={icons.bot}
            title={props.hasBots ? tr("Choose a bot", "选择 Bot") : tr("Create your first bot", "创建第一个 Bot")}
            description={
              props.hasBots
                ? tr("Select a bot to continue its conversation.", "从列表中选择一个 Bot 继续对话。")
                : tr(
                    "Give your bot a persona and memory. It can work with or without a project folder.",
                    "为 Bot 设置人格和记忆。它可以独立运行，也可以绑定工作区。",
                  )
            }
          >
            <Button testID="bot-empty-create" variant="primary" onPress={() => MainShell.newBot()}>
              {tr("New Bot", "新建 Bot")}
            </Button>
          </EmptyState>
        </View>
      </Scroll>
    </View>
  );
}
