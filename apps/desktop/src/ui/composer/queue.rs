//! Queued follow-up panel shown between the permission bar and input card.

use super::*;
use crate::state::SendOutcome;
use peno_daemon::state::{FallbackReason, QueuedPromptSnapshot};

pub(super) fn outcome_notice(outcome: &SendOutcome) -> Option<String> {
    let text = match outcome {
        SendOutcome::QueuedFallback { reason, .. } => match reason {
            FallbackReason::WaitingPermission => tr(
                "You can't steer while an approval is pending; queued instead.",
                "等待审批时无法中途插入，已改为排队。",
            ),
            FallbackReason::SlashCommand => tr(
                "Commands can't be steered mid-turn; queued instead.",
                "命令不支持中途插入，已改为排队。",
            ),
            FallbackReason::SteerRefused => tr(
                "Steering wasn't accepted; queued instead.",
                "中途插入未被接受，已改为排队。",
            ),
            FallbackReason::SteerUnsupported | FallbackReason::SteerPending => tr(
                "Steer isn't available right now; queued instead.",
                "当前无法中途插入，已改为排队。",
            ),
        },
        SendOutcome::QueueFull => tr(
            "Queue is full (8). Wait for the next turn or remove a queued message.",
            "队列已满（最多 8 条）。请等待下一回合或先移除一条。",
        ),
        SendOutcome::Rejected { reason } => match reason.as_str() {
            "empty" => String::new(),
            "blocked" => tr(
                "This session can't accept messages right now.",
                "当前会话暂时无法发送消息。",
            ),
            _ => tr("The message wasn't sent.", "消息未发送。"),
        },
        _ => return None,
    };
    if text.is_empty() { None } else { Some(text) }
}

pub(super) fn queue_panel(
    store: Store,
    session: SessionModel,
    notice: Signal<Option<String>>,
) -> impl IntoElement {
    let expanded = signal(false);
    let paused = move || session.queue_paused.get();
    let queue = session.queue;
    let visible = computed(move || {
        let items = queue.get();
        if expanded.get() {
            items
        } else {
            items.into_iter().take(3).collect::<Vec<_>>()
        }
    });
    let total = move || queue.get().len();
    view()
        .test_id("composer-queue")
        .w_full()
        .rounded(px(15.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .px(px(12.0))
        .py(px(8.0))
        .flex_col()
        .gap(px(6.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    text(move || {
                        if chinese() {
                            format!("排队中 ({})", total())
                        } else {
                            format!("Queued ({})", total())
                        }
                    })
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().muted_foreground),
                )
                .child(when(
                    move || total() > 3,
                    move || {
                        Button::tr(
                            if expanded.get() {
                                "Show less"
                            } else {
                                "Show all"
                            },
                            if expanded.get() { "收起" } else { "展开" },
                        )
                        .size(ControlSize::Xs)
                        .tone(ButtonTone::Ghost)
                        .test_id("composer-queue-toggle")
                        .on_press(move || expanded.update(|value| *value = !*value))
                        .into_element()
                    },
                )),
        )
        .child(when(paused, move || {
            view()
                .test_id("composer-queue-paused")
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    text(move || tr("Queue paused after stopping", "已停止，队列已暂停"))
                        .text_size(px(11.5))
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    Button::tr("Resume", "继续")
                        .size(ControlSize::Xs)
                        .tone(ButtonTone::Outline)
                        .test_id("composer-queue-resume")
                        .on_press(move || {
                            store.resume_queue(session.id);
                        })
                        .into_element(),
                )
        }))
        .child(each(
            visible,
            |item: &QueuedPromptSnapshot| item.id,
            move |item, index| queue_row(store, session, item, index, notice),
        ))
}

fn queue_row(
    store: Store,
    session: SessionModel,
    item: ReadSignal<QueuedPromptSnapshot>,
    index: ReadSignal<usize>,
    notice: Signal<Option<String>>,
) -> AnyElement {
    let id = item.get_untracked().id;
    dynamic(move || {
        let current = item.get();
        let index = index.get();
        let status = session.meta.get().status;
        let can_steer = session.can_steer.get();
        let paused = session.queue_paused.get();
        let steering = session.steering_id.get() == Some(current.id);
        let text_preview = {
            let text = current.text.trim();
            if text.is_empty() {
                current
                    .attachments
                    .iter()
                    .map(|attachment| attachment.name.as_str())
                    .filter(|name| !name.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                text.to_owned()
            }
        };
        let attachment_count = current.attachments.len();
        let row_notice = notice;
        view()
            .test_id(&format!("composer-queue-item-{index}"))
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .px(px(4.0))
            .py(px(3.0))
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        text(move || text_preview.clone())
                            .w_full()
                            .text_size(px(12.0))
                            .text_color(move || theme().foreground)
                            .truncate(),
                    )
                    .child(when(
                        move || attachment_count > 0,
                        move || {
                            text(move || {
                                if chinese() {
                                    format!("{attachment_count} 个附件")
                                } else if attachment_count == 1 {
                                    "1 attachment".to_owned()
                                } else {
                                    format!("{attachment_count} attachments")
                                }
                            })
                            .text_size(px(10.5))
                            .text_color(move || theme().muted_foreground)
                        },
                    )),
            )
            .child(
                view()
                    .flex_none()
                    .flex_row()
                    .items_center()
                    .gap(px(2.0))
                    .child(when(
                        move || status == SessionStatus::Idle,
                        move || {
                            let store = store;
                            Button::tr("Send now", "立即发送")
                                .size(ControlSize::Xs)
                                .tone(ButtonTone::Ghost)
                                .test_id(format!("composer-queue-steer-{index}"))
                                .on_press(move || {
                                    let outcome = store.promote_queued(session.id, id);
                                    row_notice.set(outcome_notice(&outcome));
                                })
                                .into_element()
                        },
                    ))
                    .child(when(
                        move || status != SessionStatus::Idle && (can_steer || steering),
                        move || {
                            if steering {
                                Button::tr("Steering…", "插入中…")
                                    .size(ControlSize::Xs)
                                    .tone(ButtonTone::Ghost)
                                    .disabled(|| true)
                                    .test_id(format!("composer-queue-steer-{index}"))
                                    .into_element()
                            } else {
                                let store = store;
                                Button::tr("Steer now", "立即插入")
                                    .size(ControlSize::Xs)
                                    .tone(ButtonTone::Ghost)
                                    .disabled(move || paused)
                                    .test_id(format!("composer-queue-steer-{index}"))
                                    .on_press(move || {
                                        let outcome = store.promote_queued(session.id, id);
                                        row_notice.set(outcome_notice(&outcome));
                                    })
                                    .into_element()
                            }
                        },
                    ))
                    .child(
                        Button::tr("Edit", "编辑")
                            .size(ControlSize::Xs)
                            .tone(ButtonTone::Ghost)
                            .test_id(format!("composer-queue-edit-{index}"))
                            .on_press(move || {
                                let Some(queued) = store.withdraw_queued(session.id, id) else {
                                    return;
                                };
                                let draft_sig = session.draft;
                                let mut caret = 0u32;
                                draft_sig.update(|draft| {
                                    if draft.is_empty() {
                                        *draft = queued;
                                    } else {
                                        if !queued.text.trim().is_empty() {
                                            if !draft.text.is_empty() && !draft.text.ends_with('\n')
                                            {
                                                draft.text.push_str("\n\n");
                                            } else if !draft.text.is_empty() {
                                                draft.text.push('\n');
                                            }
                                            draft.text.push_str(&queued.text);
                                        }
                                        let room = draft_model::MAX_ATTACHMENTS
                                            .saturating_sub(draft.attachments.len());
                                        draft
                                            .attachments
                                            .extend(queued.attachments.into_iter().take(room));
                                    }
                                    caret = draft.text.encode_utf16().count() as u32;
                                    draft.caret = caret;
                                });
                                store.request_composer_focus(caret);
                                row_notice.set(None);
                            })
                            .into_element(),
                    )
                    .child(
                        Button::tr("Remove", "删除")
                            .size(ControlSize::Xs)
                            .tone(ButtonTone::Ghost)
                            .test_id(format!("composer-queue-remove-{index}"))
                            .on_press(move || {
                                store.remove_queued(session.id, id);
                            })
                            .into_element(),
                    ),
            )
            .into_element()
    })
}
