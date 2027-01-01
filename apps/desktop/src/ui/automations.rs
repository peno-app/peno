//! The automation editor dialog and its delete confirmation. The page is TSX.

use nsh_base::{SelectItem, theme};
use nsh_core::prelude::*;
use nsh_core::{DialogButton, DialogButtonStyle};

use super::controls::{
    Button, ButtonTone, CLOSE_ICON, ControlSize, FOLDER_ICON, IconButton, OptionRow, SHIELD_ICON,
    SegmentedOption, SelectSize, SelectTriggerTone, agent_icon_tile, app_select, control_icon,
    modal_dialog, modal_header, segmented_control, select_trigger, switch_control,
};
use super::labels::{
    effort_label, permission_label, permission_mode_description, permission_mode_label,
};
use super::theme as ui_theme;
use crate::agent::events::{ModelInfo, PermissionMode};
use crate::agent::provider::{self, ProviderKind};
use crate::i18n::tr;
use crate::state::{
    Automation, AutomationId, AutomationInput, SchedulePreset, Store, classify_cron,
    local_timezone, next_occurrence_ms,
};
use crate::ui::pickers::{AgentModelSource, PickerFieldIds, PickerPresentation};

pub(super) const TRASH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7"/></svg>"#;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Editor {
    New,
    Edit(AutomationId),
}

/// The editor dialog, opened for a new automation or an existing id.
#[component]
pub fn AutomationEditor(
    props: AutomationEditorProps,
    cx: Scope<AutomationEditorEvent>,
) -> impl IntoElement {
    let store = crate::bridge::store();
    let editing = signal(None::<Editor>);
    let id = props.automation.get();
    let original = id.and_then(|id| {
        store
            .automations_signal()
            .with_untracked(|list| list.iter().find(|item| item.id == u64::from(id)).cloned())
    });
    editing.set(Some(match original.as_ref() {
        Some(task) => Editor::Edit(task.id),
        None => Editor::New,
    }));
    effect(move || {
        if editing.with(Option::is_none) {
            cx.emit(AutomationEditorEvent::Close);
        }
    });
    editor_view(store, original, editing)
}

/// The props of [`AutomationEditor`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct AutomationEditorProps {
    /// The automation to edit; `undefined` creates one.
    #[prop(default)]
    pub automation: Prop<Option<u32>>,
}

/// The events of [`AutomationEditor`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum AutomationEditorEvent {
    /// The dialog was cancelled or saved.
    Close,
}

pub(crate) fn confirm_delete_automation(store: Store, task: Automation) {
    let name = task.name.clone();
    spawn(async move {
        let answer = nsh_core::element::dialog(AlertDialogRequest {
            id: 0,
            title: Some(if crate::i18n::chinese() { format!("删除“{name}”？") } else { format!("Delete {name}?") }),
            message: Some(tr("The schedule will stop immediately. No new sessions will be started by this automation.", "计划将立即停止，此定时任务不再创建新会话。")),
            buttons: vec![DialogButton { text: tr("Cancel", "取消"), style: DialogButtonStyle::Cancel },
                DialogButton { text: tr("Delete", "删除"), style: DialogButtonStyle::Destructive }],
            cancelable: true, sheet: false, input: None,
        }).await;
        if answer.index == 1 {
            store.delete_automation(task.id);
        }
    });
}

fn editor_view(
    store: Store,
    original: Option<Automation>,
    editing: Signal<Option<Editor>>,
) -> impl IntoElement {
    let task = original.as_ref();
    let id = task.map(|a| a.id);
    let enabled = signal(task.is_none_or(|a| a.enabled));
    let name = signal(task.map(|a| a.name.clone()).unwrap_or_default());
    let prompt = signal(task.map(|a| a.prompt.clone()).unwrap_or_default());
    let schedule = signal(Schedule::new(task));
    let defaults = signal(
        task.map(|a| editor::Target {
            workspace_path: a.workspace_path.clone(),
            provider: a.provider.clone(),
            model: a.model.clone(),
            effort: a.effort.clone(),
            permission_mode: a.permission_mode.clone(),
        })
        .unwrap_or_else(|| editor::Target::new(store, false)),
    );
    let full_access = defaults.with_untracked(|t| t.permission_mode == "full-access");
    let notice = signal(None::<String>);
    let close = move || editing.set(None);
    let title = move || {
        if id.is_some() {
            tr("Edit Automation", "编辑定时任务")
        } else {
            tr("New Automation", "新建定时任务")
        }
    };
    let sections = view()
        .w_full()
        .px_6()
        .py_3()
        .gap_4()
        .child(editor::field(
            || tr("Name", "名称"),
            editor::input("automation-name", || tr("Name", "名称"))
                .auto_focus(id.is_none())
                .value(name)
                .placeholder(move || tr("Nightly dependency check", "每晚依赖检查"))
                .on_change(move |value: &str| name.set(value.to_owned())),
        ))
        .child(editor::field(
            || tr("Prompt", "提示词"),
            editor::input("automation-prompt", || tr("Prompt", "提示词"))
                .multiline(true)
                .h(px(64.0))
                .py_2()
                .value(prompt)
                .placeholder(move || {
                    tr(
                        "Describe what the agent should do…",
                        "描述智能体需要做什么…",
                    )
                })
                .on_change(move |value: &str| prompt.set(value.to_owned())),
        ))
        .child(editor::target_fields(store, defaults, "automation"))
        .child(
            editor::section(
                || tr("Schedule", "调度"),
                move || schedule.with(|s| s.timezone.clone()),
            )
            .child(schedule_picker(schedule))
            .child(schedule_controls(schedule)),
        );
    let footer = editor::footer()
        .child(editor::enabled_switch("automation-enabled", enabled))
        .child(editor::buttons(
            "automation",
            id.is_none(),
            close,
            move || {
                let cron = match schedule.with_untracked(Schedule::cron) {
                    Ok(cron) => cron,
                    Err(error) => {
                        notice.set(Some(error));
                        return;
                    }
                };
                let target = defaults.get_untracked();
                let confirm = !full_access && target.permission_mode == "full-access";
                let input = AutomationInput {
                    name: name.get_untracked(),
                    prompt: prompt.get_untracked(),
                    workspace_path: target.workspace_path,
                    provider: target.provider,
                    model: target.model,
                    effort: target.effort,
                    permission_mode: target.permission_mode,
                    cron,
                    enabled: enabled.get_untracked(),
                };
                editor::save_with_permission(confirm, move || {
                    spawn(async move {
                        let result = match id {
                            Some(id) => store.update_automation(id, input).await,
                            None => store.create_automation(input).await.map(|_| ()),
                        };
                        match result {
                            Ok(()) => close(),
                            Err(error) => notice.set(Some(error)),
                        }
                    });
                });
            },
        ));
    modal_dialog(
        "automation-editor-overlay",
        title,
        close,
        editor::card("automation-editor")
            .child(modal_header(title, "automation-editor-close", close))
            .child(scroll().flex_1().min_h(px(0.0)).w_full().child(sections))
            .child(editor::notice("automations-notice", notice))
            .child(footer),
    )
}

fn workspace_display_name(store: Store, path: &str) -> String {
    store
        .workspaces_signal()
        .with(|list| {
            list.iter()
                .find(|workspace| {
                    workspace.bot_owner.is_none() && workspace.path.get().as_ref() == path
                })
                .map(super::sidebar::workspace_display_name)
        })
        .unwrap_or_else(|| {
            std::path::Path::new(path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(path)
                .to_owned()
        })
}

// The bot and automation dialogs edit the same launch defaults. Keep the shared
// controls here so changing models, efforts and permissions has one behavior.
pub(super) mod editor;

mod schedule;

use schedule::{Schedule, schedule_controls, schedule_picker};
pub(crate) use schedule::{describe_cron, format_local_ms};
