//! Scheduled prompts, their sessions, and the automation editor.

use nsh_base::{SelectItem, collapsible, theme};
use nsh_core::prelude::*;
use nsh_core::{DialogButton, DialogButtonStyle};

use super::controls::{
    Button, ButtonTone, CHECK_ICON, CLOSE_ICON, ControlSize, FOLDER_ICON, IconButton, OptionRow,
    RowButton, SHIELD_ICON, SegmentedOption, SelectSize, SelectTriggerTone, agent_icon_tile,
    app_select, control_icon, modal_dialog, modal_header, segmented_control, select_trigger,
    switch_control,
};
use super::labels::{
    effort_label, permission_label, permission_mode_description, permission_mode_label,
};
use super::theme as ui_theme;
use super::usage::panel;
use crate::agent::events::{ModelInfo, PermissionMode};
use crate::agent::provider::{self, ProviderKind};
use crate::i18n::tr;
use crate::state::{
    Automation, AutomationId, AutomationInput, AutomationRun, AutomationRunStatus,
    AutomationRunTrigger, SchedulePreset, Store, classify_cron, local_timezone, next_occurrence_ms,
};
use crate::ui::pickers::{AgentModelSource, PickerFieldIds, PickerPresentation};

const PLUS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M12 5v14M5 12h14"/></svg>"#;
const SCHEDULE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 8a9 9 0 1 1 0 8M4 3v5h5m3-1v5l3 2"/></svg>"#;
const CHEVRON_RIGHT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;
const TIME_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M12 6v6l4 2"/></svg>"#;
const PLAY_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M6 4v16l14-8z"/></svg>"#;
pub(super) const TRASH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7"/></svg>"#;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Editor {
    New,
    Edit(AutomationId),
}

pub(super) fn automations_window(
    store: Store,
    selected: nsh_core::element::LinkedSignal<Option<AutomationId>>,
) -> impl IntoElement {
    let editing = signal(None::<Editor>);
    let notice = signal(None::<String>);
    let width = signal(Points::ZERO);
    let new = move || {
        notice.set(None);
        editing.set(Some(Editor::New));
    };
    let tasks = store.automations_signal();
    let content = element_ref();
    effect(move || {
        let _ = selected.get();
        content.scroll_to(Point::default(), false);
    });
    view().test_id("automations-window").flex_1().w_full().h_full().min_w(px(0.0))
        .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width))
        .bg(move || theme().background).text_color(move || theme().foreground)
        .child(panel::header(SCHEDULE_ICON, move || tr("Automations", "定时任务"))
            .child(view().window_drag(false).child(panel::action("automation-new", control_icon(PLUS_ICON, 16.0),
                move || tr("New automation…", "新建定时任务…"), move || panel::compact_header(width.get(), 380.0))
                .accessibility_label(move || Some(tr("New Automation", "新建定时任务").into())).on_press(new))))
        .child(scroll().element_ref(&content).flex_1().w_full().child(crate::ui::chat_column().test_id("automations-content")
            .child(editor::notice("automations-notice", notice))
            .child(when(move || tasks.with(Vec::is_empty), move || {
                panel::empty("automations-empty-icon", SCHEDULE_ICON, move || tr("No automations yet", "还没有定时任务"),
                    move || tr("Schedule a prompt to run in a workspace, then open the session to review the result.", "在工作区中定时运行提示词，然后打开会话查看结果。"))
                    .test_id("automations-empty")
                    .child(view().mt_4().child(panel::action("automation-empty-create", control_icon(PLUS_ICON, 16.0),
                        move || tr("New automation…", "新建定时任务…"), || false)
                        .min_h(px(40.0)).px_6().bg(move || theme().primary).text_color(move || theme().primary_foreground)
                        .border_color(AdaptiveColor::TRANSPARENT).hover(|s| s.bg(move || theme().primary.opacity(0.9)))
                        .on_press(new)))
            }).otherwise(move || {
                view().w_full().pt_10().pb_8()
                    .child(panel::heading(move || tr("Scheduled tasks", "任务计划"), local_timezone).mb_6())
                    .child(each(tasks, |task| task.id, move |task, _| {
                        let id = task.with_untracked(|task| task.id);
                        automation_row(store, task, editing, notice)
                            .style_when(move || selected.get().is_some_and(|key| key != id), |s| s.hidden())
                    }))
            }))))
        // Keep the list mounted: editing must not reset a history disclosure or scroll position.
        .child(when(move || editing.with(Option::is_some), move || {
            let original = match editing.get_untracked() {
                Some(Editor::Edit(id)) => tasks.with_untracked(|list| list.iter().find(|item| item.id == id).cloned()),
                _ => None,
            };
            editor_view(store, original, editing)
        }))
}

fn automation_row(
    store: Store,
    task: ReadSignal<Automation>,
    editing: Signal<Option<Editor>>,
    notice: Signal<Option<String>>,
) -> View {
    let id = task.with_untracked(|task| task.id);
    let runs = computed(move || {
        store.automation_runs_signal().with(|runs| {
            runs.iter()
                .rev()
                .filter(|run| run.automation_id == id)
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    let running = computed(move || runs.with(|runs| runs.iter().any(|run| run.status.is_active())));
    let open = signal(true);
    let expanded = computed(move || open.get() && runs.with(|list| !list.is_empty()));
    let width = signal(Points::ZERO);
    let stacked = computed(move || width.get().0 < 660.0 * font_scale());
    let small = computed(move || width.get().0 < 400.0 * font_scale());
    let action_label = move || {
        if running.get() {
            tr("Running…", "运行中…")
        } else {
            tr("Run now", "立即运行")
        }
    };
    let actions = view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap_3()
        .child(
            panel::action(
                &format!("automation-run-{id}"),
                dynamic(move || {
                    if running.get() {
                        live_icon().into_element()
                    } else {
                        control_icon(PLAY_ICON, 16.0).into_element()
                    }
                }),
                action_label,
                || false,
            )
            .disabled(move || running.get())
            .on_press(move || {
                spawn(async move {
                    if let Err(error) = store.run_automation_now(id).await {
                        notice.set(Some(error));
                    } else {
                        notice.set(None);
                        open.set(true);
                    }
                });
            }),
        )
        .child(
            Button::tr("Edit", "编辑")
                .tone(ButtonTone::Outline)
                .test_id(format!("automation-edit-{id}"))
                .on_press(move || {
                    notice.set(None);
                    editing.set(Some(Editor::Edit(id)));
                })
                .into_element(),
        )
        .child(
            IconButton::new(
                format!("automation-delete-{id}"),
                move || {
                    format!(
                        "{} {}",
                        tr("Delete automation", "删除定时任务"),
                        task.with(|a| a.name.clone())
                    )
                },
                control_icon(TRASH_ICON, 17.0),
            )
            .size(ControlSize::Lg)
            .on_press(move || confirm_delete_automation(store, task.get_untracked()))
            .into_element(),
        )
        .child(
            switch_control(
                &format!("automation-enabled-{id}"),
                move || task.with(|a| a.enabled),
                move |next| store.set_automation_enabled(id, *next),
                move || {
                    Some(
                        format!(
                            "{}: {}",
                            task.with(|a| a.name.clone()),
                            tr("Enabled", "启用")
                        )
                        .into(),
                    )
                },
            )
            .flex_none(),
        );
    let details = view()
        .flex_1()
        .min_w(px(0.0))
        .gap_2()
        .style_when(stacked, |s| s.flex_none().w_full())
        .child(
            text(move || task.with(|a| a.name.clone()))
                .text_size(px(17.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            text(move || {
                task.with(|a| {
                    let zone = if a.timezone == local_timezone() {
                        String::new()
                    } else {
                        format!(" {}", a.timezone)
                    };
                    format!(
                        "{}{zone}   ·   {}   /   {}",
                        describe_cron(&a.cron),
                        workspace_display_name(store, &a.workspace_path),
                        a.provider_kind()
                            .map(ProviderKind::display_name)
                            .unwrap_or(&a.provider)
                    )
                })
            })
            .text_sm()
            .text_color(move || theme().muted_foreground),
        )
        .child(
            text(move || {
                task.with(|a| {
                    if a.enabled {
                        format!(
                            "{} {}",
                            tr("Next run", "下次运行"),
                            format_local_ms(a.next_run_at)
                        )
                    } else {
                        tr("Paused", "已停用")
                    }
                })
            })
            .text_size(px(13.0))
            .text_color(move || theme().muted_foreground),
        );
    view()
        .test_id(&format!("automation-card-{id}"))
        .w_full()
        .flex_row()
        .items_start()
        .gap_5()
        .border_t_1()
        .border_t_color(move || theme().border)
        .py_7()
        .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width))
        .child(
            view()
                .size(px(44.0))
                .flex_none()
                .rounded_xl()
                .items_center()
                .justify_center()
                .style_when(small, |s| s.hidden())
                .bg(move || {
                    if expanded.get() {
                        theme().accent
                    } else {
                        theme().sidebar
                    }
                })
                .text_color(move || {
                    if expanded.get() {
                        ui_theme::accent_ink()
                    } else {
                        theme().foreground
                    }
                })
                .child(dynamic(move || {
                    control_icon(
                        if expanded.get() {
                            SCHEDULE_ICON
                        } else {
                            TIME_ICON
                        },
                        24.0,
                    )
                    .into_element()
                })),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap_5()
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_start()
                        .gap_3()
                        .style_when(stacked, |s| s.flex_col())
                        .child(details)
                        .child(actions),
                )
                .child(when(
                    move || runs.with(|list| !list.is_empty()),
                    move || run_history(store, id, runs, open, stacked),
                )),
        )
}

fn live_icon() -> impl IntoElement {
    let spin = motion();
    effect(move || {
        if reduce_motion() {
            spin.reset();
        } else {
            spin.play(MotionPreset::Spin);
        }
    });
    view()
        .bind_motion(&spin)
        .child(control_icon(ui_theme::signal_icon(), 16.0))
}

fn run_history(
    store: Store,
    id: AutomationId,
    runs: Memo<Vec<AutomationRun>>,
    open: Signal<bool>,
    stacked: Memo<bool>,
) -> impl IntoElement {
    let angle = animated_value(90.0);
    effect(move || {
        let target = if open.get() { 90.0 } else { 0.0 };
        if reduce_motion() {
            angle.set(target);
        } else {
            let _ = angle.timing(target, 140.0_f32, Easing::EaseOut);
        }
    });
    let title = move || tr("Run history", "运行记录");
    view()
        .test_id(&format!("automation-history-{id}"))
        .w_full()
        .rounded_2xl()
        .bg(move || theme().sidebar)
        .p_3()
        .child(
            collapsible()
                .open(open)
                .reveal(true)
                .child(
                    RowButton::new(title)
                        .test_id(format!("automation-history-toggle-{id}"))
                        .expanded(move || open.get())
                        .on_press(move || open.set(!open.get_untracked()))
                        .child(
                            text(title)
                                .flex_1()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            view()
                                .bind_rotate(&angle)
                                .text_color(move || theme().muted_foreground)
                                .child(control_icon(CHEVRON_RIGHT_ICON, 16.0)),
                        )
                        .into_element(),
                )
                .content(view().w_full().px_2().child(each(
                    runs,
                    |run| run.id,
                    move |run, index| run_row(store, run, index, stacked),
                ))),
        )
}

fn run_row(
    store: Store,
    run: ReadSignal<AutomationRun>,
    index: ReadSignal<usize>,
    stacked: Memo<bool>,
) -> impl IntoElement {
    let id = run.with_untracked(|run| run.id);
    let status = computed(move || run.with(|r| r.status));
    let icon = dynamic(move || {
        let (icon, tone) = match status.get() {
            AutomationRunStatus::Running | AutomationRunStatus::Queued => {
                return live_icon().into_element();
            }
            AutomationRunStatus::Succeeded => (CHECK_ICON, ui_theme::success_color()),
            AutomationRunStatus::Skipped => (TIME_ICON, theme().muted_foreground),
            AutomationRunStatus::Failed | AutomationRunStatus::Cancelled => {
                (panel::WARNING_ICON, theme().destructive)
            }
        };
        view()
            .text_color(tone)
            .child(control_icon(icon, 17.0))
            .into_element()
    });
    view()
        .test_id(&format!("automation-run-row-{id}"))
        .w_full()
        .py_1()
        .gap_1()
        .style_when(
            move || index.get() > 0,
            |s| s.border_t_1().border_t_color(move || theme().input),
        )
        .child(
            view()
                .w_full()
                .min_h(px(38.0))
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .w(relative(0.23))
                        .style_when(stacked, |s| s.w_full())
                        .child(icon)
                        .child(
                            text(move || run_status_label(status.get()))
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM),
                        ),
                )
                .child(
                    text(move || format_local_ms(run.with(|r| r.scheduled_for)))
                        .text_sm()
                        .tabular_nums()
                        .w(relative(0.29))
                        .style_when(stacked, |s| s.w_full())
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    text(move || {
                        run.with(|r| match r.trigger {
                            AutomationRunTrigger::Manual => tr("Manual", "手动"),
                            AutomationRunTrigger::Scheduled => tr("Scheduled", "计划运行"),
                        })
                    })
                    .flex_1()
                    .min_w(px(80.0))
                    .text_size(px(13.0))
                    .text_color(move || theme().muted_foreground),
                )
                .child(when(
                    move || run.with(|r| r.session_id.is_some()),
                    move || {
                        view().child(
                            RowButton::new(move || tr("Open session", "打开会话"))
                                .test_id(format!("automation-run-open-{id}"))
                                .on_press(move || {
                                    if let Some(session) = run.with_untracked(|r| r.session_id) {
                                        store.focus_session(session);
                                    }
                                })
                                .child(
                                    text(move || tr("Open session", "打开会话"))
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::MEDIUM),
                                )
                                .child(control_icon(CHEVRON_RIGHT_ICON, 15.0))
                                .into_element(),
                        )
                    },
                )),
        )
        .child(when(
            move || run.with(|r| r.error.as_ref().is_some_and(|s| !s.is_empty())),
            move || {
                text(move || run.with(|r| r.error.clone().unwrap_or_default()))
                    .text_size(px(13.0))
                    .text_color(move || theme().destructive)
                    .selectable(true)
                    .pb_2()
            },
        ))
}

fn confirm_delete_automation(store: Store, task: Automation) {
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

fn run_status_label(status: AutomationRunStatus) -> String {
    match status {
        AutomationRunStatus::Queued => tr("Queued", "排队中"),
        AutomationRunStatus::Running => tr("Running", "运行中"),
        AutomationRunStatus::Succeeded => tr("Succeeded", "成功"),
        AutomationRunStatus::Failed => tr("Failed", "失败"),
        AutomationRunStatus::Skipped => tr("Skipped", "已跳过"),
        AutomationRunStatus::Cancelled => tr("Cancelled", "已取消"),
    }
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

use schedule::{Schedule, describe_cron, format_local_ms, schedule_controls, schedule_picker};
