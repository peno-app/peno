import { keyboardFrame, safeAreaInsets, Text, View } from "nsh";
import { Conversation, type ConversationState } from "peno-mobile/native";
import { live } from "../../lib/live";
import { AttachmentSheetScreen } from "./AttachmentSheet";
import { ComposerScreen } from "./ComposerScreen";
import { NoticesScreen } from "./NoticesScreen";
import { OptionsSheetScreen } from "./OptionsSheet";
import { PreviewScreen } from "./PreviewScreen";
import { TimelineScreen } from "./TimelineScreen";

const state = live<ConversationState>(() => Conversation.state());

/** The conversation page over thin Rust slots; each slot moves to TSX in turn. */
export function ConversationScreen() {
  const current = () => state();
  const insets = safeAreaInsets();
  // Keep the composer above the home indicator when the keyboard is hidden,
  // and above the keyboard without adding the home indicator twice.
  const bottomPadding = () =>
    (keyboardFrame().height > 0 ? keyboardFrame().height : insets().bottom) + 10;
  return (
    <View
      class="flex-1 w-full items-center bg-background pl-[env(safe-area-inset-left)] pr-[env(safe-area-inset-right)]"
      style={{ paddingBottom: bottomPadding() }}
    >
      <View class="w-full flex-1 max-w-[620px] min-h-0">
        <If when={current()?.truncated === true}>
          {() => (
            <View class="w-full items-center pt-2">
              <Text class="text-sm text-muted-foreground">{current()?.truncatedLabel}</Text>
            </View>
          )}
        </If>
        <If when={current()?.offlineMessages === true}>
          {() => (
            <View testID="chat-offline-messages" class="w-full items-center bg-muted px-4 py-2">
              <Text class="text-sm text-muted-foreground">{current()?.offlineLabel}</Text>
            </View>
          )}
        </If>
        <TimelineScreen />
        <PreviewScreen />
        <View class="w-full gap-3 px-[14px]">
          <NoticesScreen />
          <If when={current()?.writable === true}>
            {() => <ComposerScreen />}
          </If>
        </View>
        <AttachmentSheetScreen />
        <OptionsSheetScreen />
      </View>
    </View>
  );
}
