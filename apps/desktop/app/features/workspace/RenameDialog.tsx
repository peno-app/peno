import { t } from "nsh/i18n";
import { effect, signal, Text, View, type JSX } from "nsh";
import { Dialog, Input } from "nsh/base";
import { Rename, type RenameState } from "peno/native";
import { live } from "../../lib/live";
import { Button, IconButton, icons } from "../../ui";

const rename = live<RenameState>(() => Rename.state());

function current(): RenameState | undefined {
  const state = rename();
  return state?.open ? state : undefined;
}

function RenameForm(props: { state: RenameState }) {
  const draft = signal(props.state.initial);
  const identity = signal("");
  effect(() => {
    const key = `${props.state.kind}:${props.state.workspaceId}:${props.state.sessionId ?? ""}`;
    if (identity() !== key) {
      identity.set(key);
      draft.set(props.state.initial);
    }
  });
  const isSession = () => props.state.kind === "session";
  const invalid = () => isSession() && draft().trim().length === 0;
  const close = () => Rename.close();
  const save = () => {
    if (invalid()) return;
    Rename.save(props.state.workspaceId, props.state.sessionId ?? null, draft());
  };
  const fieldId = () =>
    isSession() ? `session-rename-input-${props.state.sessionId}` : "workspace-rename-input";
  const saveId = () =>
    isSession() ? `session-rename-save-${props.state.sessionId}` : "workspace-rename-save";
  const cancelId = () =>
    isSession() ? `session-rename-cancel-${props.state.sessionId}` : "workspace-rename-cancel";
  const saveLabel = () => (isSession() ? t("save_session_name_2c16fb") : t("save_82522e"));

  return (
    <View testID="rename-card" class="w-full min-h-[236px] flex-col">
      <View class="h-16 w-full shrink-0 flex-row items-center gap-3 border-b border-border px-6">
        <Text role="header" accessibilityLevel={1} class="min-w-0 flex-1 text-[20px] font-semibold text-foreground">
          {props.state.title}
        </Text>
        <IconButton
          testID="rename-dismiss"
          label={t("close_59a26f")}
          icon={icons.close}
          onPress={close}
        />
      </View>
      <View class="gap-3 px-7 pt-2">
        <Text class="text-sm font-medium text-foreground">{props.state.label}</Text>
        <Input
          testID={fieldId()}
          accessibilityLabel={props.state.label}
          value={draft()}
          autoFocus
          selectTextOnFocus
          maxLength={80}
          autoCapitalize="none"
          autoCorrect={false}
          onChange={({ value }) => draft.set(value)}
          onSubmit={() => save()}
          class="min-h-[38px] w-full rounded-[9px] border border-input bg-card px-3 text-sm text-foreground focus:outline-2 focus:outline-ring"
        />
      </View>
      <View class="flex-row justify-end gap-3 px-7 pt-8 pb-6">
        <Button testID={cancelId()} variant="outline" onPress={close}>
          {t("cancel_bd576c")}
        </Button>
        <Button
          testID={saveId()}
          variant="primary"
          disabled={invalid()}
          accessibilityLabel={saveLabel()}
          onPress={save}
        >
          {t("rename_4c48fd")}
        </Button>
      </View>
    </View>
  );
}

export function RenameDialog(): JSX.Element {
  return (
    <Dialog
      testID="rename-overlay"
      open={current() !== undefined}
      onOpenChange={(event) => {
        if (!event.open) Rename.close();
      }}
      accessibilityLabel={current()?.title ?? t("rename_4c48fd")}
      animation="fade"
      backdropClass="bg-scrim/35"
      closeOnEscape
      closeOnBackdropPress
      class="m-auto w-[496px] max-w-[92%] gap-0 overflow-hidden rounded-[22px] border border-card-foreground/10 bg-card p-0 text-foreground shadow-lg"
    >
      <If when={current()}>{(state) => <RenameForm state={state()} />}</If>
    </Dialog>
  );
}
