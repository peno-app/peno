import { t } from "nsh/i18n";
import { Scroll, View } from "nsh";
import { MainShell } from "peno/native";
import { Button, EmptyState, icons, PageHeader } from "../../ui";

/** The Bots page while no bot conversation is open. */
export function BotsWelcome(props: { hasBots: boolean }) {
  return (
    <View testID="bots-welcome" class="w-full flex-1">
      <PageHeader icon={icons.bot} title={t("bots_04744d")} />
      <Scroll class="w-full flex-1">
        <View class="w-full max-w-[840px] self-center px-6">
          <EmptyState
            iconTestID="bots-empty-icon"
            icon={icons.bot}
            title={props.hasBots ? t("choose_a_bot_c445e6") : t("create_your_first_bot_4efc56")}
            description={
              props.hasBots
                ? t("select_a_bot_to_continue_its_conversation_a84c25")
                : t("give_your_bot_a_persona_and_memory_it_can_work_w_9bffee")
            }
          >
            <Button testID="bot-empty-create" variant="primary" onPress={() => MainShell.newBot()}>
              {t("new_bot_55e047")}
            </Button>
          </EmptyState>
        </View>
      </Scroll>
    </View>
  );
}
