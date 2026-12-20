//! Bottom composer: permission approval bar, input card, agent/model
//! selectors, send/stop controls and the workspace status strip (Git branch
//! on the left, context usage on the right).

use std::time::Duration;

use nsh_base::theme;
use nsh_base::tooltip;
use nsh_core::element::{ImageSrc, input, svg};
use nsh_core::prelude::*;

use crate::agent::events::ModelInfo;
use crate::agent::provider::ProviderKind;
use crate::state::{
    GitCheckout, PermissionDecision, PendingPermission, SessionMeta, SessionModel, SessionStatus,
    Store,
};
use crate::ui::{ghost_button, primary_button};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Menu {
    None,
    Agent,
    Model,
}

// Inline 14px stroke icons (lucide-style, `currentColor` follows the theme).
const GIT_BRANCH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="6" y1="3" x2="6" y2="15"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/></svg>"#;
const COMMIT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><line x1="3" y1="12" x2="9" y2="12"/><line x1="15" y1="12" x2="21" y2="12"/></svg>"#;
const CHECK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>"#;
const SHIELD_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/><path d="M12 8v4"/><circle cx="12" cy="16" r="0.5" fill="currentColor"/></svg>"#;

fn icon(markup: &str) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .flex_none()
        .w(px(14.0))
        .h(px(14.0))
}

pub fn composer(store: Store, session: SessionModel) -> impl IntoElement {
    let permission = session.permission;
    let git = store.active_workspace().map(|workspace| workspace.git);
    view()
        .flex_none()
        .w_full()
        .px(px(24.0))
        .pb(px(16.0))
        .pt(px(8.0))
        .flex_col()
        .gap(px(10.0))
        .child(when(
            move || permission.get().is_some(),
            move || permission_bar(store, session),
        ))
        .child(input_card(store, session, git))
}

fn permission_bar(store: Store, session: SessionModel) -> impl IntoElement {
    let permission = session.permission;
    let session_id = session.id;
    view()
        .test_id("permission-bar")
        .w_full()
        .rounded(px(14.0))
        .border_1()
        .border_color(move || theme().destructive.opacity(0.4))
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
                    view()
                        .flex_none()
                        .text_color(move || theme().destructive)
                        .child(icon(SHIELD_ICON)),
                )
                .child(
                    text("Approval required")
                        .flex_none()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().destructive),
                )
                .child(
                    view()
                        .flex_none()
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .bg(move || theme().secondary)
                        .child(
                            text(move || pending_tool(&permission))
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || theme().foreground),
                        ),
                )
                .child(
                    text(move || pending_summary(&permission))
                        .flex_1()
                        .min_w(px(0.0))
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
                .child(ghost_button("Deny", move || {
                    store.respond_permission(session_id, PermissionDecision::Deny)
                }))
                .child(ghost_button("Always Allow for Session", move || {
                    store.respond_permission(session_id, PermissionDecision::AllowAlways)
                }))
                .child(primary_button("Allow Once", move || {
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

fn input_card(
    store: Store,
    session: SessionModel,
    git: Option<Signal<Option<GitCheckout>>>,
) -> impl IntoElement {
    let draft = store.composer_signal();
    let height = signal(px(0.0));
    let menu = signal(Menu::None);
    let status = move || session.meta.get().status;
    view()
        .w_full()
        .rounded(px(16.0))
        .border_1()
        .border_color(move || theme().input)
        .bg(move || theme().card)
        .flex_col()
        // Input area + menus.
        .child(
            view()
                .w_full()
                .px(px(14.0))
                .pt(px(12.0))
                .pb(px(8.0))
                .flex_col()
                .gap(px(8.0))
                .child(when(
                    move || menu.get() == Menu::Agent,
                    move || menu_panel(agent_menu(store, session, menu)),
                ))
                .child(when(
                    move || menu.get() == Menu::Model,
                    move || menu_panel(model_menu(store, session, menu)),
                ))
                .child(
                    input()
                        .test_id("composer-input")
                        .value(move || draft.get())
                        .on_change(move |text: &str| draft.set(text.to_owned()))
                        .placeholder(move || {
                            let name = session.meta.with(|meta| meta.provider.display_name());
                            format!("Message {name}… (Enter to send, Shift+Enter for a new line)")
                        })
                        .multiline(true)
                        .submit_behavior(SubmitBehavior::Submit)
                        .auto_capitalize(AutoCapitalize::None)
                        .auto_correct(false)
                        .text_size(px(14.0))
                        .text_color(move || theme().foreground)
                        .placeholder_color(move || {
                            nsh_core::element::color(theme().muted_foreground)
                        })
                        .bg(AdaptiveColor::TRANSPARENT)
                        .w_full()
                        .h(move || height.get().min(px(180.0)).max(px(22.0)) + px(8.0))
                        .on_content_size_change(move |size: &Size<Points>| {
                            height.set(size.height);
                        })
                        .on_submit(move |_: &str| {
                            store.send_composer();
                        }),
                ),
        )
        // Controls row: agent/model on the left, send/stop on the right.
        .child(
            view()
                .w_full()
                .px(px(12.0))
                .pt(px(8.0))
                .pb(px(8.0))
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
                .child(
                    when(
                        move || status() == SessionStatus::Idle,
                        move || send_button(store, draft),
                    )
                    .otherwise(move || stop_button(store)),
                ),
        )
        // Status strip: Git branch bottom-left, context usage bottom-right.
        .child(status_strip(session, git))
}

fn menu_panel(content: impl IntoElement) -> impl IntoElement {
    view()
        .w_full()
        .rounded(px(10.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().background)
        .px(px(5.0))
        .py(px(4.0))
        .child(content)
}

fn status_strip(
    session: SessionModel,
    git: Option<Signal<Option<GitCheckout>>>,
) -> impl IntoElement {
    view()
        .test_id("composer-status-strip")
        .w_full()
        .px(px(12.0))
        .py(px(7.0))
        .border_t_1()
        .border_t_color(move || theme().border)
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(git_chip(git))
        .child(context_chip(session))
}

/// Bottom-left Git branch / detached commit chip. Copies the branch name on
/// click and briefly shows a check mark.
fn git_chip(git: Option<Signal<Option<GitCheckout>>>) -> impl IntoElement {
    let copied = signal(false);
    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .child(when(
            move || git.is_some_and(|signal| signal.get().is_some()),
            move || {
                let signal = git.expect("checked by when");
                view()
                    .test_id("composer-git-branch")
                    .min_w(px(0.0))
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .cursor_pointer()
                    .active(|s| s.opacity(0.65))
                    .tooltip(tooltip().child(
                        view()
                            .px(px(9.0))
                            .py(px(6.0))
                            .rounded(px(7.0))
                            .border_1()
                            .border_color(move || theme().border)
                            .bg(move || theme().card)
                            .child(
                                text(move || match signal.get() {
                                    Some(checkout) => {
                                        format!("{} · Click to copy", checkout.description())
                                    }
                                    None => String::new(),
                                })
                                .text_size(px(11.0))
                                .text_color(move || theme().foreground),
                            ),
                    ))
                    .on_press(move || {
                        if let Some(checkout) = signal.get_untracked() {
                            let _ = set_clipboard_text(checkout.copy_text());
                            copied.set(true);
                            set_timeout(Duration::from_millis(1200), move || copied.set(false));
                        }
                    })
                    .child(
                        view()
                            .flex_none()
                            .text_color(move || {
                                if copied.get() {
                                    theme().primary
                                } else {
                                    theme().muted_foreground
                                }
                            })
                            .child(
                                svg(move || {
                                    let detached = matches!(
                                        signal.get(),
                                        Some(GitCheckout::Detached(_))
                                    );
                                    ImageSrc::svg_markup(if copied.get() {
                                        CHECK_ICON
                                    } else if detached {
                                        COMMIT_ICON
                                    } else {
                                        GIT_BRANCH_ICON
                                    })
                                })
                                .flex_none()
                                .w(px(14.0))
                                .h(px(14.0)),
                            ),
                    )
                    .child(
                        text(move || {
                            if copied.get() {
                                "Copied".to_owned()
                            } else {
                                signal
                                    .get()
                                    .map(|checkout| checkout.label())
                                    .unwrap_or_default()
                            }
                        })
                        .min_w(px(0.0))
                        .text_size(px(11.0))
                        .text_color(move || {
                            if copied.get() {
                                theme().primary
                            } else {
                                theme().muted_foreground
                            }
                        })
                        .truncate(),
                    )
            },
        ))
}

/// Bottom-right context usage: small progress ring + percentage, with a
/// tooltip showing used / window tokens. Unknown usage shows an em dash
/// instead of a misleading 0%.
fn context_chip(session: SessionModel) -> impl IntoElement {
    let meta = move || session.meta.get();
    let pct = move || context_percent(&meta());
    let color = move || match pct() {
        Some(pct) if pct >= 90 => theme().destructive,
        Some(pct) if pct >= 70 => theme().chart_2,
        _ => theme().muted_foreground,
    };
    view()
        .test_id("composer-context-usage")
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .text_color(color)
        .tooltip(tooltip().child(
            view()
                .px(px(9.0))
                .py(px(6.0))
                .rounded(px(7.0))
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().card)
                .child(
                    text(move || context_tooltip(&meta()))
                        .text_size(px(11.0))
                        .text_color(move || theme().foreground),
                ),
        ))
        .child(
            svg(move || ImageSrc::svg_markup(&context_ring_markup(pct())))
                .flex_none()
                .w(px(14.0))
                .h(px(14.0)),
        )
        .child(
            text(move || match pct() {
                Some(pct) => format!("{pct}%"),
                None => "—".to_owned(),
            })
            .text_size(px(11.0))
            .text_color(color),
        )
}

fn context_percent(meta: &SessionMeta) -> Option<u8> {
    let tokens = meta.context_tokens?;
    let window = meta.context_window.filter(|window| *window > 0)?;
    let pct = ((tokens as f64 / window as f64) * 100.0).round();
    Some(pct.clamp(0.0, 100.0) as u8)
}

fn context_tooltip(meta: &SessionMeta) -> String {
    match (meta.context_tokens, meta.context_window.filter(|w| *w > 0)) {
        (Some(tokens), Some(window)) => {
            let pct = context_percent(meta).unwrap_or(0);
            format!(
                "Context {} / {} tokens ({pct}%)",
                format_tokens(tokens),
                format_tokens(window)
            )
        }
        (Some(tokens), None) => format!("Context ~{} tokens · window size unknown", format_tokens(tokens)),
        _ => "No context data yet — send a message to see it".to_owned(),
    }
}

fn format_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{:.1}K", tokens as f64 / 1_000.0)
    } else {
        tokens.to_string()
    }
}

fn context_ring_markup(pct: Option<u8>) -> String {
    const CENTER: f32 = 7.0;
    const RADIUS: f32 = 5.2;
    let circumference = 2.0 * std::f32::consts::PI * RADIUS;
    let filled = circumference * f32::from(pct.unwrap_or(0).min(100)) / 100.0;
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 14 14"><circle cx="{CENTER}" cy="{CENTER}" r="{RADIUS}" fill="none" stroke="currentColor" stroke-opacity="0.22" stroke-width="1.8"/><circle cx="{CENTER}" cy="{CENTER}" r="{RADIUS}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-dasharray="{filled:.2} {:.2}" transform="rotate(-90 {CENTER} {CENTER})"/></svg>"#,
        (circumference - filled).max(0.0)
    )
}

/// Selector button shown only before the first message: the agent is locked
/// once a session starts.
fn agent_button(session: SessionModel, menu: Signal<Menu>) -> impl IntoElement {
    view()
        .test_id("agent-select")
        .px(px(8.0))
        .py(px(5.0))
        .rounded(px(8.0))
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
            move || menu_hint("No agents available. Check Settings."),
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
        .rounded(px(8.0))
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
        .child(
            when(
                move || !loaded.get(),
                move || menu_hint("Loading models…"),
            ),
        )
        .child(
            when(
                move || loaded.get() && models.with(Vec::is_empty),
                move || menu_hint("No models available"),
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
    let provider = model.provider.clone().unwrap_or_default();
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
        None => "Default".to_owned(),
    }
}

fn send_button(store: Store, draft: Signal<String>) -> impl IntoElement {
    let enabled = move || !draft.get().trim().is_empty();
    view()
        .flex_none()
        .px(px(14.0))
        .py(px(7.0))
        .rounded(px(9.0))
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
            text("Send")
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
        .flex_none()
        .px(px(14.0))
        .py(px(7.0))
        .rounded(px(9.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().background)
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .on_press(move || store.stop_active())
        .child(
            text("Stop")
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().foreground),
        )
}
