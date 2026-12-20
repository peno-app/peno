//! Bottom composer, send/stop button and permission approval bar.

use nsh_base::theme;
use nsh_core::element::input;
use nsh_core::prelude::*;

use crate::state::{PermissionDecision, PendingPermission, SessionModel, SessionStatus, Store};
use crate::ui::{ghost_button, primary_button};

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
                .child(
                    text(move || {
                        if draft.get().trim().is_empty() {
                            "Claude Code · 本机".to_owned()
                        } else {
                            "Enter 发送 · Shift+Enter 换行".to_owned()
                        }
                    })
                    .text_size(px(11.0))
                    .text_color(move || theme().muted_foreground),
                )
                .child(
                    when(
                        move || status() == SessionStatus::Idle,
                        move || send_button(store, draft),
                    )
                    .otherwise(move || stop_button(store)),
                ),
        )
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
