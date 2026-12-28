//! Scheduled prompts, their sessions, and the automation editor.

use nsh_base::{SelectEntry, SelectItem, collapsible, theme};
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
                move || tr("New automation…", "新建定时任务…"), move || width.get().0 < 380.0 * font_scale())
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum FormPreset {
    Hourly,
    Daily,
    Weekdays,
    Weekly,
    Custom,
}

#[derive(Clone, PartialEq)]
struct Schedule {
    preset: FormPreset,
    hour: String,
    minute: String,
    weekday: u8,
    cron: String,
    timezone: String,
}

impl Schedule {
    fn new(task: Option<&Automation>) -> Self {
        let cron = task.map_or("0 9 * * *", |a| a.cron.as_str());
        let (preset, hour, minute, weekday) = match classify_cron(cron) {
            Ok(SchedulePreset::Hourly { minute }) => (FormPreset::Hourly, 9, minute, 1),
            Ok(SchedulePreset::Daily { hour, minute }) => (FormPreset::Daily, hour, minute, 1),
            Ok(SchedulePreset::Weekdays { hour, minute }) => {
                (FormPreset::Weekdays, hour, minute, 1)
            }
            Ok(SchedulePreset::Weekly {
                weekday,
                hour,
                minute,
            }) => (FormPreset::Weekly, hour, minute, weekday),
            _ => (FormPreset::Custom, 9, 0, 1),
        };
        Self {
            preset,
            hour: format!("{hour:02}"),
            minute: format!("{minute:02}"),
            weekday,
            cron: cron.to_owned(),
            timezone: task.map_or_else(local_timezone, |a| a.timezone.clone()),
        }
    }

    fn cron(&self) -> Result<String, String> {
        if self.preset == FormPreset::Custom {
            return Ok(self.cron.trim().to_owned());
        }
        let minute = self
            .minute
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|m| *m <= 59)
            .ok_or_else(|| tr("Minute is invalid.", "分钟无效。"))?;
        if self.preset == FormPreset::Hourly {
            return Ok(format!("{minute} * * * *"));
        }
        let hour = self
            .hour
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|h| *h <= 23)
            .ok_or_else(|| tr("Hour is invalid.", "小时无效。"))?;
        let days = match self.preset {
            FormPreset::Weekly => self.weekday.min(6).to_string(),
            FormPreset::Weekdays => "1-5".to_owned(),
            _ => "*".to_owned(),
        };
        Ok(format!("{minute} {hour} * * {days}"))
    }

    fn preview(&self) -> String {
        let Ok(cron) = self.cron() else {
            return tr("Enter a valid schedule.", "请输入有效的调度时间。");
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let Ok(next) = next_occurrence_ms(&cron, &self.timezone, now) else {
            return tr("Cron expression is invalid.", "Cron 表达式无效。");
        };
        format!(
            "{} · {} {}",
            describe_cron(&cron),
            tr("next run", "下次运行"),
            format_local_ms(next)
        )
    }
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

fn schedule_picker(schedule: Signal<Schedule>) -> impl IntoElement {
    let picker = segmented_control(
        "Schedule",
        "调度",
        move || schedule.with(|s| s.preset),
        move |preset| {
            schedule.update(|s| {
                if s.preset == preset {
                    return;
                }
                if preset == FormPreset::Custom
                    && let Ok(cron) = s.cron()
                {
                    s.cron = cron;
                }
                s.preset = preset;
            });
        },
        [
            (
                FormPreset::Hourly,
                "automation-preset-hourly",
                "Hourly",
                "每小时",
            ),
            (
                FormPreset::Daily,
                "automation-preset-daily",
                "Daily",
                "每天",
            ),
            (
                FormPreset::Weekdays,
                "automation-preset-weekdays",
                "Weekdays",
                "工作日",
            ),
            (
                FormPreset::Weekly,
                "automation-preset-weekly",
                "Weekly",
                "每周",
            ),
            (
                FormPreset::Custom,
                "automation-preset-custom",
                "Custom",
                "自定义",
            ),
        ]
        .into_iter()
        .map(|(value, test_id, label_en, label_zh)| SegmentedOption {
            value,
            test_id,
            label_en,
            label_zh,
            icon: None,
        })
        .collect(),
    );
    // Keep every preset selectable at large text sizes as the dialog narrows.
    scroll().horizontal().w_full().child(
        view()
            .w_full()
            .min_w(move || px(480.0 * font_scale()))
            .child(picker),
    )
}

fn schedule_controls(schedule: Signal<Schedule>) -> impl IntoElement {
    let preset = computed(move || schedule.with(|s| s.preset));
    view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_3()
        .child(
            when(
                move || preset.get() == FormPreset::Custom,
                move || {
                    view()
                        .flex_row()
                        .items_center()
                        .flex_wrap()
                        .gap_3()
                        .flex_grow(1.0)
                        .basis(px(328.0))
                        .min_w(px(0.0))
                        .child(editor::label(|| tr("Cron expression", "Cron 表达式")))
                        .child(
                            editor::input("automation-cron", || {
                                tr("Cron expression", "Cron 表达式")
                            })
                            .flex_1()
                            .min_w(px(144.0))
                            .font_family("monospace")
                            .placeholder("0 9 * * *")
                            .value(move || schedule.with(|s| s.cron.clone()))
                            .on_change(move |value: &str| {
                                schedule.update(|s| s.cron = value.to_owned())
                            }),
                        )
                },
            )
            .otherwise(move || {
                view()
                    .flex_row()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(editor::label(move || {
                        if preset.get() == FormPreset::Hourly {
                            tr("Minute", "分钟")
                        } else {
                            tr("Start time", "开始时间")
                        }
                    }))
                    .child(when(
                        move || preset.get() != FormPreset::Hourly,
                        move || {
                            view()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    editor::input("automation-hour", || tr("Hour", "小时"))
                                        .w(px(56.0))
                                        .font_family("monospace")
                                        .value(move || schedule.with(|s| s.hour.clone()))
                                        .placeholder("09")
                                        .on_change(move |value: &str| {
                                            schedule.update(|s| s.hour = value.to_owned())
                                        }),
                                )
                                .child(text(":").text_sm())
                        },
                    ))
                    .child(
                        editor::input("automation-minute", || tr("Minute", "分钟"))
                            .w(px(56.0))
                            .font_family("monospace")
                            .value(move || schedule.with(|s| s.minute.clone()))
                            .placeholder("00")
                            .on_change(move |value: &str| {
                                schedule.update(|s| s.minute = value.to_owned())
                            }),
                    )
                    .child(when(
                        move || preset.get() == FormPreset::Weekly,
                        move || weekday_select(schedule),
                    ))
            }),
        )
        .child(
            view()
                .basis(px(220.0))
                .flex_grow(1.0)
                .min_w(px(0.0))
                .gap_1()
                .child(
                    text(move || schedule.with(Schedule::preview))
                        .test_id("automation-schedule-preview")
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                )
                .child(when(
                    move || preset.get() == FormPreset::Custom,
                    move || {
                        text(move || {
                            tr(
                                "Five fields: minute hour day month weekday.",
                                "共五段：分钟 小时 日 月 星期。",
                            )
                        })
                        .text_xs()
                        .text_color(move || theme().muted_foreground)
                    },
                )),
        )
}

fn weekday_select(schedule: Signal<Schedule>) -> impl IntoElement {
    let open = signal(false);
    let trigger = select_trigger(
        "automation-weekday",
        SelectTriggerTone::Outlined(SelectSize::Regular),
        true,
        move || open.get(),
        move || weekday_label(schedule.with(|s| s.weekday)),
        None,
        move || theme().foreground,
    );
    view().w(px(146.0)).child(app_select(
        open,
        true,
        move || {
            (0..=6)
                .map(|day| SelectItem::new(day.to_string(), weekday_label(day)))
                .collect()
        },
        move || Some(schedule.with(|s| s.weekday.to_string()).into()),
        move |value| {
            if let Some(day) = value.as_deref().and_then(|v| v.parse::<u8>().ok()) {
                schedule.update(|s| s.weekday = day.min(6));
            }
        },
        |_| {},
        move || Some(tr("Weekday", "星期").into()),
        move || tr("No weekdays available.", "暂无可选星期。"),
        move |entry| {
            let value = entry.value.clone();
            OptionRow::new(
                format!("automation-weekday-option-{value}"),
                entry.title.to_string(),
            )
            .selected(move || schedule.with(|s| s.weekday.to_string() == value.as_ref()))
            .into_element()
        },
        trigger,
    ))
}

fn describe_cron(cron: &str) -> String {
    match classify_cron(cron) {
        Ok(SchedulePreset::Hourly { minute: 0 }) => tr("Every hour", "每小时"),
        Ok(SchedulePreset::Hourly { minute }) => {
            if crate::i18n::chinese() {
                format!("每小时第 {minute} 分")
            } else {
                format!("Every hour at minute {minute}")
            }
        }
        Ok(SchedulePreset::Daily { hour, minute }) => {
            format!("{} {hour:02}:{minute:02}", tr("Daily at", "每天"))
        }
        Ok(SchedulePreset::Weekdays { hour, minute }) => {
            format!("{} {hour:02}:{minute:02}", tr("Weekdays at", "工作日"))
        }
        Ok(SchedulePreset::Weekly {
            weekday,
            hour,
            minute,
        }) => {
            if crate::i18n::chinese() {
                format!("每{} {hour:02}:{minute:02}", weekday_label(weekday))
            } else {
                format!("Every {} at {hour:02}:{minute:02}", weekday_label(weekday))
            }
        }
        _ => cron.to_owned(),
    }
}

fn weekday_label(day: u8) -> String {
    match day % 7 {
        0 => tr("Sunday", "周日"),
        1 => tr("Monday", "周一"),
        2 => tr("Tuesday", "周二"),
        3 => tr("Wednesday", "周三"),
        4 => tr("Thursday", "周四"),
        5 => tr("Friday", "周五"),
        _ => tr("Saturday", "周六"),
    }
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

fn format_local_ms(ms: u64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(i64::try_from(ms).unwrap_or_default())
        .single()
        .map(|time| time.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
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
pub(super) mod editor {
    use super::*;
    use crate::ui::controls::{FIELD_HEIGHT, FIELD_RADIUS};
    use nsh_core::element::{Input, input as text_input};

    const DEFAULT: &str = "__default__";
    const LOADING: &str = "__loading__";
    const STANDALONE: &str = "__standalone__";

    #[derive(Clone, PartialEq)]
    pub(crate) struct Target {
        pub workspace_path: String,
        pub provider: String,
        pub model: Option<ModelInfo>,
        pub effort: Option<String>,
        pub permission_mode: String,
    }

    impl Target {
        pub(crate) fn new(store: Store, standalone: bool) -> Self {
            let workspace_path = if standalone {
                String::new()
            } else {
                store.workspaces_signal().with_untracked(|list| {
                    list.iter()
                        .find(|w| w.bot_owner.is_none())
                        .map(|w| w.path.get_untracked().to_string())
                        .unwrap_or_default()
                })
            };
            Self {
                workspace_path,
                provider: store.effective_default_agent().as_str().to_owned(),
                model: None,
                effort: None,
                permission_mode: "ask".to_owned(),
            }
        }

        fn kind(&self) -> ProviderKind {
            ProviderKind::from_name(&self.provider).unwrap_or(ProviderKind::Claude)
        }
    }

    pub(crate) fn card(id: &str) -> View {
        view()
            .test_id(id)
            .w(px(704.0))
            .max_w(relative(0.94))
            .h(px(760.0))
            .max_h(relative(0.94))
            .rounded(px(22.0))
            .border_curve(BorderCurve::Continuous)
            .border_1()
            .border_color(move || theme().border)
            .bg(move || theme().card)
            .text_color(move || theme().foreground)
            .shadow_lg()
            .overflow_hidden()
    }

    pub(crate) fn label(label: impl Fn() -> String + 'static) -> impl IntoElement {
        text(label)
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .text_color(move || theme().foreground)
    }

    pub(crate) fn field(title: impl Fn() -> String + 'static, control: impl IntoElement) -> View {
        view()
            .min_w(px(0.0))
            .gap_2()
            .child(label(title))
            .child(control)
    }

    pub(crate) fn input(id: &str, title: impl Fn() -> String + 'static) -> Input {
        text_input()
            .test_id(id)
            .accessible(true)
            .role(AccessibilityRole::Textbox)
            .label(title)
            .auto_capitalize(AutoCapitalize::None)
            .auto_correct(false)
            .placeholder_color(move || nsh_core::element::color(theme().muted_foreground))
            .text_size(px(13.0))
            .text_color(move || theme().foreground)
            .bg(move || theme().card)
            .min_w(px(0.0))
            .w_full()
            .h(px(FIELD_HEIGHT))
            .px_3()
            .rounded(px(FIELD_RADIUS))
            .border_1()
            .border_color(move || theme().input)
            .focus(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
    }

    pub(crate) fn section(
        title: impl Fn() -> String + 'static,
        note: impl Fn() -> String + 'static,
    ) -> View {
        view()
            .w_full()
            .mt_1()
            .border_t_1()
            .border_t_color(move || theme().border)
            .pt_4()
            .gap_3()
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        text(title)
                            .role(AccessibilityRole::Header)
                            .accessibility_level(2)
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        text(note)
                            .text_size(px(13.0))
                            .text_color(move || theme().muted_foreground),
                    ),
            )
    }

    pub(crate) fn footer() -> View {
        view()
            .w_full()
            .flex_none()
            .px_6()
            .py_5()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_3()
            .border_t_1()
            .border_t_color(move || theme().border)
    }

    pub(crate) fn enabled_switch(id: &str, enabled: Signal<bool>) -> View {
        view()
            .flex_row()
            .items_center()
            .gap_3()
            .child(switch_control(
                id,
                move || enabled.get(),
                move |value| enabled.set(*value),
                move || {
                    Some(
                        format!(
                            "{}: {}",
                            tr("Enabled", "启用"),
                            if enabled.get() {
                                tr("On", "已开启")
                            } else {
                                tr("Off", "已关闭")
                            }
                        )
                        .into(),
                    )
                },
            ))
            .child(label(|| tr("Enabled", "启用")))
    }

    pub(crate) fn buttons(
        prefix: &'static str,
        create: bool,
        close: impl Fn() + 'static,
        save: impl Fn() + 'static,
    ) -> View {
        view()
            .flex_row()
            .flex_grow(1.0)
            .flex_wrap()
            .justify_end()
            .gap_3()
            .child(
                Button::tr("Cancel", "取消")
                    .tone(ButtonTone::Outline)
                    .size(ControlSize::Lg)
                    .test_id(format!("{prefix}-cancel"))
                    .on_press(close)
                    .into_element(),
            )
            .child(
                Button::new(move || {
                    if create {
                        tr("Create", "创建")
                    } else {
                        tr("Save", "保存")
                    }
                })
                .size(ControlSize::Lg)
                .tone(ButtonTone::Primary)
                .test_id(format!("{prefix}-save"))
                .on_press(save)
                .into_element(),
            )
    }

    pub(crate) fn notice(id: &'static str, notice: Signal<Option<String>>) -> impl IntoElement {
        when(
            move || notice.with(Option::is_some),
            move || {
                view()
                    .test_id(id)
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_6()
                    .py_2()
                    .bg(move || ui_theme::token_color("danger-bg", theme().muted))
                    .child(
                        text(move || notice.get().unwrap_or_default())
                            .flex_1()
                            .min_w(px(0.0))
                            .role(AccessibilityRole::Alert)
                            .accessibility_live_region(|| nsh_core::LiveRegion::Assertive)
                            .text_size(px(13.0))
                            .text_color(move || theme().destructive),
                    )
                    .child(
                        IconButton::new(
                            format!("{id}-dismiss"),
                            move || tr("Dismiss", "关闭"),
                            control_icon(CLOSE_ICON, 16.0),
                        )
                        .on_press(move || notice.set(None))
                        .into_element(),
                    )
            },
        )
    }

    pub(crate) fn save_with_permission(confirm: bool, save: impl FnOnce() + 'static) {
        if !confirm {
            save();
            return;
        }
        let copy = peno_chat_presentation::full_access_confirmation(crate::i18n::chinese());
        spawn(async move {
            let answer = nsh_core::element::dialog(AlertDialogRequest {
                id: 0,
                title: Some(copy.title.to_owned()),
                message: Some(copy.message.to_owned()),
                buttons: vec![
                    DialogButton {
                        text: tr("Cancel", "取消"),
                        style: DialogButtonStyle::Cancel,
                    },
                    DialogButton {
                        text: copy.confirm.to_owned(),
                        style: DialogButtonStyle::Destructive,
                    },
                ],
                cancelable: true,
                sheet: false,
                input: None,
            })
            .await;
            if answer.index == 1 {
                save();
            }
        });
    }

    pub(crate) fn target_fields(
        store: Store,
        target: Signal<Target>,
        prefix: &'static str,
    ) -> View {
        let standalone = prefix == "bot";
        let selection = computed(move || target.with(|t| (t.kind(), t.model.clone())));
        effect(move || {
            let (kind, model) = selection.get();
            if standalone {
                store.ensure_agent_models_loaded(kind);
            }
            if let Some(model) = model.as_ref() {
                store.ensure_agent_model_efforts_loaded(kind, model);
            }
        });
        let efforts = computed(move || {
            selection.with(|(kind, model)| store.agent_model_effort_options(*kind, model.as_ref()))
        });
        effect(move || {
            let Some(current) = target.with(|t| t.effort.clone()) else {
                return;
            };
            let (kind, model) = selection.get();
            if store.agent_model_effort_options_known(kind, model.as_ref())
                && !efforts.with(|list| list.iter().any(|o| o.id == current))
            {
                target.update(|t| t.effort = None);
            }
        });
        let pair = || view().w_full().flex_row().flex_wrap().gap_5();
        let half = |field: View| {
            field
                .basis(move || px(224.0 * font_scale()))
                .flex_grow(1.0)
                .flex_shrink(1.0)
        };
        view()
            .w_full()
            .gap_4()
            .child(
                pair()
                    .child(half(field(
                        move || {
                            if standalone {
                                tr("Workspace (optional)", "工作区（可选）")
                            } else {
                                tr("Workspace", "工作区")
                            }
                        },
                        workspace_select(store, target, prefix, standalone),
                    )))
                    .child(half(field(
                        || tr("Agent", "智能体"),
                        agent_select(store, target, prefix),
                    ))),
            )
            .child(
                pair()
                    .child(half(field(
                        || tr("Model", "模型"),
                        model_select(store, target, prefix),
                    )))
                    .child(when(
                        move || efforts.with(|list| !list.is_empty()),
                        move || {
                            half(field(
                                || tr("Thinking level", "思考程度"),
                                effort_select(store, target, prefix, efforts),
                            ))
                        },
                    )),
            )
            .child(field(
                || tr("Permissions", "权限"),
                permission_select(target, prefix),
            ))
    }

    fn workspace_select(
        store: Store,
        target: Signal<Target>,
        prefix: &'static str,
        standalone: bool,
    ) -> impl IntoElement {
        let open = signal(false);
        let trigger = select_trigger(
            &format!("{prefix}-workspace"),
            SelectTriggerTone::Outlined(SelectSize::Regular),
            true,
            move || open.get(),
            move || {
                target.with(|t| {
                    if !t.workspace_path.is_empty() {
                        workspace_display_name(store, &t.workspace_path)
                    } else if standalone {
                        tr("None (standalone)", "无（独立运行）")
                    } else {
                        tr("Select a workspace", "选择工作区")
                    }
                })
            },
            Some(
                view()
                    .text_color(move || theme().muted_foreground)
                    .child(control_icon(FOLDER_ICON, 17.0))
                    .into_element(),
            ),
            move || theme().foreground,
        );
        app_select(
            open,
            true,
            move || {
                let mut items = Vec::new();
                if standalone {
                    items.push(SelectItem::new(
                        STANDALONE,
                        tr("None (standalone)", "无（独立运行）"),
                    ));
                }
                store.workspaces_signal().with(|list| {
                    items.extend(
                        list.iter()
                            .filter(|w| w.bot_owner.is_none())
                            .map(|workspace| {
                                SelectItem::new(
                                    workspace.path.get(),
                                    crate::ui::sidebar::workspace_display_name(workspace),
                                )
                            }),
                    )
                });
                items
            },
            move || {
                target.with(|t| {
                    if t.workspace_path.is_empty() {
                        standalone.then(|| STANDALONE.into())
                    } else {
                        Some(t.workspace_path.clone().into())
                    }
                })
            },
            move |value| {
                if let Some(path) = value.as_deref() {
                    target.update(|t| {
                        t.workspace_path = if path == STANDALONE {
                            String::new()
                        } else {
                            path.to_owned()
                        }
                    });
                }
            },
            |_| {},
            move || Some(tr("Workspace", "工作区").into()),
            move || tr("No workspaces available.", "暂无可选工作区。"),
            move |entry| {
                let path = entry.value.to_string();
                let own = path == STANDALONE;
                OptionRow::new(
                    format!("{prefix}-workspace-option-{}", entry.index),
                    entry.title.to_string(),
                )
                .leading(control_icon(FOLDER_ICON, 16.0))
                .description(if own {
                    tr(
                        "Runs in the bot's own home folder.",
                        "在 Bot 自己的主目录中运行。",
                    )
                } else {
                    path.clone()
                })
                .selected(move || {
                    target.with(|t| {
                        if own {
                            t.workspace_path.is_empty()
                        } else {
                            t.workspace_path == path
                        }
                    })
                })
                .into_element()
            },
            trigger,
        )
    }

    fn agent_select(
        store: Store,
        target: Signal<Target>,
        prefix: &'static str,
    ) -> impl IntoElement {
        let open = signal(false);
        let kind = computed(move || target.with(Target::kind));
        let trigger = select_trigger(
            &format!("{prefix}-agent"),
            SelectTriggerTone::Outlined(SelectSize::Regular),
            true,
            move || open.get(),
            move || {
                target.with(|t| {
                    ProviderKind::from_name(&t.provider)
                        .map(ProviderKind::display_name)
                        .unwrap_or("—")
                        .to_owned()
                })
            },
            Some(dynamic(move || {
                agent_icon_tile(kind.get(), 20.0).into_element()
            })),
            move || theme().foreground,
        );
        app_select(
            open,
            true,
            move || {
                store
                    .selectable_agents()
                    .into_iter()
                    .map(|kind| SelectItem::new(kind.as_str(), kind.display_name()))
                    .collect()
            },
            move || Some(target.with(|t| t.provider.clone()).into()),
            move |value| {
                let Some(kind) = value.as_deref().and_then(ProviderKind::from_name) else {
                    return;
                };
                store.ensure_agent_models_loaded(kind);
                target.update(|t| {
                    t.provider = kind.as_str().to_owned();
                    t.model = None;
                    t.effort = None;
                    if !provider::provider(kind)
                        .permission_modes()
                        .iter()
                        .any(|mode| mode.as_str() == t.permission_mode)
                    {
                        t.permission_mode = "ask".to_owned();
                    }
                });
            },
            |_| {},
            move || Some(tr("Agent", "智能体").into()),
            move || tr("No agents available.", "暂无可选智能体。"),
            move |entry| {
                let value = entry.value.to_string();
                let mut row = OptionRow::new(
                    format!("{prefix}-agent-option-{value}"),
                    entry.title.to_string(),
                );
                if let Some(kind) = ProviderKind::from_name(&value) {
                    row = row
                        .leading(agent_icon_tile(kind, 24.0))
                        .description(kind.command());
                }
                row.selected(move || target.with(|t| t.provider == value))
                    .into_element()
            },
            trigger,
        )
    }

    fn load_models(store: Store, target: Signal<Target>, opened: bool) {
        if !opened {
            return;
        }
        let target = target.get_untracked();
        store.ensure_agent_models_loaded(target.kind());
        if let Some(model) = target.model.as_ref() {
            store.ensure_agent_model_efforts_loaded(target.kind(), model);
        }
    }

    fn model_title(model: &ModelInfo) -> String {
        if model.name.is_empty() {
            model.id.clone()
        } else {
            model.name.clone()
        }
    }

    fn model_select(
        store: Store,
        target: Signal<Target>,
        prefix: &'static str,
    ) -> impl IntoElement {
        let open = signal(false);
        let selected = computed(move || {
            target.with(|t| {
                t.model
                    .as_ref()
                    .and_then(|model| {
                        store
                            .agent_model_catalog(t.kind())
                            .models
                            .iter()
                            .find(|option| model.same_model(option))
                            .map(ModelInfo::key)
                    })
                    .unwrap_or_else(|| DEFAULT.to_owned())
            })
        });
        let trigger = select_trigger(
            &format!("{prefix}-model"),
            SelectTriggerTone::Outlined(SelectSize::Regular),
            true,
            move || open.get(),
            move || {
                target.with(|t| {
                    t.model
                        .as_ref()
                        .map(model_title)
                        .unwrap_or_else(|| tr("Default", "默认"))
                })
            },
            None,
            move || theme().foreground,
        );
        app_select(
            open,
            true,
            move || {
                let catalog = store.agent_model_catalog(target.with(Target::kind));
                let mut items = vec![SelectItem::new(DEFAULT, tr("Default", "默认"))];
                if catalog.loaded {
                    items.extend(
                        catalog
                            .models
                            .iter()
                            .map(|model| SelectItem::new(model.key(), model_title(model))),
                    );
                } else {
                    items.push(
                        SelectItem::new(LOADING, tr("Loading models…", "正在加载模型…"))
                            .disabled(true),
                    );
                }
                items
            },
            move || Some(selected.get().into()),
            move |value| {
                let kind = target.with_untracked(Target::kind);
                let model = match value.as_deref() {
                    Some(DEFAULT) | None => None,
                    Some(key) => {
                        let Some(model) = store
                            .agent_model_catalog(kind)
                            .models
                            .into_iter()
                            .find(|model| model.key() == key)
                        else {
                            return;
                        };
                        Some(model)
                    }
                };
                // A newly selected model may still be probing its reasoning levels.
                // Never carry a hidden override across that gap or into a quick save.
                let available = store.agent_model_effort_options(kind, model.as_ref());
                target.update(|t| {
                    if t.model != model {
                        t.effort = t
                            .effort
                            .take()
                            .filter(|level| available.iter().any(|o| &o.id == level));
                        t.model = model;
                    }
                });
            },
            move |opened| load_models(store, target, opened),
            move || Some(tr("Model", "模型").into()),
            move || tr("No models available.", "暂无可选模型。"),
            move |entry: &SelectEntry| {
                let key = entry.value.to_string();
                let id = match key.as_str() {
                    DEFAULT => "default",
                    LOADING => "loading",
                    other => other,
                };
                let mut row = OptionRow::new(
                    format!("{prefix}-model-option-{id}"),
                    entry.title.to_string(),
                );
                if let Some(multiplier) = store
                    .agent_model_catalog(target.with(Target::kind))
                    .models
                    .into_iter()
                    .find(|model| model.key() == key)
                    .and_then(|model| model.credit_multiplier)
                {
                    row = row
                        .badge_with_test_id(format!("{prefix}-model-multiplier-{key}"), multiplier);
                }
                row.selected(move || selected.get() == key).into_element()
            },
            trigger,
        )
    }

    fn effort_select(
        store: Store,
        target: Signal<Target>,
        prefix: &'static str,
        efforts: Memo<Vec<crate::agent::events::EffortOption>>,
    ) -> impl IntoElement {
        let open = signal(false);
        let selected = move || {
            target.with(|t| {
                t.effort
                    .clone()
                    .filter(|id| !id.is_empty())
                    .unwrap_or_else(|| DEFAULT.to_owned())
            })
        };
        let trigger = select_trigger(
            &format!("{prefix}-effort"),
            SelectTriggerTone::Outlined(SelectSize::Regular),
            true,
            move || open.get(),
            move || {
                let value = selected();
                if value == DEFAULT {
                    tr("Default", "默认")
                } else {
                    effort_label(&value, None)
                }
            },
            None,
            move || theme().foreground,
        );
        app_select(
            open,
            true,
            move || {
                let mut items = vec![SelectItem::new(DEFAULT, tr("Default", "默认"))];
                efforts.with(|options| {
                    items.extend(options.iter().map(|option| {
                        SelectItem::new(
                            option.id.clone(),
                            effort_label(&option.id, Some(&option.label)),
                        )
                    }))
                });
                items
            },
            move || Some(selected().into()),
            move |value| {
                target.update(|t| {
                    t.effort = value
                        .as_deref()
                        .filter(|v| *v != DEFAULT && !v.is_empty())
                        .map(str::to_owned)
                });
            },
            move |opened| load_models(store, target, opened),
            move || Some(tr("Thinking level", "思考程度").into()),
            move || tr("No thinking levels available.", "暂无可选思考程度。"),
            move |entry| {
                let value = entry.value.to_string();
                let id = if value == DEFAULT { "default" } else { &value };
                OptionRow::new(
                    format!("{prefix}-effort-option-{id}"),
                    entry.title.to_string(),
                )
                .selected(move || selected() == value)
                .into_element()
            },
            trigger,
        )
    }

    fn permission_select(target: Signal<Target>, prefix: &'static str) -> impl IntoElement {
        let open = signal(false);
        let trigger = select_trigger(
            &format!("{prefix}-permission"),
            SelectTriggerTone::Outlined(SelectSize::Regular),
            true,
            move || open.get(),
            move || target.with(|t| permission_label(&t.permission_mode)),
            Some(
                view()
                    .text_color(move || theme().muted_foreground)
                    .child(control_icon(SHIELD_ICON, 17.0))
                    .into_element(),
            ),
            move || {
                if target.with(|t| t.permission_mode == "full-access") {
                    theme().destructive
                } else {
                    theme().foreground
                }
            },
        );
        app_select(
            open,
            true,
            move || {
                provider::provider(target.with(Target::kind))
                    .permission_modes()
                    .iter()
                    .map(|mode| SelectItem::new(mode.as_str(), permission_mode_label(*mode)))
                    .collect()
            },
            move || Some(target.with(|t| t.permission_mode.clone()).into()),
            move |value| {
                if let Some(mode) = value.as_deref().and_then(PermissionMode::from_name) {
                    target.update(|t| t.permission_mode = mode.as_str().to_owned());
                }
            },
            |_| {},
            move || Some(tr("Permissions", "权限").into()),
            move || tr("No permission modes available.", "暂无可选权限模式。"),
            move |entry| {
                let value = entry.value.to_string();
                let mut row = OptionRow::new(
                    format!("{prefix}-permission-option-{value}"),
                    entry.title.to_string(),
                );
                if let Some(mode) = PermissionMode::from_name(&value) {
                    row = row
                        .description(permission_mode_description(mode))
                        .title_color(move || {
                            if mode == PermissionMode::FullAccess {
                                theme().destructive
                            } else {
                                theme().foreground
                            }
                        })
                        .leading(
                            view()
                                .text_color(move || {
                                    if mode == PermissionMode::FullAccess {
                                        theme().destructive
                                    } else {
                                        theme().muted_foreground
                                    }
                                })
                                .child(control_icon(SHIELD_ICON, 16.0)),
                        );
                }
                row.selected(move || target.with(|t| t.permission_mode == value))
                    .into_element()
            },
            trigger,
        )
    }
}
