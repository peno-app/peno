//! Queued follow-up panel shown between the permission bar and input card.

use super::*;
use crate::agent::provider::ProviderKind;
use crate::state::SendOutcome;
use crate::ui::controls::{EDIT_ICON, REMOVE_ICON};
use nsh_core::keymap::{OverFocused, When};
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
    read_only: Memo<bool>,
) -> impl IntoElement {
    let expanded = signal(false);
    let paused = move || session.queue_paused.get();
    let status = move || session.meta.get().status;
    let queue = session.queue;
    let visible = computed(move || {
        let items = queue.get();
        if expanded.get() {
            items
        } else {
            items.into_iter().take(3).collect::<Vec<_>>()
        }
    });
    let total = move || queue.with(Vec::len);
    on_key_with(
        "mod+shift+enter",
        KeyOptions {
            when: When::Always,
            for_focus: true,
            over_focused: OverFocused::Always,
            ..Default::default()
        },
        move |_| {
            if !session.draft.with(ComposerDraft::is_empty)
                || session.meta.with(|meta| meta.status == SessionStatus::Idle)
                || !session.can_steer.get_untracked()
            {
                return;
            }
            let Some(id) = queue.with(|items| items.first().map(|item| item.id)) else {
                return;
            };
            spawn(async move {
                let outcome = store.promote_queued(session.id, id).await;
                notice.try_set(outcome_notice(&outcome));
            });
        },
    );
    view()
        .test_id("composer-queue")
        .w_full()
        .rounded_xl()
        .border_curve(BorderCurve::Continuous)
        .bg(move || theme().muted)
        .px_4()
        .py_2()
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
                    view()
                        .test_id("composer-queued")
                        .role(AccessibilityRole::Status)
                        .accessibility_live_region(|| LiveRegion::Polite)
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .min_w(px(0.0))
                        .child(control_icon(CLOCK_ICON, 17.0))
                        .child(
                            text(move || {
                                if chinese() {
                                    format!("排队中 ({})", total())
                                } else {
                                    format!("Queued ({})", total())
                                }
                            })
                            .flex_none()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().muted_foreground),
                        )
                        .child(
                            text(move || {
                                if paused() {
                                    tr("Queue paused after stopping", "停止后已暂停")
                                } else if status() != SessionStatus::Idle {
                                    tr("After this turn", "当前回合结束后依次发送")
                                } else {
                                    tr("Ready to send", "等待发送")
                                }
                            })
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground.opacity(0.8)),
                        ),
                )
                .child(when(
                    move || total() > 3,
                    move || {
                        Button::new(move || {
                            if expanded.get() {
                                tr("Show fewer", "收起").to_owned()
                            } else if chinese() {
                                format!("展开全部 {} 条", total())
                            } else {
                                format!("Show all {} queued", total())
                            }
                        })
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
                        .disabled(move || read_only.get())
                        .on_press(move || {
                            store.resume_queue(session.id);
                        })
                        .into_element(),
                )
        }))
        .child(
            scroll()
                .test_id("composer-queue-scroll")
                .w_full()
                .max_h(px(196.0))
                .child(each(
                    visible,
                    |item: &QueuedPromptSnapshot| item.id,
                    move |item, index| queue_row(store, session, item, index, notice, read_only),
                )),
        )
}

fn queue_row(
    store: Store,
    session: SessionModel,
    item: ReadSignal<QueuedPromptSnapshot>,
    index: ReadSignal<usize>,
    notice: Signal<Option<String>>,
    read_only: Memo<bool>,
) -> AnyElement {
    let id = item.get_untracked().id;
    let expanded = signal(false);
    dynamic(move || {
        let current = item.get();
        let index = index.get();
        let meta = session.meta.get();
        let status = meta.status;
        let provider = meta.provider;
        let can_steer = session.can_steer.get();
        let paused = session.queue_paused.get();
        let steering = session.steering_id.get() == Some(current.id);
        let expanded_now = expanded.get();
        let body_text = current.text.trim().to_owned();
        let has_text = !body_text.is_empty();
        let is_long = body_text.chars().count() > 96 || body_text.lines().count() > 2;
        let body_max_height = if is_long && !expanded_now {
            34.0
        } else {
            100000.0
        };
        let attachment_count = current.attachments.len();
        let attachment_names = current
            .attachments
            .iter()
            .map(|attachment| attachment.name.as_str())
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        let attachment_label = if chinese() {
            if attachment_names.is_empty() {
                format!("{attachment_count} 个附件")
            } else {
                format!("{attachment_count} 个附件 · {attachment_names}")
            }
        } else if attachment_count == 1 {
            if attachment_names.is_empty() {
                "1 attachment".to_owned()
            } else {
                format!("1 attachment · {attachment_names}")
            }
        } else if attachment_names.is_empty() {
            format!("{attachment_count} attachments")
        } else {
            format!("{attachment_count} attachments · {attachment_names}")
        };
        let row_notice = notice;
        let edit_id = format!("composer-queue-edit-{index}");
        let remove_id = format!("composer-queue-remove-{index}");
        let steer_label = if provider == ProviderKind::Claude {
            ("Interrupt & steer", "中断并插入")
        } else {
            ("Steer now", "立即插入")
        };
        let steer_hint_owned = if provider == ProviderKind::Claude {
            tr(
                "Interrupts the current reply and starts a new turn with this message.",
                "中断当前回复，并用这条消息开始新一轮。",
            )
            .to_owned()
        } else {
            tr(
                "Injects this message into the running turn.",
                "把这条消息插入当前回合。",
            )
            .to_owned()
        };
        view()
            .test_id(&format!("composer-queue-item-{index}"))
            .group()
            .w_full()
            .flex_row()
            .items_start()
            .gap(px(8.0))
            .rounded(px(8.0))
            .px(px(4.0))
            .py(px(3.0))
            .hover(|s| s.bg(move || theme().foreground.opacity(0.04)))
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_col()
                    .gap(px(2.0))
                    .child(when(
                        move || has_text,
                        move || {
                            let body = body_text.clone();
                            view()
                                .w_full()
                                .flex_col()
                                .gap(px(1.0))
                                .child(
                                    text(move || body.clone())
                                        .w_full()
                                        .max_h(px(body_max_height))
                                        .overflow_hidden()
                                        .select_text()
                                        .text_size(px(12.0))
                                        .line_height(px(17.0))
                                        .text_color(move || theme().foreground),
                                )
                                .child(when(
                                    move || is_long,
                                    move || {
                                        Button::new(move || {
                                            if expanded.get() {
                                                tr("Show less", "收起").to_owned()
                                            } else {
                                                tr("Show more", "显示全部").to_owned()
                                            }
                                        })
                                        .size(ControlSize::Xs)
                                        .tone(ButtonTone::Ghost)
                                        .test_id(format!("composer-queue-expand-{index}"))
                                        .on_press(move || expanded.update(|value| *value = !*value))
                                        .into_element()
                                    },
                                ))
                        },
                    ))
                    .child(when(
                        move || attachment_count > 0,
                        move || {
                            let label = attachment_label.clone();
                            view()
                                .w_full()
                                .min_w(px(0.0))
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .text_color(move || theme().muted_foreground)
                                .child(control_icon(PAPERCLIP_ICON, 11.0))
                                .child(
                                    view().flex_1().min_w(px(0.0)).child(
                                        text(move || label.clone())
                                            .w_full()
                                            .text_size(px(10.5))
                                            .truncate(),
                                    ),
                                )
                        },
                    )),
            )
            .child(
                view()
                    .flex_none()
                    .flex_row()
                    .items_center()
                    .gap(px(2.0))
                    .pt(px(1.0))
                    .style_when(read_only, |s| s.hidden())
                    .child(when(
                        move || status == SessionStatus::Idle,
                        move || {
                            let store = store;
                            view()
                                .flex_none()
                                .tooltip(
                                    tooltip()
                                        .placement(Placement::Top)
                                        .offset(Points(6.0))
                                        .child(tooltip_bubble(|| {
                                            tr(
                                                "Send this queued message now",
                                                "立即发送这条排队消息",
                                            )
                                            .to_owned()
                                        })),
                                )
                                .child(
                                    Button::tr("Send now", "立即发送")
                                        .size(ControlSize::Xs)
                                        .tone(ButtonTone::Ghost)
                                        .test_id(format!("composer-queue-steer-{index}"))
                                        .on_press(move || {
                                            spawn(async move {
                                                let outcome =
                                                    store.promote_queued(session.id, id).await;
                                                row_notice.set(outcome_notice(&outcome));
                                            });
                                        })
                                        .into_element(),
                                )
                                .into_element()
                        },
                    ))
                    .child(when(
                        move || status != SessionStatus::Idle && (can_steer || steering),
                        move || {
                            if steering {
                                view()
                                    .flex_none()
                                    .child(
                                        Button::tr("Steering…", "插入中…")
                                            .size(ControlSize::Xs)
                                            .tone(ButtonTone::Ghost)
                                            .disabled(|| true)
                                            .test_id(format!("composer-queue-steer-{index}"))
                                            .into_element(),
                                    )
                                    .into_element()
                            } else {
                                let store = store;
                                let steer_label_en = steer_label.0;
                                let steer_label_zh = steer_label.1;
                                let hint = steer_hint_owned.clone();
                                view()
                                    .flex_none()
                                    .tooltip(
                                        tooltip()
                                            .placement(Placement::Top)
                                            .offset(Points(6.0))
                                            .child(tooltip_bubble(move || hint.clone())),
                                    )
                                    .child(
                                        Button::tr(steer_label_en, steer_label_zh)
                                            .size(ControlSize::Xs)
                                            .tone(ButtonTone::Ghost)
                                            .disabled(move || paused)
                                            .test_id(format!("composer-queue-steer-{index}"))
                                            .on_press(move || {
                                                spawn(async move {
                                                    let outcome =
                                                        store.promote_queued(session.id, id).await;
                                                    row_notice.set(outcome_notice(&outcome));
                                                });
                                            })
                                            .into_element(),
                                    )
                                    .into_element()
                            }
                        },
                    ))
                    .child(
                        view()
                            .flex_none()
                            .flex_row()
                            .items_center()
                            .gap(px(2.0))
                            .opacity(0.55)
                            .style_when(move || steering, |s| s.hidden())
                            .group_hover(|s| s.opacity(1.0))
                            .group_focus_within(|s| s.opacity(1.0))
                            .transition_opacity()
                            .duration(move || if reduce_motion() { 0.0_f32 } else { 150.0_f32 })
                            .child(queue_icon_action(
                                edit_id,
                                "Edit in composer",
                                "在输入框中编辑",
                                EDIT_ICON,
                                move || {
                                    spawn(async move {
                                        let Some(queued) =
                                            store.withdraw_queued(session.id, id).await
                                        else {
                                            return;
                                        };
                                        let draft_sig = session.draft;
                                        let mut caret = 0u32;
                                        draft_sig.update(|draft| {
                                            if draft.is_empty() {
                                                *draft = queued;
                                            } else {
                                                if !queued.text.trim().is_empty() {
                                                    if !draft.text.is_empty()
                                                        && !draft.text.ends_with('\n')
                                                    {
                                                        draft.text.push_str("\n\n");
                                                    } else if !draft.text.is_empty() {
                                                        draft.text.push('\n');
                                                    }
                                                    draft.text.push_str(&queued.text);
                                                }
                                                let room = draft_model::MAX_ATTACHMENTS
                                                    .saturating_sub(draft.attachments.len());
                                                draft.attachments.extend(
                                                    queued.attachments.into_iter().take(room),
                                                );
                                            }
                                            caret = draft.text.encode_utf16().count() as u32;
                                            draft.caret = caret;
                                        });
                                        store.request_composer_focus(caret);
                                        row_notice.set(None);
                                    });
                                },
                            ))
                            .child(queue_icon_action(
                                remove_id,
                                "Remove from queue",
                                "从队列中移除",
                                REMOVE_ICON,
                                move || {
                                    row_notice.set(None);
                                    store.remove_queued(session.id, id);
                                },
                            )),
                    ),
            )
            .into_element()
    })
}

fn queue_icon_action(
    test_id: String,
    label_en: &'static str,
    label_zh: &'static str,
    icon_markup: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .flex_none()
        .tooltip(
            tooltip()
                .placement(Placement::Top)
                .offset(Points(6.0))
                .child(tooltip_bubble(move || tr(label_en, label_zh).to_owned())),
        )
        .child(
            IconButton::new(
                test_id,
                move || tr(label_en, label_zh).to_owned(),
                control_icon(icon_markup, 13.0),
            )
            .size(ControlSize::Xs)
            .tone(IconButtonTone::Default)
            .on_press(on_press)
            .into_element(),
        )
}
