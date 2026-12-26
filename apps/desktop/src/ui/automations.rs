//! Automations window: list, editor and run history.

use nsh_base::theme;
use nsh_base::{SelectEntry, SelectItem};
use nsh_core::element::{ImageSrc, input, svg};
use nsh_core::prelude::*;
use nsh_core::{DialogButton, DialogButtonStyle};

use super::controls::{
    Button, ButtonTone, ControlSize, FIELD_BORDER_OPACITY, FIELD_HEIGHT, FIELD_RADIUS, FOLDER_ICON,
    IconButton, OptionRow, SHIELD_ICON, SegmentedOption, SelectSize, SelectTriggerTone,
    agent_icon_tile, app_select, control_icon, modal_dialog, modal_header, segmented_control,
    select_trigger, switch_control,
};
use super::labels::{
    effort_label, permission_label, permission_mode_description, permission_mode_label,
};
use crate::agent::events::{EffortOption, ModelInfo, PermissionMode};
use crate::agent::provider::{self, ProviderKind};
use crate::i18n::tr;
use crate::state::{
    Automation, AutomationId, AutomationInput, AutomationRun, AutomationRunStatus,
    AutomationRunTrigger, SchedulePreset, Store, classify_cron, local_timezone, next_occurrence_ms,
};

const DEFAULT_MODEL_VALUE: &str = "__default__";
const LOADING_MODEL_VALUE: &str = "__loading__";

const PLUS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="M12 5v14"/></svg>"#;
const EMPTY_SCHEDULE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><polyline points="12 7 12 12 15.5 14"/><path d="M17 3.5 19 5.5"/><path d="M7 3.5 5 5.5"/></svg>"#;

#[derive(Clone, Copy, PartialEq, Eq)]
enum FormPreset {
    Hourly,
    Daily,
    Weekdays,
    Weekly,
    Custom,
}

#[derive(Clone, PartialEq)]
struct AutomationForm {
    id: Option<AutomationId>,
    original_permission_mode: String,
    name: String,
    prompt: String,
    workspace_path: String,
    provider: String,
    model: Option<ModelInfo>,
    effort: String,
    permission_mode: String,
    preset: FormPreset,
    hour: String,
    minute: String,
    weekday: u8,
    cron: String,
    enabled: bool,
}

impl AutomationForm {
    fn new(store: Store) -> Self {
        let workspace_path = store
            .workspaces_signal()
            .get_untracked()
            .iter()
            .find(|workspace| workspace.bot_owner.is_none())
            .map(|workspace| workspace.path.get_untracked().to_string())
            .unwrap_or_default();
        let provider = store.effective_default_agent();
        Self {
            id: None,
            original_permission_mode: "ask".to_owned(),
            name: String::new(),
            prompt: String::new(),
            workspace_path,
            provider: provider.as_str().to_owned(),
            model: None,
            effort: String::new(),
            permission_mode: "ask".to_owned(),
            preset: FormPreset::Daily,
            hour: "9".to_owned(),
            minute: "0".to_owned(),
            weekday: 1,
            cron: "0 9 * * *".to_owned(),
            enabled: true,
        }
    }

    fn from_automation(automation: &Automation) -> Self {
        let (preset, hour, minute, weekday, cron) = match classify_cron(&automation.cron) {
            Ok(SchedulePreset::Hourly { minute }) => (
                FormPreset::Hourly,
                "9".to_owned(),
                minute.to_string(),
                1,
                automation.cron.clone(),
            ),
            Ok(SchedulePreset::Daily { hour, minute }) => (
                FormPreset::Daily,
                hour.to_string(),
                minute.to_string(),
                1,
                automation.cron.clone(),
            ),
            Ok(SchedulePreset::Weekdays { hour, minute }) => (
                FormPreset::Weekdays,
                hour.to_string(),
                minute.to_string(),
                1,
                automation.cron.clone(),
            ),
            Ok(SchedulePreset::Weekly {
                weekday,
                hour,
                minute,
            }) => (
                FormPreset::Weekly,
                hour.to_string(),
                minute.to_string(),
                weekday,
                automation.cron.clone(),
            ),
            _ => (
                FormPreset::Custom,
                "9".to_owned(),
                "0".to_owned(),
                1,
                automation.cron.clone(),
            ),
        };
        Self {
            id: Some(automation.id),
            original_permission_mode: automation.permission_mode.clone(),
            name: automation.name.clone(),
            prompt: automation.prompt.clone(),
            workspace_path: automation.workspace_path.clone(),
            provider: automation.provider.clone(),
            model: automation.model.clone(),
            effort: automation.effort.clone().unwrap_or_default(),
            permission_mode: automation.permission_mode.clone(),
            preset,
            hour,
            minute,
            weekday,
            cron,
            enabled: automation.enabled,
        }
    }

    fn cron(&self) -> Result<String, String> {
        let parse = |value: &str, max: u8, label_en: &str, label_zh: &str| {
            value
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|value| *value <= max)
                .ok_or_else(|| {
                    if crate::i18n::chinese() {
                        format!("{label_zh} 无效。")
                    } else {
                        format!("{label_en} is invalid.")
                    }
                })
        };
        match self.preset {
            FormPreset::Hourly => {
                let minute = parse(&self.minute, 59, "Minute", "分钟")?;
                Ok(format!("{minute} * * * *"))
            }
            FormPreset::Daily => {
                let hour = parse(&self.hour, 23, "Hour", "小时")?;
                let minute = parse(&self.minute, 59, "Minute", "分钟")?;
                Ok(format!("{minute} {hour} * * *"))
            }
            FormPreset::Weekdays => {
                let hour = parse(&self.hour, 23, "Hour", "小时")?;
                let minute = parse(&self.minute, 59, "Minute", "分钟")?;
                Ok(format!("{minute} {hour} * * 1-5"))
            }
            FormPreset::Weekly => {
                let hour = parse(&self.hour, 23, "Hour", "小时")?;
                let minute = parse(&self.minute, 59, "Minute", "分钟")?;
                Ok(format!("{minute} {hour} * * {}", self.weekday.min(6)))
            }
            FormPreset::Custom => Ok(self.cron.trim().to_owned()),
        }
    }

    fn to_input(&self) -> Result<AutomationInput, String> {
        Ok(AutomationInput {
            name: self.name.clone(),
            prompt: self.prompt.clone(),
            workspace_path: self.workspace_path.clone(),
            provider: self.provider.clone(),
            model: self.model.clone(),
            effort: (!self.effort.trim().is_empty()).then(|| self.effort.trim().to_owned()),
            permission_mode: self.permission_mode.clone(),
            cron: self.cron()?,
            enabled: self.enabled,
        })
    }
}

pub(crate) fn automations_window(store: Store) -> impl IntoElement {
    let form = signal(AutomationForm::new(store));
    let editing = signal(false);
    let notice = signal(Option::<String>::None);
    view()
        .test_id("automations-window")
        .flex_1()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .relative()
        .flex_col()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(
            view()
                .w_full()
                .h(px(48.0))
                .flex_none()
                .px(px(24.0))
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .window_drag(true)
                .child(
                    text(move || tr("Automations", "定时任务"))
                        .role(AccessibilityRole::Header)
                        .accessibility_level(1)
                        .text_size(px(14.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground)
                        .truncate(),
                )
                .child(
                    text(move || {
                        let count = store.automations_signal().get().len();
                        if count == 0 {
                            String::new()
                        } else {
                            count.to_string()
                        }
                    })
                    .text_size(px(11.5))
                    .text_color(move || theme().muted_foreground),
                )
                .child(view().flex_1())
                .child(when(
                    move || !editing.get(),
                    move || {
                        IconButton::new(
                            "automation-new",
                            move || tr("New Automation", "新建定时任务").to_owned(),
                            control_icon(PLUS_ICON, 16.0),
                        )
                        .size(ControlSize::Md)
                        .on_press(move || {
                            form.set(AutomationForm::new(store));
                            notice.set(None);
                            editing.set(true);
                        })
                        .into_element()
                    },
                )),
        )
        .child(
            scroll().flex_1().w_full().child(
                view()
                    .w_full()
                    .max_w(px(780.0))
                    .px(px(24.0))
                    .py(px(18.0))
                    .flex_col()
                    .gap(px(14.0))
                    .child(notice_banner(notice))
                    .child(when(
                        move || !editing.get(),
                        move || list_view(store, form, editing, notice),
                    )),
            ),
        )
        .child(when(
            move || editing.get(),
            move || editor_view(store, form, editing, notice),
        ))
}

fn notice_banner(notice: Signal<Option<String>>) -> impl IntoElement {
    dynamic(move || {
        let Some(message) = notice.get() else {
            return view().into_element();
        };
        view()
            .test_id("automations-notice")
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .px(px(12.0))
            .py(px(9.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(move || theme().destructive.opacity(0.45))
            .bg(move || theme().destructive.opacity(0.10))
            .child(
                text(move || message.clone())
                    .flex_1()
                    .text_size(px(12.5))
                    .text_color(move || theme().destructive),
            )
            .child(
                IconButton::new(
                    "automations-notice-dismiss",
                    move || tr("Dismiss", "关闭").to_owned(),
                    text("×").text_size(px(14.0)),
                )
                .size(ControlSize::Sm)
                .on_press(move || notice.set(None))
                .into_element(),
            )
            .into_element()
    })
}

fn list_view(
    store: Store,
    form: Signal<AutomationForm>,
    editing: Signal<bool>,
    notice: Signal<Option<String>>,
) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(14.0))
        .child(
            text(move || {
                tr(
                    "Run a prompt on a schedule in a workspace.",
                    "按计划在指定工作区自动发送提示词并创建会话。",
                )
            })
            .text_size(px(12.5))
            .text_color(move || theme().muted_foreground),
        )
        .child(when(
            move || store.automations_signal().get().is_empty(),
            move || {
                view()
                    .test_id("automations-empty")
                    .w_full()
                    .min_h(px(420.0))
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(10.0))
                    .px(px(24.0))
                    .py(px(32.0))
                    .child(
                        view()
                            .test_id("automations-empty-icon")
                            .w(px(68.0))
                            .h(px(68.0))
                            .rounded(px(20.0))
                            .border_curve(BorderCurve::Continuous)
                            .border_1()
                            .border_color(move || theme().border)
                            .bg(move || theme().card)
                            .items_center()
                            .justify_center()
                            .text_color(move || theme().muted_foreground)
                            .child(
                                svg(ImageSrc::svg_markup(EMPTY_SCHEDULE_ICON))
                                    .flex_none()
                                    .w(px(32.0))
                                    .h(px(32.0)),
                            ),
                    )
                    .child(
                        text(move || tr("No automations yet", "还没有定时任务"))
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().foreground),
                    )
                    .child(
                        text(move || {
                            tr(
                                "Create one to send a prompt on a repeating schedule.",
                                "新建一个任务，按重复计划自动发送提示词。",
                            )
                        })
                        .text_size(px(12.5))
                        .text_color(move || theme().muted_foreground)
                        .text_center(),
                    )
                    .child(
                        view().mt(px(6.0)).child(
                            Button::tr("New Automation", "新建定时任务")
                                .size(ControlSize::Md)
                                .tone(ButtonTone::Primary)
                                .test_id("automation-empty-create")
                                .on_press(move || {
                                    form.set(AutomationForm::new(store));
                                    notice.set(None);
                                    editing.set(true);
                                })
                                .into_element(),
                        ),
                    )
            },
        ))
        .child(each(
            move || store.automations_signal().get(),
            |automation| automation.id,
            move |item, _| {
                let id = item.get().id;
                automation_card(store, id, form, editing, notice)
            },
        ))
}

fn automation_card(
    store: Store,
    id: AutomationId,
    form: Signal<AutomationForm>,
    editing: Signal<bool>,
    notice: Signal<Option<String>>,
) -> impl IntoElement {
    dynamic(move || {
        let Some(automation) = store
            .automations_signal()
            .get()
            .into_iter()
            .find(|automation| automation.id == id)
        else {
            return view().into_element();
        };
        let runs: Vec<AutomationRun> = store
            .automation_runs_signal()
            .get()
            .into_iter()
            .filter(|run| run.automation_id == id)
            .collect();
        let enabled = automation.enabled;
        let running = runs
            .iter()
            .any(|run| run.status == AutomationRunStatus::Running);
        let last_run_label = runs
            .last()
            .map(|run| {
                format!(
                    "{} {}",
                    tr("Last run", "上次运行"),
                    run_status_label(run.status)
                )
            })
            .unwrap_or_default();
        let recent: Vec<AutomationRun> = runs.iter().rev().take(5).cloned().collect();
        let prompt_preview = truncate_text(&automation.prompt, 180);
        let summary = format!(
            "{} · {} · {} · {}",
            describe_cron(&automation.cron),
            workspace_display_name(store, &automation.workspace_path),
            automation
                .provider_kind()
                .map(ProviderKind::display_name)
                .unwrap_or(automation.provider.as_str()),
            permission_label(&automation.permission_mode),
        );
        let card = view()
            .test_id(&format!("automation-card-{id}"))
            .w_full()
            .rounded(px(16.0))
            .border_curve(BorderCurve::Continuous)
            .border_1()
            .border_color(move || theme().border)
            .bg(move || theme().card)
            .p(px(16.0))
            .flex_col()
            .gap(px(10.0))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_start()
                    .gap(px(12.0))
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                text(move || automation.name.clone())
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().foreground)
                                    .truncate(),
                            )
                            .child(
                                text(move || summary.clone())
                                    .text_size(px(12.0))
                                    .text_color(move || theme().muted_foreground)
                                    .truncate(),
                            ),
                    )
                    .child(
                        switch_control(
                            &format!("automation-enabled-{id}"),
                            move || {
                                store
                                    .automations_signal()
                                    .get()
                                    .into_iter()
                                    .find(|automation| automation.id == id)
                                    .is_some_and(|automation| automation.enabled)
                            },
                            move |next: &bool| store.set_automation_enabled(id, *next),
                            move || {
                                Some(SharedString::from(format!(
                                    "{}: {}",
                                    tr("Enabled", "启用"),
                                    if enabled {
                                        tr("On", "已开启")
                                    } else {
                                        tr("Off", "已关闭")
                                    }
                                )))
                            },
                        )
                        .flex_none(),
                    ),
            )
            .child(
                text(move || prompt_preview.clone())
                    .text_size(px(12.0))
                    .text_color(move || theme().foreground.opacity(0.82))
                    .truncate(),
            )
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        text(move || {
                            if automation.enabled {
                                format!(
                                    "{} {}",
                                    tr("Next run", "下次运行"),
                                    format_local_ms(automation.next_run_at)
                                )
                            } else {
                                tr("Paused", "已停用").to_owned()
                            }
                        })
                        .text_size(px(11.5))
                        .text_color(move || theme().muted_foreground),
                    )
                    .child(
                        text(move || last_run_label.clone())
                            .text_size(px(11.5))
                            .text_color(move || theme().muted_foreground),
                    )
                    .child(view().flex_1())
                    .child(
                        Button::new(move || {
                            if running {
                                tr("Running…", "运行中…").to_owned()
                            } else {
                                tr("Run now", "立即运行").to_owned()
                            }
                        })
                        .size(ControlSize::Md)
                        .test_id(format!("automation-run-{id}"))
                        .on_press(move || {
                            spawn(async move {
                                if let Err(error) = store.run_automation_now(id).await {
                                    notice.set(Some(error));
                                }
                            });
                        })
                        .into_element(),
                    )
                    .child(
                        Button::tr("Edit", "编辑")
                            .size(ControlSize::Md)
                            .test_id(format!("automation-edit-{id}"))
                            .on_press(move || {
                                if let Some(current) = store
                                    .automations_signal()
                                    .get_untracked()
                                    .into_iter()
                                    .find(|automation| automation.id == id)
                                {
                                    form.set(AutomationForm::from_automation(&current));
                                    notice.set(None);
                                    editing.set(true);
                                }
                            })
                            .into_element(),
                    )
                    .child(
                        Button::tr("Delete", "删除")
                            .size(ControlSize::Md)
                            .test_id(format!("automation-delete-{id}"))
                            .on_press(move || confirm_delete_automation(store, id))
                            .into_element(),
                    ),
            )
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(4.0))
                    .children(recent.into_iter().map(move |run| {
                        let store = store;
                        run_row(store, run)
                    })),
            );
        card.into_element()
    })
}

fn run_row(store: Store, run: AutomationRun) -> impl IntoElement {
    let status_color = match run.status {
        AutomationRunStatus::Succeeded => crate::ui::theme::success_color(),
        AutomationRunStatus::Failed | AutomationRunStatus::Cancelled => theme().destructive,
        AutomationRunStatus::Running | AutomationRunStatus::Queued => theme().foreground,
        AutomationRunStatus::Skipped => theme().muted_foreground,
    };
    let status_label = run_status_label(run.status);
    let trigger_label = match run.trigger {
        AutomationRunTrigger::Scheduled => String::new(),
        AutomationRunTrigger::Manual => tr("Manual", "手动").to_owned(),
    };
    let error_text = run
        .error
        .as_deref()
        .map(|error| truncate_text(error, 160))
        .unwrap_or_default();
    let has_error = !error_text.is_empty();
    let session_id = run.session_id;
    let open_test_id = format!("automation-run-open-{}", run.id);
    let scheduled_for = run.scheduled_for;
    view()
        .test_id(&format!("automation-run-row-{}", run.id))
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(9.0))
        .py(px(5.0))
        .rounded(px(8.0))
        .bg(move || theme().muted.opacity(0.38))
        .child(
            text(move || status_label.clone())
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || status_color),
        )
        .child(
            text(move || format_local_ms(scheduled_for))
                .text_size(px(11.5))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(move || trigger_label.clone())
                .text_size(px(11.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(move || error_text.clone())
                .flex_1()
                .text_size(px(11.5))
                .text_color(move || {
                    if has_error {
                        theme().destructive
                    } else {
                        theme().muted_foreground
                    }
                })
                .truncate(),
        )
        .child(when(
            move || session_id.is_some(),
            move || {
                let test_id = open_test_id.clone();
                Button::tr("Open session", "打开会话")
                    .size(ControlSize::Md)
                    .test_id(test_id)
                    .on_press(move || {
                        if let Some(session_id) = session_id {
                            store.focus_session(session_id);
                        }
                    })
                    .into_element()
            },
        ))
}

fn editor_view(
    store: Store,
    form: Signal<AutomationForm>,
    editing: Signal<bool>,
    notice: Signal<Option<String>>,
) -> impl IntoElement {
    let workspace_open = signal(false);
    let agent_open = signal(false);
    let model_open = signal(false);
    let effort_open = signal(false);
    let permission_open = signal(false);
    let weekday_open = signal(false);
    let effort_model = computed(move || {
        let kind = form_provider(form);
        let model = form.with(|form| form.model.clone());
        (kind, model)
    });
    effect(move || {
        let (kind, model) = effort_model.get();
        if let Some(model) = model.as_ref() {
            store.ensure_agent_model_efforts_loaded(kind, model);
        }
    });
    effect(move || reconcile_effort(store, form));
    let show_effort = computed(move || !selected_effort_options(store, form).is_empty());
    let header = modal_header(
        move || {
            if form.with_untracked(|form| form.id.is_some()) {
                tr("Edit Automation", "编辑定时任务")
            } else {
                tr("New Automation", "新建定时任务")
            }
        },
        "automation-editor-close",
        move || {
            editing.set(false);
            notice.set(None);
        },
    );

    let sections = view()
        .w_full()
        .p(px(20.0))
        .flex_col()
        .gap(px(16.0))
        .child(when(
            move || notice.with(|notice| notice.is_some()),
            move || notice_banner(notice),
        ))
        .child(section_card(
            tr("Basics", "基础"),
            view()
                .w_full()
                .flex_col()
                .gap(px(12.0))
                .child(field_label(tr("Name", "名称")))
                .child(
                    input()
                        .test_id("automation-name")
                        .value(move || form.with(|form| form.name.clone()))
                        .placeholder(move || tr("Nightly dependency check", "每晚依赖检查"))
                        .placeholder_color(move || {
                            nsh_core::element::color(theme().muted_foreground)
                        })
                        .auto_capitalize(AutoCapitalize::None)
                        .auto_correct(false)
                        .text_size(px(13.0))
                        .text_color(move || theme().foreground)
                        .bg(move || theme().card)
                        .w_full()
                        .h(px(FIELD_HEIGHT))
                        .px(px(12.0))
                        .rounded(px(FIELD_RADIUS))
                        .border_1()
                        .border_color(move || theme().border.opacity(FIELD_BORDER_OPACITY))
                        .on_change(move |text: &str| {
                            let text = text.to_owned();
                            form.update(|form| form.name = text);
                        }),
                )
                .child(field_label(tr("Prompt", "提示词")))
                .child(
                    input()
                        .test_id("automation-prompt")
                        .value(move || form.with(|form| form.prompt.clone()))
                        .placeholder(move || {
                            tr(
                                "Describe what the agent should do…",
                                "描述智能体需要做什么…",
                            )
                        })
                        .placeholder_color(move || {
                            nsh_core::element::color(theme().muted_foreground)
                        })
                        .role(AccessibilityRole::Textbox)
                        .multiline(true)
                        .auto_capitalize(AutoCapitalize::None)
                        .auto_correct(false)
                        .text_size(px(13.0))
                        .text_color(move || theme().foreground)
                        .bg(move || theme().card)
                        .w_full()
                        .h(px(104.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(FIELD_RADIUS))
                        .border_1()
                        .border_color(move || theme().border.opacity(FIELD_BORDER_OPACITY))
                        .on_change(move |text: &str| {
                            let text = text.to_owned();
                            form.update(|form| form.prompt = text);
                        }),
                ),
        ))
        .child(section_card(
            tr("Target", "目标"),
            view()
                .w_full()
                .flex_col()
                .gap(px(12.0))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_start()
                        .gap(px(12.0))
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex_col()
                                .gap(px(5.0))
                                .child(field_label(tr("Workspace", "工作区")))
                                .child(workspace_select(store, form, workspace_open)),
                        )
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex_col()
                                .gap(px(5.0))
                                .child(field_label(tr("Agent", "智能体")))
                                .child(agent_select(store, form, agent_open)),
                        ),
                )
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_start()
                        .gap(px(12.0))
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex_col()
                                .gap(px(5.0))
                                .child(field_label(tr("Model", "模型")))
                                .child(model_select(store, form, model_open)),
                        )
                        .child(when(
                            move || show_effort.get(),
                            move || {
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex_col()
                                    .gap(px(5.0))
                                    .child(field_label(tr("Thinking level", "思考程度")))
                                    .child(effort_select(store, form, effort_open))
                            },
                        )),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap(px(5.0))
                        .child(field_label(tr("Permissions", "权限")))
                        .child(permission_select(form, permission_open)),
                ),
        ))
        .child(section_card(
            tr("Schedule", "调度"),
            view()
                .w_full()
                .flex_col()
                .gap(px(12.0))
                .child(schedule_preset_segmented(form))
                .child(schedule_controls(form, weekday_open))
                .child(
                    text(move || schedule_preview(form))
                        .test_id("automation-schedule-preview")
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground),
                ),
        ));

    let body = scroll().flex_1().w_full().child(sections);

    let footer = view()
        .w_full()
        .flex_none()
        .px(px(20.0))
        .py(px(12.0))
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .border_t_1()
        .border_t_color(move || theme().border.opacity(0.35))
        .child(
            switch_control(
                "automation-enabled",
                move || form.with(|form| form.enabled),
                move |next: &bool| form.update(|form| form.enabled = *next),
                move || {
                    Some(SharedString::from(format!(
                        "{}: {}",
                        tr("Enabled", "启用"),
                        if form.with_untracked(|form| form.enabled) {
                            tr("On", "已开启")
                        } else {
                            tr("Off", "已关闭")
                        }
                    )))
                },
            )
            .flex_none(),
        )
        .child(
            text(move || tr("Enabled", "启用"))
                .text_size(px(13.0))
                .text_color(move || theme().foreground),
        )
        .child(view().flex_1())
        .child(
            Button::tr("Cancel", "取消")
                .size(ControlSize::Md)
                .test_id("automation-cancel")
                .on_press(move || {
                    editing.set(false);
                    notice.set(None);
                })
                .into_element(),
        )
        .child(
            Button::tr("Save", "保存")
                .size(ControlSize::Md)
                .tone(ButtonTone::Primary)
                .test_id("automation-save")
                .on_press(move || on_save(store, form, editing, notice))
                .into_element(),
        );

    let card = view()
        .test_id("automation-editor")
        .relative()
        .w(px(680.0))
        .max_w(relative(0.92))
        .h(relative(0.86))
        .rounded(px(16.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.5))
        .bg(move || theme().background)
        .shadow_md()
        .flex_col()
        .overflow_hidden()
        .child(header)
        .child(body)
        .child(footer);

    modal_dialog(
        "automation-editor-overlay",
        move || {
            if form.with_untracked(|form| form.id.is_some()) {
                tr("Edit Automation", "编辑定时任务")
            } else {
                tr("New Automation", "新建定时任务")
            }
        },
        move || {
            editing.set(false);
            notice.set(None);
        },
        card,
    )
}

fn schedule_preset_segmented(form: Signal<AutomationForm>) -> impl IntoElement {
    segmented_control(
        "Schedule",
        "调度",
        move || form.with(|form| form.preset),
        move |preset: FormPreset| {
            form.update(|form| {
                if form.preset == preset {
                    return;
                }
                if preset == FormPreset::Custom
                    && let Ok(cron) = form.cron()
                {
                    form.cron = cron;
                }
                form.preset = preset;
            });
        },
        vec![
            SegmentedOption {
                value: FormPreset::Hourly,
                test_id: "automation-preset-hourly",
                label_en: "Hourly",
                label_zh: "每小时",
                icon: None,
            },
            SegmentedOption {
                value: FormPreset::Daily,
                test_id: "automation-preset-daily",
                label_en: "Daily",
                label_zh: "每天",
                icon: None,
            },
            SegmentedOption {
                value: FormPreset::Weekdays,
                test_id: "automation-preset-weekdays",
                label_en: "Weekdays",
                label_zh: "工作日",
                icon: None,
            },
            SegmentedOption {
                value: FormPreset::Weekly,
                test_id: "automation-preset-weekly",
                label_en: "Weekly",
                label_zh: "每周",
                icon: None,
            },
            SegmentedOption {
                value: FormPreset::Custom,
                test_id: "automation-preset-custom",
                label_en: "Custom",
                label_zh: "自定义",
                icon: None,
            },
        ],
    )
}

fn schedule_controls(form: Signal<AutomationForm>, weekday_open: Signal<bool>) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(10.0))
        .child(when(
            move || form.with(|form| form.preset != FormPreset::Custom),
            move || {
                view()
                    .w_full()
                    .flex_row()
                    .items_end()
                    .gap(px(10.0))
                    .child(when(
                        move || form.with(|form| form.preset != FormPreset::Hourly),
                        move || {
                            view()
                                .flex_col()
                                .gap(px(5.0))
                                .child(field_label(tr("Hour", "小时")))
                                .child(number_input(
                                    "automation-hour",
                                    form,
                                    |form| form.hour.clone(),
                                    |form, value| form.hour = value,
                                    "9",
                                ))
                        },
                    ))
                    .child(
                        view()
                            .flex_col()
                            .gap(px(5.0))
                            .child(field_label(tr("Minute", "分钟")))
                            .child(number_input(
                                "automation-minute",
                                form,
                                |form| form.minute.clone(),
                                |form, value| form.minute = value,
                                "0",
                            )),
                    )
                    .child(when(
                        move || form.with(|form| form.preset == FormPreset::Weekly),
                        move || {
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex_col()
                                .gap(px(5.0))
                                .child(field_label(tr("Weekday", "星期")))
                                .child(weekday_select(form, weekday_open))
                        },
                    ))
            },
        ))
        .child(when(
            move || form.with(|form| form.preset == FormPreset::Custom),
            move || {
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(5.0))
                    .child(field_label(tr("Cron expression", "Cron 表达式")))
                    .child(
                        input()
                            .test_id("automation-cron")
                            .value(move || form.with(|form| form.cron.clone()))
                            .placeholder(move || "0 9 * * *")
                            .placeholder_color(move || {
                                nsh_core::element::color(theme().muted_foreground)
                            })
                            .auto_capitalize(AutoCapitalize::None)
                            .auto_correct(false)
                            .text_size(px(13.0))
                            .text_color(move || theme().foreground)
                            .bg(move || theme().card)
                            .w_full()
                            .h(px(FIELD_HEIGHT))
                            .px(px(12.0))
                            .rounded(px(FIELD_RADIUS))
                            .border_1()
                            .border_color(move || theme().border.opacity(FIELD_BORDER_OPACITY))
                            .on_change(move |text: &str| {
                                let text = text.to_owned();
                                form.update(|form| form.cron = text);
                            }),
                    )
                    .child(
                        text(move || {
                            tr(
                                "Five fields: minute hour day month weekday.",
                                "共五段：分钟 小时 日 月 星期。",
                            )
                        })
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground),
                    )
            },
        ))
}

fn field_label(label: String) -> impl IntoElement {
    text(move || label.clone())
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(move || theme().muted_foreground)
}

fn section_card(title: String, content: impl IntoElement) -> impl IntoElement {
    view()
        .w_full()
        .rounded(px(16.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .p(px(16.0))
        .flex_col()
        .gap(px(12.0))
        .child(
            text(move || title.clone())
                .role(AccessibilityRole::Header)
                .accessibility_level(2)
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(content)
}

fn number_input(
    test_id: &'static str,
    form: Signal<AutomationForm>,
    get: impl Fn(&AutomationForm) -> String + Copy + 'static,
    set: impl Fn(&mut AutomationForm, String) + Copy + 'static,
    placeholder: &'static str,
) -> impl IntoElement {
    input()
        .test_id(test_id)
        .value(move || form.with(|form| get(form)))
        .placeholder(move || placeholder.to_owned())
        .placeholder_color(move || nsh_core::element::color(theme().muted_foreground))
        .auto_capitalize(AutoCapitalize::None)
        .auto_correct(false)
        .text_size(px(13.0))
        .text_color(move || theme().foreground)
        .bg(move || theme().card)
        .w(px(64.0))
        .h(px(FIELD_HEIGHT))
        .px(px(12.0))
        .rounded(px(FIELD_RADIUS))
        .border_1()
        .border_color(move || theme().border.opacity(FIELD_BORDER_OPACITY))
        .on_change(move |text: &str| {
            let text = text.to_owned();
            form.update(|form| set(form, text));
        })
}

fn selected_effort_options(store: Store, form: Signal<AutomationForm>) -> Vec<EffortOption> {
    let kind = form_provider(form);
    let model = form.with(|form| form.model.clone());
    store.agent_model_effort_options(kind, model.as_ref())
}

fn effort_options_known(store: Store, kind: ProviderKind, model: Option<&ModelInfo>) -> bool {
    store.agent_model_effort_options_known(kind, model)
}

fn reconcile_effort(store: Store, form: Signal<AutomationForm>) {
    let current = form.with(|form| form.effort.clone());
    if current.is_empty() {
        return;
    }
    let kind = form_provider(form);
    let model = form.with(|form| form.model.clone());
    if !effort_options_known(store, kind, model.as_ref()) {
        return;
    }
    let options = store.agent_model_effort_options(kind, model.as_ref());
    if options.iter().any(|option| option.id == current) {
        return;
    }
    form.update(|form| {
        if form.effort == current {
            form.effort.clear();
        }
    });
}

fn selected_model_key(store: Store, form: Signal<AutomationForm>) -> String {
    let kind = form_provider(form);
    let selected = form.with(|form| form.model.clone());
    selected
        .and_then(|current| {
            store
                .agent_model_catalog(kind)
                .models
                .into_iter()
                .find(|option| current.same_model(option))
                .map(|option| option.key())
        })
        .unwrap_or_else(|| DEFAULT_MODEL_VALUE.to_owned())
}

fn workspace_select(
    store: Store,
    form: Signal<AutomationForm>,
    open: Signal<bool>,
) -> impl IntoElement {
    let trigger = select_trigger(
        "automation-workspace",
        SelectTriggerTone::Outlined(SelectSize::Regular),
        true,
        move || open.get(),
        move || {
            let path = form.with(|form| form.workspace_path.clone());
            if path.is_empty() {
                tr("Select a workspace", "选择工作区")
            } else {
                workspace_short_name(&path)
            }
        },
        Some(
            view()
                .flex_none()
                .text_color(move || theme().muted_foreground)
                .child(control_icon(FOLDER_ICON, 15.0))
                .into_element(),
        ),
        move || theme().foreground,
    );
    app_select(
        open,
        true,
        move || {
            store
                .workspaces_signal()
                .get()
                .into_iter()
                .filter(|workspace| workspace.bot_owner.is_none())
                .map(|workspace| {
                    let path = workspace.path.get().to_string();
                    SelectItem::new(path.clone(), workspace_short_name(&path))
                })
                .collect::<Vec<_>>()
        },
        move || {
            let path = form.with(|form| form.workspace_path.clone());
            (!path.is_empty()).then(|| SharedString::from(path))
        },
        move |value: &Option<SharedString>| {
            if let Some(path) = value.as_deref() {
                let path = path.to_owned();
                form.update(|form| form.workspace_path = path);
            }
        },
        |_| {},
        move || Some(SharedString::from(tr("Workspace", "工作区"))),
        move || tr("No workspaces available.", "暂无可选工作区。").to_owned(),
        move |entry: &SelectEntry| {
            let path = entry.value.as_ref().to_string();
            let selected_path = path.clone();
            OptionRow::new(
                format!("automation-workspace-option-{}", entry.index),
                entry.title.to_string(),
            )
            .leading(
                view()
                    .flex_none()
                    .text_color(move || theme().muted_foreground)
                    .child(control_icon(FOLDER_ICON, 16.0)),
            )
            .description(path)
            .selected(move || form.with(|form| form.workspace_path == selected_path))
            .into_element()
        },
        trigger,
    )
}

fn agent_select(
    store: Store,
    form: Signal<AutomationForm>,
    open: Signal<bool>,
) -> impl IntoElement {
    let trigger = select_trigger(
        "automation-agent",
        SelectTriggerTone::Outlined(SelectSize::Regular),
        true,
        move || open.get(),
        move || {
            form.with(|form| {
                ProviderKind::from_name(&form.provider)
                    .map(ProviderKind::display_name)
                    .unwrap_or("—")
                    .to_owned()
            })
        },
        Some(
            view()
                .flex_none()
                .text_color(move || theme().foreground)
                .child(dynamic(move || {
                    crate::ui::controls::agent_icon_tile(form_provider(form), 20.0).into_element()
                }))
                .into_element(),
        ),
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
                .collect::<Vec<_>>()
        },
        move || Some(SharedString::from(form.with(|form| form.provider.clone()))),
        move |value: &Option<SharedString>| {
            let Some(kind) = value.as_deref().and_then(ProviderKind::from_name) else {
                return;
            };
            store.ensure_agent_models_loaded(kind);
            form.update(|form| {
                form.provider = kind.as_str().to_owned();
                form.model = None;
                form.effort = String::new();
                if !provider::provider(kind)
                    .permission_modes()
                    .iter()
                    .any(|mode| mode.as_str() == form.permission_mode)
                {
                    form.permission_mode = "ask".to_owned();
                }
            });
        },
        |_| {},
        move || Some(SharedString::from(tr("Agent", "智能体"))),
        move || tr("No agents available.", "暂无可选智能体。").to_owned(),
        move |entry: &SelectEntry| {
            let kind = ProviderKind::from_name(&entry.value);
            let mut row = OptionRow::new(
                format!("automation-agent-option-{}", entry.value),
                entry.title.to_string(),
            )
            .selected({
                let value = entry.value.as_ref().to_string();
                move || form.with(|form| form.provider == value)
            });
            if let Some(kind) = kind {
                row = row
                    .leading(agent_icon_tile(kind, 24.0))
                    .description(kind.command());
            }
            row.into_element()
        },
        trigger,
    )
}

fn model_select(
    store: Store,
    form: Signal<AutomationForm>,
    open: Signal<bool>,
) -> impl IntoElement {
    let trigger = select_trigger(
        "automation-model",
        SelectTriggerTone::Outlined(SelectSize::Regular),
        true,
        move || open.get(),
        move || {
            form.with(|form| {
                form.model
                    .as_ref()
                    .map(model_option_title)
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
            let kind = form_provider(form);
            let catalog = store.agent_model_catalog(kind);
            let mut items = vec![SelectItem::new(DEFAULT_MODEL_VALUE, tr("Default", "默认"))];
            if catalog.loaded {
                items.extend(
                    catalog
                        .models
                        .into_iter()
                        .map(|model| SelectItem::new(model.key(), model_option_title(&model))),
                );
            } else {
                items.push(
                    SelectItem::new(LOADING_MODEL_VALUE, tr("Loading models…", "正在加载模型…"))
                        .disabled(true),
                );
            }
            items
        },
        move || Some(SharedString::from(selected_model_key(store, form))),
        move |value: &Option<SharedString>| {
            let kind = form_provider(form);
            match value.as_deref() {
                Some(DEFAULT_MODEL_VALUE) | None => {
                    form.update(|form| form.model = None);
                }
                Some(key) => {
                    if let Some(model) = store
                        .agent_model_catalog(kind)
                        .models
                        .into_iter()
                        .find(|model| model.key() == key)
                    {
                        form.update(|form| form.model = Some(model));
                    }
                }
            }
            reconcile_effort(store, form);
        },
        move |opened: bool| {
            if opened {
                let kind = form_provider(form);
                store.ensure_agent_models_loaded(kind);
                if let Some(model) = form.with_untracked(|form| form.model.clone()) {
                    store.ensure_agent_model_efforts_loaded(kind, &model);
                }
            }
        },
        move || Some(SharedString::from(tr("Model", "模型"))),
        move || tr("No models available.", "暂无可选模型。").to_owned(),
        move |entry: &SelectEntry| {
            let key = entry.value.as_ref().to_string();
            if key == DEFAULT_MODEL_VALUE {
                return OptionRow::new("automation-model-option-default", entry.title.to_string())
                    .selected(move || selected_model_key(store, form) == DEFAULT_MODEL_VALUE)
                    .into_element();
            }
            if key == LOADING_MODEL_VALUE {
                return OptionRow::new("automation-model-option-loading", entry.title.to_string())
                    .into_element();
            }
            let kind = form_provider(form);
            let model = store
                .agent_model_catalog(kind)
                .models
                .into_iter()
                .find(|model| model.key() == key);
            match model {
                Some(model) => {
                    let selected_key = key.clone();
                    let mut row = OptionRow::new(
                        format!("automation-model-option-{key}"),
                        entry.title.to_string(),
                    )
                    .selected(move || selected_model_key(store, form) == selected_key);
                    if let Some(multiplier) = model.credit_multiplier.clone() {
                        row = row.badge_with_test_id(
                            format!("automation-model-multiplier-{key}"),
                            multiplier,
                        );
                    }
                    row.into_element()
                }
                None => OptionRow::new(
                    format!("automation-model-option-{key}"),
                    entry.title.to_string(),
                )
                .into_element(),
            }
        },
        trigger,
    )
}

fn effort_select(
    store: Store,
    form: Signal<AutomationForm>,
    open: Signal<bool>,
) -> impl IntoElement {
    let trigger = select_trigger(
        "automation-effort",
        SelectTriggerTone::Outlined(SelectSize::Regular),
        true,
        move || open.get(),
        move || {
            let current = form.with(|form| form.effort.clone());
            if current.is_empty() {
                tr("Default", "默认")
            } else {
                effort_label(&current, None)
            }
        },
        None,
        move || theme().foreground,
    );
    app_select(
        open,
        true,
        move || {
            let mut items = vec![SelectItem::new(DEFAULT_MODEL_VALUE, tr("Default", "默认"))];
            items.extend(
                selected_effort_options(store, form)
                    .into_iter()
                    .map(|option| {
                        SelectItem::new(
                            option.id.clone(),
                            effort_label(&option.id, Some(&option.label)),
                        )
                    }),
            );
            items
        },
        move || {
            let current = form.with(|form| form.effort.clone());
            Some(SharedString::from(if current.is_empty() {
                DEFAULT_MODEL_VALUE.to_owned()
            } else {
                current
            }))
        },
        move |value: &Option<SharedString>| {
            let next = match value.as_deref() {
                Some(DEFAULT_MODEL_VALUE) | None => String::new(),
                Some(id) => id.to_owned(),
            };
            form.update(|form| form.effort = next);
        },
        move |opened: bool| {
            if opened {
                let kind = form_provider(form);
                store.ensure_agent_models_loaded(kind);
                if let Some(model) = form.with_untracked(|form| form.model.clone()) {
                    store.ensure_agent_model_efforts_loaded(kind, &model);
                }
            }
        },
        move || Some(SharedString::from(tr("Thinking level", "思考程度"))),
        move || tr("No thinking levels available.", "暂无可选思考程度。").to_owned(),
        move |entry: &SelectEntry| {
            let value = entry.value.as_ref().to_string();
            let selected_value = value.clone();
            let option_id = if value == DEFAULT_MODEL_VALUE {
                "default".to_owned()
            } else {
                value
            };
            OptionRow::new(
                format!("automation-effort-option-{option_id}"),
                entry.title.to_string(),
            )
            .selected(move || {
                let current = form.with(|form| form.effort.clone());
                let current = if current.is_empty() {
                    DEFAULT_MODEL_VALUE.to_owned()
                } else {
                    current
                };
                current == selected_value
            })
            .into_element()
        },
        trigger,
    )
}

fn permission_select(form: Signal<AutomationForm>, open: Signal<bool>) -> impl IntoElement {
    let trigger = select_trigger(
        "automation-permission",
        SelectTriggerTone::Outlined(SelectSize::Regular),
        true,
        move || open.get(),
        move || permission_label(&form.with(|form| form.permission_mode.clone())),
        Some(
            view()
                .flex_none()
                .text_color(move || theme().muted_foreground)
                .child(control_icon(SHIELD_ICON, 15.0))
                .into_element(),
        ),
        move || {
            if form.with(|form| form.permission_mode.as_str() == "full-access") {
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
            let kind = form_provider(form);
            provider::provider(kind)
                .permission_modes()
                .iter()
                .map(|mode| SelectItem::new(mode.as_str(), permission_mode_label(*mode)))
                .collect::<Vec<_>>()
        },
        move || {
            Some(SharedString::from(
                form.with(|form| form.permission_mode.clone()),
            ))
        },
        move |value: &Option<SharedString>| {
            if let Some(mode) = value.as_deref().and_then(PermissionMode::from_name) {
                form.update(|form| form.permission_mode = mode.as_str().to_owned());
            }
        },
        |_| {},
        move || Some(SharedString::from(tr("Permissions", "权限"))),
        move || tr("No permission modes available.", "暂无可选权限模式。").to_owned(),
        move |entry: &SelectEntry| {
            let value = entry.value.as_ref().to_string();
            let Some(mode) = PermissionMode::from_name(&value) else {
                return OptionRow::new(
                    format!("automation-permission-option-{value}"),
                    entry.title.to_string(),
                )
                .into_element();
            };
            let selected_value = value.clone();
            let row = OptionRow::new(
                format!("automation-permission-option-{}", mode.as_str()),
                permission_mode_label(mode),
            )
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
                    .flex_none()
                    .text_color(move || {
                        if mode == PermissionMode::FullAccess {
                            theme().destructive
                        } else {
                            theme().muted_foreground
                        }
                    })
                    .child(control_icon(SHIELD_ICON, 16.0)),
            )
            .selected(move || form.with(|form| form.permission_mode == selected_value));
            row.into_element()
        },
        trigger,
    )
}

fn weekday_select(form: Signal<AutomationForm>, open: Signal<bool>) -> impl IntoElement {
    let trigger = select_trigger(
        "automation-weekday",
        SelectTriggerTone::Outlined(SelectSize::Regular),
        true,
        move || open.get(),
        move || weekday_label(form.with(|form| form.weekday)),
        None,
        move || theme().foreground,
    );
    app_select(
        open,
        true,
        move || {
            (0..=6)
                .map(|day| SelectItem::new(day.to_string(), weekday_label(day)))
                .collect::<Vec<_>>()
        },
        move || {
            Some(SharedString::from(
                form.with(|form| form.weekday).to_string(),
            ))
        },
        move |value: &Option<SharedString>| {
            if let Some(day) = value.as_deref().and_then(|value| value.parse::<u8>().ok()) {
                form.update(|form| form.weekday = day.min(6));
            }
        },
        |_| {},
        move || Some(SharedString::from(tr("Weekday", "星期"))),
        move || tr("No weekdays available.", "暂无可选星期。").to_owned(),
        move |entry: &SelectEntry| {
            let value = entry.value.as_ref().to_string();
            let selected_value = value.clone();
            OptionRow::new(
                format!("automation-weekday-option-{value}"),
                entry.title.to_string(),
            )
            .selected(move || form.with(|form| form.weekday.to_string() == selected_value))
            .into_element()
        },
        trigger,
    )
}

fn form_provider(form: Signal<AutomationForm>) -> ProviderKind {
    form.with(|form| ProviderKind::from_name(&form.provider))
        .unwrap_or(ProviderKind::Claude)
}

fn on_save(
    store: Store,
    form: Signal<AutomationForm>,
    editing: Signal<bool>,
    notice: Signal<Option<String>>,
) {
    let current = form.with_untracked(|form| form.clone());
    let input = match current.to_input() {
        Ok(input) => input,
        Err(error) => {
            notice.set(Some(error));
            return;
        }
    };
    let needs_confirm =
        input.permission_mode == "full-access" && current.original_permission_mode != "full-access";
    if !needs_confirm {
        save_form(store, current.id, input, editing, notice);
        return;
    }
    let id = current.id;
    let confirm = peno_chat_presentation::full_access_confirmation(crate::i18n::chinese());
    spawn(async move {
        let answer = nsh_core::element::dialog(AlertDialogRequest {
            id: 0,
            title: Some(confirm.title.to_owned()),
            message: Some(confirm.message.to_owned()),
            buttons: vec![
                DialogButton {
                    text: tr("Cancel", "取消"),
                    style: DialogButtonStyle::Cancel,
                },
                DialogButton {
                    text: confirm.confirm.to_owned(),
                    style: DialogButtonStyle::Destructive,
                },
            ],
            cancelable: true,
            sheet: false,
            input: None,
        })
        .await;
        if answer.index == 1 {
            save_form(store, id, input, editing, notice);
        }
    });
}

fn save_form(
    store: Store,
    id: Option<AutomationId>,
    input: AutomationInput,
    editing: Signal<bool>,
    notice: Signal<Option<String>>,
) {
    let owner = store.owner_handle();
    owner.run(move || {
        drop(spawn(async move {
            let result = match id {
                Some(id) => store.update_automation(id, input).await,
                None => store.create_automation(input).await.map(|_| ()),
            };
            match result {
                Ok(()) => {
                    notice.set(None);
                    editing.set(false);
                }
                Err(error) => notice.set(Some(error)),
            }
        }));
    });
}

fn confirm_delete_automation(store: Store, id: AutomationId) {
    let name = store.automations_signal().with_untracked(|list| {
        list.iter()
            .find(|automation| automation.id == id)
            .map(|automation| automation.name.clone())
            .unwrap_or_default()
    });
    spawn(async move {
        let answer = nsh_core::element::dialog(AlertDialogRequest {
            id: 0,
            title: Some(tr("Delete this automation?", "删除这个定时任务？")),
            message: Some(format!(
                "{} {name}",
                tr(
                    "It will stop running immediately.",
                    "删除后将立即停止运行。"
                )
            )),
            buttons: vec![
                DialogButton {
                    text: tr("Cancel", "取消"),
                    style: DialogButtonStyle::Cancel,
                },
                DialogButton {
                    text: tr("Delete", "删除"),
                    style: DialogButtonStyle::Destructive,
                },
            ],
            cancelable: true,
            sheet: false,
            input: None,
        })
        .await;
        if answer.index == 1 {
            store.delete_automation(id);
        }
    });
}

fn schedule_preview(form: Signal<AutomationForm>) -> String {
    let current = form.with(|form| form.clone());
    let Ok(cron) = current.cron() else {
        return tr("Enter a valid schedule.", "请输入有效的调度时间。");
    };
    let Ok(classification) = classify_cron(&cron) else {
        return tr("Cron expression is invalid.", "Cron 表达式无效。");
    };
    let timezone = local_timezone();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0);
    let next = next_occurrence_ms(&cron, &timezone, now)
        .map(format_local_ms)
        .unwrap_or_default();
    let description = match classification {
        SchedulePreset::Custom => cron.clone(),
        preset => describe_preset(preset),
    };
    format!("{} · {} {}", description, tr("next run", "下次运行"), next)
}

fn describe_cron(cron: &str) -> String {
    match classify_cron(cron) {
        Ok(SchedulePreset::Custom) | Err(_) => cron.to_owned(),
        Ok(preset) => describe_preset(preset),
    }
}

fn describe_preset(preset: SchedulePreset) -> String {
    match preset {
        SchedulePreset::Hourly { minute } => {
            if minute == 0 {
                tr("Every hour", "每小时").to_owned()
            } else if crate::i18n::chinese() {
                format!("每小时第 {minute} 分")
            } else {
                format!("Every hour at minute {minute}")
            }
        }
        SchedulePreset::Daily { hour, minute } => {
            format!("{} {hour:02}:{minute:02}", tr("Daily at", "每天"))
        }
        SchedulePreset::Weekdays { hour, minute } => {
            format!("{} {hour:02}:{minute:02}", tr("Weekdays at", "工作日"))
        }
        SchedulePreset::Weekly {
            weekday,
            hour,
            minute,
        } if crate::i18n::chinese() => {
            format!("每{} {hour:02}:{minute:02}", weekday_label(weekday))
        }
        SchedulePreset::Weekly {
            weekday,
            hour,
            minute,
        } => format!("Every {} at {hour:02}:{minute:02}", weekday_label(weekday)),
        SchedulePreset::Custom => tr("Custom", "自定义"),
    }
}

fn weekday_label(day: u8) -> String {
    match day % 7 {
        0 => tr("Sunday", "周日").to_owned(),
        1 => tr("Monday", "周一").to_owned(),
        2 => tr("Tuesday", "周二").to_owned(),
        3 => tr("Wednesday", "周三").to_owned(),
        4 => tr("Thursday", "周四").to_owned(),
        5 => tr("Friday", "周五").to_owned(),
        _ => tr("Saturday", "周六").to_owned(),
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

fn model_option_title(model: &ModelInfo) -> String {
    if model.name.is_empty() {
        model.id.clone()
    } else {
        model.name.clone()
    }
}

fn workspace_display_name(store: Store, path: &str) -> String {
    store
        .workspaces_signal()
        .get()
        .into_iter()
        .filter(|workspace| workspace.bot_owner.is_none())
        .find(|workspace| workspace.path.get().as_ref() == path)
        .and_then(|workspace| workspace.name.get().map(|name| name.to_string()))
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| workspace_short_name(path))
}

fn workspace_short_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.to_owned())
}

fn truncate_text(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

fn format_local_ms(ms: u64) -> String {
    use chrono::TimeZone;
    let ms = i64::try_from(ms).unwrap_or_default();
    chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|time| time.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}
