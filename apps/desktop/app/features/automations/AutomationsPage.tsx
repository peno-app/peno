import { computed, effect, fontScale, Scroll, signal, Text, View, type ScrollRef } from "nsh";
import { Button as BaseButton, Collapsible } from "nsh/base";
import {
  Automations,
  type AutomationsState,
  type RunRow,
  type TaskRow,
} from "peno/native";
import { tr } from "../../lib/i18n";
import { live } from "../../lib/live";
import { AutomationDialog } from "../editors/AutomationDialog";
import { Button, EmptyState, Icon, IconButton, icons, PageHeader, Switch, ToolbarAction, type IconTone } from "../../ui";

const automations = live<AutomationsState>(() => Automations.state());

/** `null` while closed; an `id` edits that automation, none creates one. */
type Editing = { id?: number } | null;

function Notice(props: { message: string; onDismiss: () => void }) {
  return (
    <View testID="automations-notice" class="w-full flex-row items-center gap-2 bg-danger-bg px-6 py-2">
      <Text role="alert" accessibilityLiveRegion="assertive" class="min-w-0 flex-1 text-[13px] text-destructive">
        {props.message}
      </Text>
      <IconButton testID="automations-notice-dismiss" label={tr("Dismiss", "关闭")} icon={icons.close} onPress={props.onDismiss} />
    </View>
  );
}

const statusIcons: Record<string, { svg: string; tone: IconTone }> = {
  succeeded: { svg: icons.check, tone: "success" },
  skipped: { svg: icons.time, tone: "muted-foreground" },
  failed: { svg: icons.warning, tone: "destructive" },
  cancelled: { svg: icons.warning, tone: "destructive" },
};

const active = (status: string) => status === "running" || status === "queued";

function Spinner() {
  return (
    <View class="animate-spin motion-reduce:animate-none">
      <Icon svg={icons.signal} tone="brand-accent" />
    </View>
  );
}

function Run(props: { run: RunRow; first: boolean; stacked: boolean }) {
  return (
    <View testID={`automation-run-row-${props.run.id}`} class={`w-full gap-1 py-1 ${props.first ? "" : "border-t border-input"}`}>
      <View class="w-full min-h-[38px] flex-row flex-wrap items-center gap-2">
        <View class={`flex-row items-center gap-3 ${props.stacked ? "w-full" : "w-[23%]"}`}>
          <If when={!active(props.run.status)} else={<Spinner />}>
            <Icon svg={statusIcons[props.run.status]?.svg ?? icons.time} size={17} tone={statusIcons[props.run.status]?.tone} />
          </If>
          <Text class="text-sm font-medium text-foreground">{props.run.statusLabel}</Text>
        </View>
        <Text class={`text-sm tabular-nums text-muted-foreground ${props.stacked ? "w-full" : "w-[29%]"}`}>
          {props.run.scheduledFor}
        </Text>
        <Text class="min-w-20 flex-1 text-[13px] text-muted-foreground">{props.run.trigger}</Text>
        <If when={props.run.hasSession}>
          <BaseButton
            testID={`automation-run-open-${props.run.id}`}
            accessibilityLabel={tr("Open session", "打开会话")}
            onPress={() => Automations.openSession(props.run.id)}
            class="flex-row items-center gap-1 rounded-lg px-2 py-1.5 hover:bg-foreground/6 active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring"
          >
            <Text class="text-[13px] font-medium text-foreground">{tr("Open session", "打开会话")}</Text>
            <Icon svg={icons.chevronRight} size={15} />
          </BaseButton>
        </If>
      </View>
      <If when={props.run.error}>
        {(error) => <Text class="pb-2 text-[13px] text-destructive select-text">{error()}</Text>}
      </If>
    </View>
  );
}

function History(props: { task: TaskRow; open: boolean; stacked: boolean; onToggle: () => void }) {
  return (
    <View testID={`automation-history-${props.task.id}`} class="w-full rounded-2xl bg-sidebar p-3">
      <Collapsible
        open={props.open}
        reveal
        content={
          <View class="w-full px-2">
            <Each of={props.task.runs} key={(run) => run.id}>
              {(run, index) => <Run run={run()} first={index() === 0} stacked={props.stacked} />}
            </Each>
          </View>
        }
      >
        <BaseButton
          testID={`automation-history-toggle-${props.task.id}`}
          accessibilityLabel={tr("Run history", "运行记录")}
          expanded={props.open}
          onPress={props.onToggle}
          class="min-h-9 w-full flex-row items-center gap-2 rounded-lg px-2 hover:bg-foreground/6 active:opacity-70 focus-visible:outline-2 focus-visible:outline-ring"
        >
          <Text class="flex-1 text-sm font-semibold text-foreground">{tr("Run history", "运行记录")}</Text>
          <View class={`transition-transform motion-reduce:transition-none ${props.open ? "rotate-0" : "rotate-90"}`}>
            <Icon svg={icons.chevronRight} tone="muted-foreground" />
          </View>
        </BaseButton>
      </Collapsible>
    </View>
  );
}

function Task(props: { task: TaskRow; hidden: boolean; onEdit: () => void; onError: (message?: string) => void }) {
  const open = signal(true);
  const width = signal(1000);
  const stacked = () => width() < 660 * fontScale();
  const small = () => width() < 400 * fontScale();
  const expanded = () => open() && props.task.runs.length > 0;
  const run = async () => {
    try {
      await Automations.run(props.task.id);
      props.onError(undefined);
      open.set(true);
    } catch (failure) {
      props.onError(failure instanceof Error ? failure.message : String(failure));
    }
  };
  return (
    <View
      testID={`automation-card-${props.task.id}`}
      class={`w-full flex-row items-start gap-5 border-t border-border py-7 ${props.hidden ? "hidden" : ""}`}
      onLayout={(event) => width.set(event.bounds.size.width)}
    >
      <View class={`size-11 shrink-0 items-center justify-center rounded-xl ${expanded() ? "bg-accent" : "bg-sidebar"} ${small() ? "hidden" : ""}`}>
        <Icon svg={expanded() ? icons.schedule : icons.time} size={24} tone={expanded() ? "accent-ink" : "foreground"} />
      </View>
      <View class="min-w-0 flex-1 gap-5">
        <View class={`w-full items-start gap-3 ${stacked() ? "flex-col" : "flex-row"}`}>
          <View class={`min-w-0 gap-2 ${stacked() ? "w-full" : "flex-1"}`}>
            <Text class="text-[17px] font-semibold text-foreground">{props.task.name}</Text>
            <Text class="text-sm text-muted-foreground">{props.task.summary}</Text>
            <Text class="text-[13px] text-muted-foreground">{props.task.nextRun}</Text>
          </View>
          <View class="flex-row flex-wrap items-center gap-3">
            <ToolbarAction
              testID={`automation-run-${props.task.id}`}
              icon={props.task.running ? icons.signal : icons.play}
              spinning={props.task.running}
              label={props.task.running ? tr("Running…", "运行中…") : tr("Run now", "立即运行")}
              disabled={props.task.running}
              onPress={() => void run()}
            />
            <Button testID={`automation-edit-${props.task.id}`} variant="outline" onPress={props.onEdit}>
              {tr("Edit", "编辑")}
            </Button>
            <IconButton
              testID={`automation-delete-${props.task.id}`}
              label={`${tr("Delete automation", "删除定时任务")} ${props.task.name}`}
              icon={icons.trash}
              onPress={() => Automations.confirmDelete(props.task.id)}
            />
            <Switch
              testID={`automation-enabled-${props.task.id}`}
              label={`${props.task.name}: ${tr("Enabled", "启用")}`}
              checked={props.task.enabled}
              onChange={(next) => Automations.setEnabled(props.task.id, next)}
            />
          </View>
        </View>
        <If when={props.task.runs.length > 0}>
          <History task={props.task} open={open()} stacked={stacked()} onToggle={() => open.set(!open())} />
        </If>
      </View>
    </View>
  );
}

function Page(props: { state: AutomationsState }) {
  const editing = signal<Editing>(null);
  const notice = signal<string | undefined>(undefined);
  const width = signal(1000);
  let content: ScrollRef | undefined;
  const shown = computed(() => props.state.selected);
  effect(() => {
    shown();
    content?.scrollTo({ x: 0, y: 0, animated: false });
  });
  const create = () => {
    notice.set(undefined);
    editing.set({});
  };
  const selected = () => props.state.selected ?? undefined;
  return (
    <View testID="automations-window" class="h-full w-full min-w-0 flex-1 bg-background" onLayout={(event) => width.set(event.bounds.size.width)}>
      <PageHeader icon={icons.schedule} title={tr("Automations", "定时任务")}>
        <ToolbarAction
          testID="automation-new"
          icon={icons.plus}
          label={tr("New automation…", "新建定时任务…")}
          accessibilityLabel={tr("New Automation", "新建定时任务")}
          compact={width() < 380 * fontScale()}
          onPress={create}
        />
      </PageHeader>
      <Scroll ref={content} class="w-full flex-1">
        <View testID="automations-content" class="w-full max-w-[840px] self-center px-6">
          <If when={notice()}>{(message) => <Notice message={message()} onDismiss={() => notice.set(undefined)} />}</If>
          <If
            when={props.state.tasks.length > 0}
            else={
              <EmptyState
                testID="automations-empty"
                iconTestID="automations-empty-icon"
                icon={icons.schedule}
                title={tr("No automations yet", "还没有定时任务")}
                description={tr(
                  "Schedule a prompt to run in a workspace, then open the session to review the result.",
                  "在工作区中定时运行提示词，然后打开会话查看结果。",
                )}
              >
                <ToolbarAction testID="automation-empty-create" icon={icons.plus} label={tr("New automation…", "新建定时任务…")} primary onPress={create} />
              </EmptyState>
            }
          >
            <View class="w-full pt-10 pb-8">
              <View class="mb-6 w-full flex-row flex-wrap items-center justify-between gap-2">
                <Text role="header" accessibilityLevel={2} class="text-[26px] font-semibold text-foreground">
                  {tr("Scheduled tasks", "任务计划")}
                </Text>
                <Text class="text-sm text-muted-foreground">{props.state.timezone}</Text>
              </View>
              {/* Rows stay mounted when filtered, keeping their disclosure state. */}
              <Each of={props.state.tasks} key={(task) => task.id}>
                {(task) => (
                  <Task
                    task={task()}
                    hidden={selected() !== undefined && selected() !== task().id}
                    onEdit={() => {
                      notice.set(undefined);
                      editing.set({ id: task().id });
                    }}
                    onError={(message) => notice.set(message)}
                  />
                )}
              </Each>
            </View>
          </If>
        </View>
      </Scroll>
      <If when={editing()}>
        {(target) => <AutomationDialog automation={target().id} onClose={() => editing.set(null)} />}
      </If>
    </View>
  );
}

export function AutomationsPage() {
  return <If when={automations()}>{(state) => <Page state={state()} />}</If>;
}
