//! Bottom composer, send/stop button, agent/model selectors and the
//! permission approval bar.

use nsh_base::theme;
use nsh_core::element::input;
use nsh_core::prelude::*;

use crate::agent::events::ModelInfo;
use crate::agent::provider::ProviderKind;
use crate::state::{PermissionDecision, PendingPermission, SessionModel, SessionStatus, Store};
use crate::ui::{ghost_button, primary_button};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Menu {
    None,
    Agent,
    Model,
}

pub fn composer(store: Store, session: SessionModel) -> impl IntoElement {
    let permission = session.permission;
    view()
        .flex_none()
        .w_full()
        .px(px(24.0))
        .pb(px(18.0))
        .pt(px(8.0))
        .flex_col()
        .gap(px(10.0))
        .child(
            when(
                move || permission.get().is_some(),
                move || permission_bar(store, session),
            ),
        )
        .child(input_card(store, session))
}

fn permission_bar(store: Store, session: SessionModel) -> impl IntoElement {
    let permission = session.permission;
    let session_id = session.id;
    view()
        .w_full()
        .rounded(px(12.0))
        .border_1()
        .border_color(move || theme().destructive.opacity(0.45))
        .bg(move || theme().card)
        .px(px(14.0))
        .py(px(12.0))
        .flex_col()
        .gap(px(10.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    text("需要你批准")
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().destructive),
                )
                .child(
                    text(move || pending_tool(&permission))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().card_foreground),
                )
                .child(
                    text(move || pending_summary(&permission))
                        .flex_1()
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground)
                        .truncate(),
                ),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .child(ghost_button("拒绝", move || {
                    store.respond_permission(session_id, PermissionDecision::Deny)
                }))
                .child(ghost_button("本会话总是允许", move || {
                    store.respond_permission(session_id, PermissionDecision::AllowAlways)
                }))
                .child(primary_button("允许一次", move || {
                    store.respond_permission(session_id, PermissionDecision::AllowOnce)
                })),
        )
}

fn pending_tool(permission: &Signal<Option<PendingPermission>>) -> String {
    permission.with(|pending| {
        pending
            .as_ref()
            .map(|pending| pending.tool_name.clone())
            .unwrap_or_default()
    })
}

fn pending_summary(permission: &Signal<Option<PendingPermission>>) -> String {
    permission.with(|pending| {
        pending
            .as_ref()
            .map(|pending| pending.summary.clone())
            .unwrap_or_default()
    })
}

fn input_card(store: Store, session: SessionModel) -> impl IntoElement {
    let draft = store.composer_signal();
    let height = signal(px(0.0));
    let menu = signal(Menu::None);
    let status = move || session.meta.get().status;
    view()
        .w_full()
        .rounded(px(14.0))
        .border_1()
        .border_color(move || theme().input)
        .bg(move || theme().card)
        .px(px(12.0))
        .py(px(10.0))
        .flex_col()
        .gap(px(8.0))
        .child(when(
            move || menu.get() == Menu::Agent,
            move || agent_menu(store, session, menu),
        ))
        .child(when(
            move || menu.get() == Menu::Model,
            move || model_menu(store, session, menu),
        ))
        .child(
            input()
                .test_id("composer-input")
                .value(move || draft.get())
                .on_change(move |text: &str| draft.set(text.to_owned()))
                .placeholder("给 Claude Code 发消息…（Enter 发送，Shift+Enter 换行）")
                .multiline(true)
                .submit_behavior(SubmitBehavior::Submit)
                .auto_capitalize(AutoCapitalize::None)
                .auto_correct(false)
                .text_size(px(14.0))
                .text_color(move || theme().foreground)
                .placeholder_color(move || nsh_core::element::color(theme().muted_foreground))
                .bg(AdaptiveColor::TRANSPARENT)
                .w_full()
                .h(move || height.get().min(px(180.0)).max(px(22.0)) + px(8.0))
                .on_content_size_change(move |size: &Size<Points>| {
                    height.set(size.height);
                })
                .on_submit(move |_: &str| {
                    store.send_composer();
                }),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(when(
                            move || !session.meta.with(|meta| meta.started),
                            move || agent_button(session, menu),
                        ))
                        .child(model_button(store, session, menu)),
                )
                .child(when(
                    move || status() == SessionStatus::Idle,
                    move || send_button(store, draft),
                ).otherwise(move || stop_button(store))),
        )
}

/// Selector button shown only before the first message: the agent is locked
/// once a session starts.
fn agent_button(session: SessionModel, menu: Signal<Menu>) -> impl IntoElement {
    view()
        .test_id("agent-select")
        .px(px(8.0))
        .py(px(5.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(move || theme().border)
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .on_press(move || {
            let next = if menu.get() == Menu::Agent {
                Menu::None
            } else {
                Menu::Agent
            };
            menu.set(next);
        })
        .child(
            text(move || {
                format!(
                    "Agent: {} ▾",
                    session.meta.with(|meta| meta.provider.display_name())
                )
            })
            .text_size(px(12.0))
            .text_color(move || theme().foreground),
        )
}

fn agent_menu(store: Store, session: SessionModel, menu: Signal<Menu>) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(2.0))
        .pb(px(6.0))
        .border_b_1()
        .border_b_color(move || theme().border)
        .child(each(
            move || {
                store
                    .agents_signal()
                    .get()
                    .into_iter()
                    .filter(|status| status.selectable())
                    .map(|status| status.kind)
                    .collect::<Vec<_>>()
            },
            |kind: &ProviderKind| kind.as_str(),
            move |kind, _| agent_option(store, session, menu, kind.get()),
        ))
        .child(when(
            move || {
                store
                    .agents_signal()
                    .with(|list| !list.iter().any(|status| status.selectable()))
            },
            move || menu_hint("没有可用的 Agent，请在设置中检查"),
        ))
}

fn agent_option(
    store: Store,
    session: SessionModel,
    menu: Signal<Menu>,
    kind: ProviderKind,
) -> impl IntoElement {
    let is_current = move || session.meta.with(|meta| meta.provider == kind);
    view()
        .test_id(match kind {
            ProviderKind::Claude => "agent-option-claude",
            ProviderKind::Pi => "agent-option-pi",
            ProviderKind::Codex => "agent-option-codex",
            ProviderKind::Qoder => "agent-option-qoder",
            ProviderKind::CodeBuddy => "agent-option-codebuddy",
        })
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(move || {
            if is_current() {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .on_press(move || {
            store.set_session_provider(session.id, kind);
            menu.set(Menu::None);
        })
        .child(text(kind.display_name()).text_size(px(13.0)))
        .child(
            text(move || if is_current() { "✓" } else { "" })
                .text_size(px(12.0))
                .text_color(move || theme().primary),
        )
}

fn model_button(store: Store, session: SessionModel, menu: Signal<Menu>) -> impl IntoElement {
    view()
        .min_w(px(0.0))
        .px(px(8.0))
        .py(px(5.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(move || theme().border)
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .on_press(move || {
            if menu.get() == Menu::Model {
                menu.set(Menu::None);
            } else {
                store.ensure_models_loaded(session.id);
                menu.set(Menu::Model);
            }
        })
        .child(
            view()
                .test_id("model-select")
                .child(
                    text(move || format!("Model: {}", current_model_label(session)))
                        .text_size(px(12.0))
                        .text_color(move || theme().foreground)
                        .truncate(),
                ),
        )
}

fn model_menu(store: Store, session: SessionModel, menu: Signal<Menu>) -> impl IntoElement {
    let models = session.models;
    let loaded = session.models_loaded;
    view()
        .w_full()
        .flex_col()
        .gap(px(2.0))
        .pb(px(6.0))
        .border_b_1()
        .border_b_color(move || theme().border)
        .child(
            when(
                move || !loaded.get(),
                move || {
                    menu_hint("正在加载模型列表…")
                },
            ),
        )
        .child(
            when(
                move || loaded.get() && models.with(Vec::is_empty),
                move || menu_hint("没有可用模型"),
            ),
        )
        .child(each(
            move || models.get(),
            |model: &ModelInfo| model.key(),
            move |model, _| model_option(store, session, menu, model.get()),
        ))
}

fn menu_hint(text_value: &'static str) -> impl IntoElement {
    view().px(px(8.0)).py(px(6.0)).child(
        text(text_value)
            .text_size(px(12.0))
            .text_color(move || theme().muted_foreground),
    )
}

fn model_option(
    store: Store,
    session: SessionModel,
    menu: Signal<Menu>,
    model: ModelInfo,
) -> impl IntoElement {
    let option_for_press = model.clone();
    let option_bg = model.clone();
    let option_check = model.clone();
    let provider = model
        .provider
        .clone()
        .unwrap_or_default();
    view()
        .test_id(&format!("model-option-{}", model.key()))
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(move || {
            if option_is_current(session, &option_bg) {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .on_press(move || {
            store.set_session_model(session.id, option_for_press.clone());
            menu.set(Menu::None);
        })
        .child(
            text(model.name.clone())
                .flex_1()
                .text_size(px(13.0))
                .text_color(move || theme().foreground)
                .truncate(),
        )
        .child(
            text(provider)
                .text_size(px(11.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(move || {
                if option_is_current(session, &option_check) {
                    "✓"
                } else {
                    ""
                }
            })
            .text_size(px(12.0))
            .text_color(move || theme().primary),
        )
}

fn option_is_current(session: SessionModel, option: &ModelInfo) -> bool {
    session
        .meta
        .with(|meta| meta.model.as_ref().is_some_and(|current| same_model(current, option)))
}

/// Whether `current` (the session's current/observed model) refers to `option`.
fn same_model(current: &ModelInfo, option: &ModelInfo) -> bool {
    if current.key() == option.key() || current.id == option.id {
        return true;
    }
    match (&current.provider, &option.provider) {
        (None, None) => option.resolved.as_deref() == Some(current.id.as_str()),
        _ => false,
    }
}

fn current_model_label(session: SessionModel) -> String {
    let meta = session.meta.get();
    let models = session.models.get();
    match &meta.model {
        Some(current) => models
            .iter()
            .find(|option| same_model(current, option))
            .map(|option| option.name.clone())
            .unwrap_or_else(|| current.name.clone()),
        None => "默认".to_owned(),
    }
}

fn send_button(store: Store, draft: Signal<String>) -> impl IntoElement {
    let enabled = move || !draft.get().trim().is_empty();
    view()
        .px(px(14.0))
        .py(px(7.0))
        .rounded(move || theme().radius)
        .bg(move || {
            if enabled() {
                theme().primary
            } else {
                theme().muted
            }
        })
        .opacity(move || if enabled() { 1.0_f32 } else { 0.55_f32 })
        .active(|s| s.opacity(0.75))
        .cursor_pointer()
        .on_press(move || {
            store.send_composer();
        })
        .child(
            text("发送")
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if enabled() {
                        theme().primary_foreground
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
}

fn stop_button(store: Store) -> impl IntoElement {
    view()
        .px(px(14.0))
        .py(px(7.0))
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().background)
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .on_press(move || store.stop_active())
        .child(
            text("停止")
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().foreground),
        )
}
