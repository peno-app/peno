//! Bot settings dialog: identity, launch defaults and persona/memory files.

use nsh_base::{SelectEntry, SelectItem};
use nsh_base::{button, theme};
use nsh_core::element::input;
use nsh_core::prelude::*;
use nsh_core::{DialogButton, DialogButtonStyle};

use super::bot_avatars::avatar_view;
use super::controls::{
    Button, ButtonTone, ControlSize, FIELD_BORDER_OPACITY, FIELD_HEIGHT, FIELD_RADIUS, FOLDER_ICON,
    IconButton, OptionRow, SHIELD_ICON, SelectSize, SelectTriggerTone, agent_icon_tile, app_select,
    control_icon, modal_dialog, modal_header, select_trigger, switch_control,
};
use super::labels::{
    effort_label, permission_label, permission_mode_description, permission_mode_label,
};
use crate::agent::events::{EffortOption, ModelInfo, PermissionMode};
use crate::agent::provider::{self, ProviderKind};
use crate::i18n::tr;
use crate::state::{
    BOT_DOC_MAX_CHARS, Bot, BotId, BotInput, BotSettingsTarget, Store, default_bot_memory,
    default_bot_soul,
};

const DEFAULT_MODEL_VALUE: &str = "__default__";
const LOADING_MODEL_VALUE: &str = "__loading__";
const STANDALONE_WORKSPACE_VALUE: &str = "__standalone__";

#[derive(Clone, PartialEq)]
struct BotForm {
    id: Option<BotId>,
    original_permission_mode: String,
    name: String,
    summary: String,
    avatar: String,
    workspace_path: String,
    provider: String,
    model: Option<ModelInfo>,
    effort: String,
    permission_mode: String,
    enabled: bool,
    soul: String,
    memory: String,
}

impl BotForm {
    fn new(store: Store) -> Self {
        let provider = store.effective_default_agent();
        Self {
            id: None,
            original_permission_mode: "ask".to_owned(),
            name: String::new(),
            summary: String::new(),
            avatar: store.suggested_bot_avatar(),
            workspace_path: String::new(),
            provider: provider.as_str().to_owned(),
            model: None,
            effort: String::new(),
            permission_mode: "ask".to_owned(),
            enabled: true,
            soul: String::new(),
            memory: String::new(),
        }
    }

    fn from_bot(store: Store, bot: &Bot) -> Self {
        let (soul, memory) = store.bot_docs(bot.id);
        Self {
            id: Some(bot.id),
            original_permission_mode: bot.permission_mode.clone(),
            name: bot.name.clone(),
            summary: bot.summary.clone(),
            avatar: bot.avatar_id().to_owned(),
            workspace_path: bot.workspace_path.clone(),
            provider: bot.provider.clone(),
            model: bot.model.clone(),
            effort: bot.effort.clone().unwrap_or_default(),
            permission_mode: bot.permission_mode.clone(),
            enabled: bot.enabled,
            soul,
            memory,
        }
    }

    fn to_input(&self) -> BotInput {
        let mut soul = self.soul.clone();
        let mut memory = self.memory.clone();
        if self.id.is_none() {
            if soul.trim().is_empty() {
                soul = default_bot_soul(&self.name, &self.summary);
            }
            if memory.trim().is_empty() {
                memory = default_bot_memory();
            }
        }
        BotInput {
            name: self.name.clone(),
            summary: self.summary.clone(),
            avatar: self.avatar.clone(),
            workspace_path: self.workspace_path.clone(),
            provider: self.provider.clone(),
            model: self.model.clone().filter(|model| !model.id.is_empty()),
            effort: (!self.effort.trim().is_empty()).then(|| self.effort.trim().to_owned()),
            permission_mode: self.permission_mode.clone(),
            enabled: self.enabled,
            soul,
            memory,
        }
    }
}

pub(crate) fn bot_settings(store: Store, target: BotSettingsTarget) -> impl IntoElement {
    let form = signal(match target {
        BotSettingsTarget::New => BotForm::new(store),
        BotSettingsTarget::Bot(id) => store
            .bot(id)
            .map(|bot| BotForm::from_bot(store, &bot))
            .unwrap_or_else(|| BotForm::new(store)),
    });
    let notice = signal(Option::<String>::None);
    let workspace_open = signal(false);
    let agent_open = signal(false);
    let model_open = signal(false);
    let effort_open = signal(false);
    let permission_open = signal(false);
    let effort_model = computed(move || {
        let kind = form_provider(form);
        let model = form.with(|form| form.model.clone());
        (kind, model)
    });
    effect(move || {
        let (kind, model) = effort_model.get();
        store.ensure_agent_models_loaded(kind);
        if let Some(model) = model.as_ref() {
            store.ensure_agent_model_efforts_loaded(kind, model);
        }
    });
    effect(move || reconcile_effort(store, form));
    let show_effort = computed(move || !selected_effort_options(store, form).is_empty());

    let header = view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(14.0))
        .child(
            view()
                .flex_none()
                .w(px(48.0))
                .h(px(48.0))
                .items_center()
                .justify_center()
                .child(dynamic(move || {
                    let avatar = form.with(|form| form.avatar.clone());
                    avatar_view(&avatar, 48.0).into_element()
                })),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .gap(px(3.0))
                .child(
                    text(move || {
                        let name = form.with(|form| form.name.trim().to_owned());
                        if name.is_empty() {
                            tr("New Bot", "新建 Bot")
                        } else {
                            name
                        }
                    })
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground)
                    .truncate(),
                )
                .child(
                    text(move || {
                        tr(
                            "A local bot with its own persona, memory and home chat.",
                            "拥有独立人格、记忆与会话的本地 Bot。",
                        )
                    })
                    .text_size(px(12.5))
                    .text_color(move || theme().muted_foreground),
                ),
        );

    let sections = view()
        .w_full()
        .max_w(px(680.0))
        .flex_col()
        .gap(px(18.0))
        .child(header)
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
                .child(field_label(tr("Avatar", "头像")))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(avatar_option(form, "bunny", "Bunny", "小兔"))
                        .child(avatar_option(form, "bear", "Bear", "小熊"))
                        .child(avatar_option(form, "frog", "Frog", "青蛙")),
                )
                .child(field_label(tr("Name", "名称")))
                .child(
                    input()
                        .test_id("bot-name")
                        .value(move || form.with(|form| form.name.clone()))
                        .placeholder(move || tr("Scout", "Scout"))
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
                .child(field_label(tr("Summary", "简介")))
                .child(
                    input()
                        .test_id("bot-summary")
                        .value(move || form.with(|form| form.summary.clone()))
                        .placeholder(move || {
                            tr(
                                "What this bot is for, in one sentence",
                                "用一句话说明这个 Bot 的用途",
                            )
                        })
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
                            form.update(|form| form.summary = text);
                        }),
                ),
        ))
        .child(section_card(
            tr("Defaults", "默认配置"),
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
                                .child(field_label(tr("Workspace (optional)", "工作区（可选）")))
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
                )
                .child(
                    text(move || {
                        tr(
                            "The bot's chat starts with these defaults.",
                            "该 Bot 的会话将使用以上默认配置。",
                        )
                    })
                    .text_size(px(11.5))
                    .text_color(move || theme().muted_foreground),
                ),
        ))
        .child(section_card(
            tr("Persona and memory", "人格与记忆"),
            view()
                .w_full()
                .flex_col()
                .gap(px(12.0))
                .child(field_label("SOUL.md".to_owned()))
                .child(
                    input()
                        .test_id("bot-soul")
                        .value(move || form.with(|form| form.soul.clone()))
                        .placeholder(move || {
                            tr(
                                "What this bot is for and how it should work…",
                                "这个 Bot 的用途与工作方式…",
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
                        .h(px(140.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(FIELD_RADIUS))
                        .border_1()
                        .border_color(move || theme().border.opacity(FIELD_BORDER_OPACITY))
                        .on_change(move |text: &str| {
                            let text = text.to_owned();
                            form.update(|form| form.soul = text);
                        }),
                )
                .child(
                    text(move || {
                        tr(
                            "Stored as SOUL.md in the bot's home folder and sent with every message.",
                            "保存在 Bot 主目录的 SOUL.md 中，每条消息都会附带。",
                        )
                    })
                    .text_size(px(11.5))
                    .text_color(move || theme().muted_foreground),
                )
                .child(doc_counter(form, "bot-soul-count", |form| {
                    form.soul.chars().count()
                }))
                .child(field_label("MEMORY.md".to_owned()))
                .child(
                    input()
                        .test_id("bot-memory")
                        .value(move || form.with(|form| form.memory.clone()))
                        .placeholder(move || {
                            tr(
                                "Durable facts and preferences for this bot…",
                                "这个 Bot 需要长期记住的事实与偏好…",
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
                        .h(px(140.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(FIELD_RADIUS))
                        .border_1()
                        .border_color(move || theme().border.opacity(FIELD_BORDER_OPACITY))
                        .on_change(move |text: &str| {
                            let text = text.to_owned();
                            form.update(|form| form.memory = text);
                        }),
                )
                .child(
                    text(move || {
                        tr(
                            "Stored as MEMORY.md in the bot's home folder and sent with every message.",
                            "保存在 Bot 主目录的 MEMORY.md 中，每条消息都会附带。",
                        )
                    })
                    .text_size(px(11.5))
                    .text_color(move || theme().muted_foreground),
                )
                .child(doc_counter(form, "bot-memory-count", |form| {
                    form.memory.chars().count()
                })),
        ));

    let editing_id = form.with_untracked(|form| form.id);
    let footer = view()
        .w_full()
        .flex_none()
        .px(px(28.0))
        .py(px(12.0))
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .border_t_1()
        .border_t_color(move || theme().border.opacity(0.35))
        .child(when(editing_id.is_some(), move || {
            let id = editing_id.unwrap_or_default();
            Button::tr("Delete", "删除")
                .size(ControlSize::Md)
                .test_id("bot-delete")
                .on_press(move || confirm_delete_bot(store, id))
                .into_element()
        }))
        .child(view().flex_1())
        .child(
            switch_control(
                "bot-enabled",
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
        .child(view().w(px(8.0)))
        .child(
            Button::tr("Cancel", "取消")
                .size(ControlSize::Md)
                .test_id("bot-cancel")
                .on_press(move || store.close_bot_settings())
                .into_element(),
        )
        .child(
            Button::tr("Save", "保存")
                .size(ControlSize::Md)
                .tone(ButtonTone::Primary)
                .test_id("bot-save")
                .on_press(move || on_save(store, form, notice))
                .into_element(),
        );

    let card = view()
        .test_id("bot-settings")
        .w(px(720.0))
        .max_w(relative(0.92))
        .h(relative(0.86))
        .rounded(px(16.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.5))
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .shadow_md()
        .flex_col()
        .overflow_hidden()
        .child(modal_header(
            move || match target {
                BotSettingsTarget::Bot(_) => tr("Bot Settings", "Bot 设置"),
                BotSettingsTarget::New => tr("New Bot", "新建 Bot"),
            },
            "bot-settings-dismiss",
            move || store.close_bot_settings(),
        ))
        .child(
            scroll().flex_1().w_full().min_h(px(0.0)).child(
                view()
                    .w_full()
                    .px(px(28.0))
                    .py(px(24.0))
                    .items_center()
                    .child(sections),
            ),
        )
        .child(footer);

    modal_dialog(
        "bot-settings-dialog",
        move || match target {
            BotSettingsTarget::Bot(_) => tr("Bot Settings", "Bot 设置"),
            BotSettingsTarget::New => tr("New Bot", "新建 Bot"),
        },
        move || store.close_bot_settings(),
        card,
    )
}

fn notice_banner(notice: Signal<Option<String>>) -> impl IntoElement {
    dynamic(move || {
        let Some(message) = notice.get() else {
            return view().into_element();
        };
        view()
            .test_id("bot-settings-notice")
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
                    "bot-settings-notice-dismiss",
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

fn avatar_option(
    form: Signal<BotForm>,
    id: &'static str,
    label_en: &'static str,
    label_zh: &'static str,
) -> impl IntoElement {
    let selected = move || form.with(|form| form.avatar == id);
    button()
        .test_id(&format!("bot-avatar-{id}"))
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{}: {}",
                tr("Avatar", "头像"),
                tr(label_en, label_zh)
            )))
        })
        .selected(selected)
        .w(px(46.0))
        .h(px(46.0))
        .rounded(px(12.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || {
            if selected() {
                crate::ui::theme::accent_line()
            } else {
                theme().border.opacity(0.4)
            }
        })
        .bg(move || {
            if selected() {
                crate::ui::theme::brand_accent().opacity(0.10)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(move || theme().muted.opacity(0.5)))
        .transition_colors()
        .cursor_pointer()
        .active(|s| s.opacity(0.7))
        .items_center()
        .justify_center()
        .on_press(move || form.update(|form| form.avatar = id.to_owned()))
        .child(avatar_view(id, 38.0))
}

fn doc_counter(
    form: Signal<BotForm>,
    test_id: &'static str,
    count: fn(&BotForm) -> usize,
) -> impl IntoElement {
    text(move || {
        let count = form.with(count);
        if count > BOT_DOC_MAX_CHARS {
            format!(
                "{count} / {BOT_DOC_MAX_CHARS} — {}",
                tr(
                    "Only the first 16,000 characters are sent.",
                    "仅发送前 16,000 个字符。",
                )
            )
        } else {
            format!("{count} / {BOT_DOC_MAX_CHARS}")
        }
    })
    .test_id(test_id)
    .text_size(px(11.5))
    .text_color(move || {
        if form.with(count) > BOT_DOC_MAX_CHARS {
            theme().destructive
        } else {
            theme().muted_foreground
        }
    })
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

fn form_provider(form: Signal<BotForm>) -> ProviderKind {
    form.with(|form| ProviderKind::from_name(&form.provider))
        .unwrap_or(ProviderKind::Claude)
}

fn selected_effort_options(store: Store, form: Signal<BotForm>) -> Vec<EffortOption> {
    let kind = form_provider(form);
    let model = form.with(|form| form.model.clone());
    store.agent_model_effort_options(kind, model.as_ref())
}

fn reconcile_effort(store: Store, form: Signal<BotForm>) {
    let current = form.with(|form| form.effort.clone());
    if current.is_empty() {
        return;
    }
    let kind = form_provider(form);
    let model = form.with(|form| form.model.clone());
    if !store.agent_model_effort_options_known(kind, model.as_ref()) {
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

fn selected_model_key(store: Store, form: Signal<BotForm>) -> String {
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

fn workspace_select(store: Store, form: Signal<BotForm>, open: Signal<bool>) -> impl IntoElement {
    let trigger = select_trigger(
        "bot-workspace",
        SelectTriggerTone::Outlined(SelectSize::Regular),
        true,
        move || open.get(),
        move || {
            let path = form.with(|form| form.workspace_path.clone());
            if path.trim().is_empty() {
                tr("None (standalone)", "无（独立运行）")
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
            let mut items = vec![SelectItem::new(
                STANDALONE_WORKSPACE_VALUE,
                tr("None (standalone)", "无（独立运行）").to_owned(),
            )];
            items.extend(
                store
                    .workspaces_signal()
                    .get()
                    .into_iter()
                    .filter(|workspace| workspace.bot_owner.is_none())
                    .map(|workspace| {
                        let path = workspace.path.get().to_string();
                        SelectItem::new(path.clone(), workspace_short_name(&path))
                    }),
            );
            items
        },
        move || {
            let path = form.with(|form| form.workspace_path.clone());
            let value = if path.trim().is_empty() {
                STANDALONE_WORKSPACE_VALUE.to_owned()
            } else {
                path
            };
            Some(SharedString::from(value))
        },
        move |value: &Option<SharedString>| {
            if let Some(value) = value.as_deref() {
                let path = if value == STANDALONE_WORKSPACE_VALUE {
                    String::new()
                } else {
                    value.to_owned()
                };
                form.update(|form| form.workspace_path = path);
            }
        },
        |_| {},
        move || Some(SharedString::from(tr("Workspace", "工作区"))),
        move || tr("No workspaces available.", "暂无可选工作区。").to_owned(),
        move |entry: &SelectEntry| {
            let value = entry.value.as_ref().to_string();
            if value == STANDALONE_WORKSPACE_VALUE {
                return OptionRow::new(
                    format!("bot-workspace-option-{}", entry.index),
                    entry.title.to_string(),
                )
                .leading(
                    view()
                        .flex_none()
                        .text_color(move || theme().muted_foreground)
                        .child(control_icon(FOLDER_ICON, 16.0)),
                )
                .description(tr(
                    "Runs in the bot's own home folder.",
                    "在 Bot 自己的主目录中运行。",
                ))
                .selected(move || form.with(|form| form.workspace_path.trim().is_empty()))
                .into_element();
            }
            let path = value;
            let selected_path = path.clone();
            OptionRow::new(
                format!("bot-workspace-option-{}", entry.index),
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

fn agent_select(store: Store, form: Signal<BotForm>, open: Signal<bool>) -> impl IntoElement {
    let trigger = select_trigger(
        "bot-agent",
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
                format!("bot-agent-option-{}", entry.value),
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

fn model_select(store: Store, form: Signal<BotForm>, open: Signal<bool>) -> impl IntoElement {
    let trigger = select_trigger(
        "bot-model",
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
                return OptionRow::new("bot-model-option-default", entry.title.to_string())
                    .selected(move || selected_model_key(store, form) == DEFAULT_MODEL_VALUE)
                    .into_element();
            }
            if key == LOADING_MODEL_VALUE {
                return OptionRow::new("bot-model-option-loading", entry.title.to_string())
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
                    let mut row =
                        OptionRow::new(format!("bot-model-option-{key}"), entry.title.to_string())
                            .selected(move || selected_model_key(store, form) == selected_key);
                    if let Some(multiplier) = model.credit_multiplier.clone() {
                        row = row
                            .badge_with_test_id(format!("bot-model-multiplier-{key}"), multiplier);
                    }
                    row.into_element()
                }
                None => OptionRow::new(format!("bot-model-option-{key}"), entry.title.to_string())
                    .into_element(),
            }
        },
        trigger,
    )
}

fn effort_select(store: Store, form: Signal<BotForm>, open: Signal<bool>) -> impl IntoElement {
    let trigger = select_trigger(
        "bot-effort",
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
                format!("bot-effort-option-{option_id}"),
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

fn permission_select(form: Signal<BotForm>, open: Signal<bool>) -> impl IntoElement {
    let trigger = select_trigger(
        "bot-permission",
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
                    format!("bot-permission-option-{value}"),
                    entry.title.to_string(),
                )
                .into_element();
            };
            let selected_value = value.clone();
            OptionRow::new(
                format!("bot-permission-option-{}", mode.as_str()),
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
            .selected(move || form.with(|form| form.permission_mode == selected_value))
            .into_element()
        },
        trigger,
    )
}

fn on_save(store: Store, form: Signal<BotForm>, notice: Signal<Option<String>>) {
    let current = form.with_untracked(|form| form.clone());
    let input = current.to_input();
    let needs_confirm =
        input.permission_mode == "full-access" && current.original_permission_mode != "full-access";
    if !needs_confirm {
        save_form(store, current.id, input, notice);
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
            save_form(store, id, input, notice);
        }
    });
}

fn save_form(store: Store, id: Option<BotId>, input: BotInput, notice: Signal<Option<String>>) {
    let owner = store.owner_handle();
    owner.run(move || {
        drop(spawn(async move {
            match store.save_bot(id, &input).await {
                Ok(bot_id) => {
                    if id.is_none() {
                        store.open_bot(bot_id).await;
                    }
                    notice.set(None);
                    store.close_bot_settings();
                }
                Err(error) => notice.set(Some(error)),
            }
        }));
    });
}

fn confirm_delete_bot(store: Store, id: BotId) {
    let name = store.bot(id).map(|bot| bot.name).unwrap_or_default();
    spawn(async move {
        let answer = nsh_core::element::dialog(AlertDialogRequest {
            id: 0,
            title: Some(tr("Delete this bot?", "删除这个 Bot？")),
            message: Some(format!(
                "{} {name}",
                tr(
                    "Its chats and home files will be removed.",
                    "它的会话与主目录文件将被删除。"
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
            store.delete_bot(id);
        }
    });
}

fn model_option_title(model: &ModelInfo) -> String {
    if model.name.is_empty() {
        model.id.clone()
    } else {
        model.name.clone()
    }
}

fn workspace_short_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.to_owned())
}
