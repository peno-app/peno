// The bot and automation dialogs edit the same launch defaults. Keep the shared
// controls here so changing models, efforts and permissions has one behavior.
use super::*;
use crate::ui::controls::{FIELD_HEIGHT, FIELD_RADIUS};
use nsh_core::element::{Input, input as text_input};

const DEFAULT: &str = "__default__";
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
        let kind = store.effective_default_agent();
        Self {
            workspace_path,
            provider: kind.as_str().to_owned(),
            model: None,
            effort: None,
            permission_mode: store.default_permission_mode_for(kind).as_str().to_owned(),
        }
    }

    fn kind(&self) -> ProviderKind {
        ProviderKind::from_name(&self.provider).unwrap_or(ProviderKind::Claude)
    }
}

#[derive(Clone, Copy)]
struct TargetSource {
    store: Store,
    target: Signal<Target>,
}

impl AgentModelSource for TargetSource {
    fn store(self) -> Store {
        self.store
    }

    fn agent(self) -> ProviderKind {
        self.target.with(Target::kind)
    }

    fn model(self) -> Option<ModelInfo> {
        self.target.with(|t| t.model.clone())
    }

    fn models_for(self, kind: ProviderKind) -> Vec<ModelInfo> {
        self.store.agent_model_catalog(kind).models
    }

    fn models_loaded(self, kind: ProviderKind) -> bool {
        self.store.agent_model_catalog(kind).loaded
    }

    fn models_loading(self, kind: ProviderKind) -> bool {
        self.store.agent_model_catalog(kind).loading
    }

    fn select_agent(self, kind: ProviderKind) -> bool {
        let store = self.store;
        store.ensure_agent_models_loaded(kind);
        self.target.update(|t| {
            t.provider = kind.as_str().to_owned();
            t.model = None;
            t.effort = None;
            if !provider::provider(kind)
                .permission_modes()
                .iter()
                .any(|mode| mode.as_str() == t.permission_mode)
            {
                t.permission_mode = store.default_permission_mode_for(kind).as_str().to_owned();
            }
        });
        true
    }

    fn select_model(self, kind: ProviderKind, model: Option<ModelInfo>) -> bool {
        let store = self.store;
        if self.target.with_untracked(Target::kind) != kind {
            self.select_agent(kind);
        }
        // A newly selected model may still be probing its reasoning levels.
        // Never carry a hidden override across that gap or into a quick save.
        let available = store.agent_model_effort_options(kind, model.as_ref());
        self.target.update(|t| {
            if t.model != model {
                t.effort = t
                    .effort
                    .take()
                    .filter(|level| available.iter().any(|o| &o.id == level));
                t.model = model;
            }
        });
        true
    }

    fn ensure_models(self, kind: ProviderKind) {
        self.store.ensure_agent_models_loaded(kind);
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
    crate::ui::pickers::agent_model_picker(
        TargetSource { store, target },
        open,
        trigger,
        PickerPresentation::form(PickerFieldIds::new(
            format!("{prefix}-agent-option-"),
            format!("{prefix}-model-option-"),
            format!("{prefix}-model-option-default"),
            Some(&format!("{prefix}-model-multiplier-")),
        )),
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
    crate::ui::pickers::agent_model_picker(
        TargetSource { store, target },
        open,
        trigger,
        PickerPresentation::form(PickerFieldIds::new(
            format!("{prefix}-agent-option-"),
            format!("{prefix}-model-option-"),
            format!("{prefix}-model-option-default"),
            Some(&format!("{prefix}-model-multiplier-")),
        )),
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
