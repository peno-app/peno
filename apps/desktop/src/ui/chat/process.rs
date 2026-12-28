//! Process rows: consecutive thinking/tool steps grouped behind one disclosure.

use std::time::Instant;

use super::thinking::{thinking_body, thinking_label, thinking_view};
use super::tools::{tool_expanded_content, tool_kind_icon, tool_row_label, tool_view};
use super::*;
use crate::i18n::process_labels;
use crate::ui::theme as ui_theme;
use peno_chat_presentation::{
    PREVIEW_STEPS, ProcessStats, ProcessStep, effective_open, group_live, message_preview,
    row_spans,
};

/// A run of adjacent thinking/tool steps. The first member owns the reader's
/// explicit fold choice so it survives virtual-list row recycling and session switches.
#[derive(Clone)]
pub(super) struct ProcessGroup {
    /// Stable key of the first member (globally unique across history and live slots).
    pub key: u64,
    pub members: Vec<ItemSlot>,
    /// Turn-level live tail marker: drives header activity and preview, not body fold.
    pub live: bool,
}

/// One rendered timeline row: a plain item or a grouped process run.
#[derive(Clone)]
pub(super) enum TimelineRow {
    Item {
        slot: ItemSlot,
        /// The last assistant prose of its turn, which owns the reply copy action.
        final_answer: bool,
        /// Completed-turn usage shown in the final answer's footer row.
        turn_result: Option<ItemSlot>,
    },
    Process(ProcessGroup),
}

impl PartialEq for TimelineRow {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                TimelineRow::Item {
                    slot: a,
                    final_answer: fa,
                    turn_result: ra,
                },
                TimelineRow::Item {
                    slot: b,
                    final_answer: fb,
                    turn_result: rb,
                },
            ) => a.key == b.key && fa == fb && ra.map(|slot| slot.key) == rb.map(|slot| slot.key),
            (TimelineRow::Process(a), TimelineRow::Process(b)) => {
                a.key == b.key
                    && a.live == b.live
                    && a.members.len() == b.members.len()
                    && a.members
                        .iter()
                        .zip(&b.members)
                        .all(|(left, right)| left.key == right.key)
            }
            _ => false,
        }
    }
}

impl TimelineRow {
    pub(super) fn first_slot(&self) -> ItemSlot {
        match self {
            Self::Item { slot, .. } => *slot,
            Self::Process(group) => group.members[0],
        }
    }

    pub(super) fn is_user(&self) -> bool {
        self.first_slot()
            .data
            .with_untracked(|data| matches!(data, ItemData::User { .. }))
    }

    pub(super) fn is_response(&self) -> bool {
        self.first_slot().data.with_untracked(|data| {
            matches!(
                data,
                ItemData::Assistant { .. } | ItemData::Tool(_) | ItemData::Thinking { .. }
            )
        })
    }

    pub(super) fn is_process(&self) -> bool {
        match self {
            TimelineRow::Item { slot, .. } => slot_is_process(*slot),
            TimelineRow::Process(_) => true,
        }
    }
}

fn slot_is_process(slot: ItemSlot) -> bool {
    slot.data
        .with_untracked(|data| matches!(data, ItemData::Thinking { .. } | ItemData::Tool(_)))
}

/// Consecutive thinking/tool items share one process row shell from the first
/// item so adding a second step never swaps a bare row into a group card.
/// Runs end at user/assistant prose, notices and turn results.
pub(super) fn project_rows(items: &[ItemSlot], trailing_settled: bool) -> Vec<TimelineRow> {
    let mut rows: Vec<TimelineRow> = row_spans(items.iter().copied().map(slot_is_process))
        .into_iter()
        .map(|(start, end)| {
            if slot_is_process(items[start]) {
                let members = items[start..end].to_vec();
                TimelineRow::Process(ProcessGroup {
                    key: members[0].key,
                    members,
                    live: false,
                })
            } else {
                TimelineRow::Item {
                    slot: items[start],
                    final_answer: false,
                    turn_result: None,
                }
            }
        })
        .collect();
    if let Some(TimelineRow::Process(group)) = rows.last_mut() {
        group.live = group_live(!trailing_settled, true);
    }
    mark_final_answers(&mut rows, trailing_settled);
    absorb_turn_results(&mut rows);
    rows
}

/// A completed turn's usage belongs to the reply footer; error and note rows
/// stay standalone so a failure message keeps its own line.
fn absorb_turn_results(rows: &mut Vec<TimelineRow>) {
    let mut index = 1;
    while index < rows.len() {
        let turn_slot = match &rows[index] {
            TimelineRow::Item { slot, .. } if absorbable_turn_result(*slot) => Some(*slot),
            _ => None,
        };
        let Some(turn_slot) = turn_slot else {
            index += 1;
            continue;
        };
        let attached = match &mut rows[index - 1] {
            TimelineRow::Item {
                final_answer: true,
                turn_result,
                ..
            } if turn_result.is_none() => {
                *turn_result = Some(turn_slot);
                true
            }
            _ => false,
        };
        if attached {
            rows.remove(index);
        } else {
            index += 1;
        }
    }
}

fn absorbable_turn_result(slot: ItemSlot) -> bool {
    slot.data.with_untracked(|data| match data {
        ItemData::TurnResult(summary) => {
            !summary.is_error
                && summary
                    .note
                    .as_deref()
                    .is_none_or(|note| note.trim().is_empty())
        }
        _ => false,
    })
}

fn slot_is_role(slot: ItemSlot, role: fn(&ItemData) -> bool) -> bool {
    slot.data.with_untracked(role)
}

/// One reply action holder per turn, matching Orca/Cindy: only the last
/// assistant prose before the next user message offers Copy. Commentary
/// between tool steps stays clean.
fn mark_final_answers(rows: &mut [TimelineRow], trailing_settled: bool) {
    let mut pending: Option<usize> = None;
    for index in 0..rows.len() {
        let (is_user, is_assistant) = match &rows[index] {
            TimelineRow::Item { slot, .. } => (
                slot_is_role(*slot, |data| matches!(data, ItemData::User { .. })),
                slot_is_role(*slot, |data| matches!(data, ItemData::Assistant { .. })),
            ),
            TimelineRow::Process(_) => (false, false),
        };
        if is_user && let Some(last) = pending.take() {
            mark_final_answer(&mut rows[last]);
        }
        if is_assistant {
            // A later assistant row in the same turn takes ownership.
            pending = Some(index);
        }
    }
    // The still-running trailing turn has no final answer yet; earlier turns
    // were flushed by their following user message.
    if trailing_settled && let Some(last) = pending {
        mark_final_answer(&mut rows[last]);
    }
}

fn mark_final_answer(row: &mut TimelineRow) {
    if let TimelineRow::Item { final_answer, .. } = row {
        *final_answer = true;
    }
}

// A streaming text delta does not change this memo or rescan the group.
fn slot_process_step(slot: ItemSlot) -> Option<ProcessStep> {
    slot.data.with(|data| match data {
        ItemData::Thinking { streaming, .. } => Some(ProcessStep::Thinking {
            streaming: *streaming,
        }),
        ItemData::Tool(tool) => Some(ProcessStep::tool(&tool.name, tool.status.into(), || {
            tool_row_label(&tool.name, &tool.input, tool.status)
        })),
        _ => None,
    })
}

fn group_title(stats: &ProcessStats) -> String {
    process_labels().group_title(stats)
}

fn group_detail(stats: &ProcessStats, elapsed: Option<u64>) -> String {
    process_labels().group_detail(stats, elapsed)
}

fn process_member_view(slot: ItemSlot, store: Store) -> impl IntoElement {
    let kind = slot.data.with_untracked(|data| match data {
        ItemData::Thinking { .. } => 1,
        ItemData::Tool(_) => 2,
        _ => 0,
    });
    if kind == 1 {
        thinking_view(slot).into_element()
    } else if kind == 2 {
        tool_view(slot, store).into_element()
    } else {
        view().into_element()
    }
}

/// Read-only one-line summary shown in the live preview: thought text or tool
/// action label. Never mounts a member's inner disclosure.
fn preview_summary_row(slot: ItemSlot) -> impl IntoElement {
    // Item kind is stable; only the text below needs to follow streaming deltas.
    let icon = slot.data.with_untracked(|item| match item {
        ItemData::Tool(tool) => view()
            .text_color(move || theme().muted_foreground)
            .child(stroke_icon(tool_kind_icon(&tool.name), 14.0))
            .into_element(),
        _ => view()
            .size(px(5.0))
            .rounded_full()
            .bg(move || theme().muted_foreground.opacity(0.75))
            .into_element(),
    });
    view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .py(px(3.0))
        .child(
            view()
                .flex_none()
                .w(px(20.0))
                .h(px(18.0))
                .flex_row()
                .items_center()
                .justify_center()
                .child(icon),
        )
        .child(
            text(move || {
                slot.data.with(|item| match item {
                    ItemData::Thinking {
                        text,
                        streaming,
                        duration_ms,
                        ..
                    } => message_preview(text)
                        .unwrap_or_else(|| process_labels().thinking(*streaming, *duration_ms)),
                    ItemData::Tool(tool) => tool_row_label(&tool.name, &tool.input, tool.status),
                    _ => String::new(),
                })
            })
            .flex_1()
            .min_w(px(0.0))
            .truncate()
            .text_size(px(12.0))
            .text_color(move || theme().muted_foreground),
        )
}

pub(super) fn process_view(group: ProcessGroup, store: Store) -> impl IntoElement {
    let ProcessGroup { key, members, live } = group;
    let single = if members.len() == 1 {
        Some(members[0])
    } else {
        None
    };
    let fold = members[0].fold;
    let start = members.iter().filter_map(|slot| slot.started_at).min();
    let timed_members = members.clone();
    let member_steps: Vec<_> = members
        .iter()
        .map(|slot| {
            let slot = *slot;
            computed(move || slot_process_step(slot))
        })
        .collect();
    let stats = computed(move || {
        let mut stats = ProcessStats::default();
        let labels = process_labels();
        for step in member_steps.iter().filter_map(|step| step.get()) {
            stats.record(step, labels);
        }
        stats
    });
    let awaiting = computed(move || stats.get().awaiting > 0);
    let display_stats = computed(move || {
        let mut snapshot = stats.get();
        if live {
            snapshot.active = true;
        }
        snapshot
    });
    // Group body opens only on reader choice or pending approval, never from
    // momentary item activity. A lone step keeps its own details disclosure so
    // it still opens in one click.
    let open = computed(move || match single {
        Some(slot) => slot.open.get(),
        None => effective_open(fold.get(), awaiting.get()),
    });
    let clock = store.clock_signal();
    let elapsed = computed(move || {
        let start = start?;
        let end = if display_stats.with(|stats| stats.active) {
            // Subscribes only while live, so settled headers never wake on the clock tick.
            clock.get();
            Instant::now()
        } else {
            timed_members
                .iter()
                .filter_map(|slot| slot.finished_at.get())
                .max()?
        };
        Some(end.saturating_duration_since(start))
    });
    let title = computed(move || match single {
        Some(slot) => slot.data.with(|item| match item {
            ItemData::Thinking { .. } => thinking_label(slot.data),
            ItemData::Tool(tool) => tool_row_label(&tool.name, &tool.input, tool.status),
            _ => String::new(),
        }),
        None => group_title(&display_stats.get()),
    });
    let detail = computed(move || {
        if single.is_some() {
            String::new()
        } else {
            // Elapsed time has its own trailing column.
            group_detail(&display_stats.get(), None)
        }
    });
    let accessible = computed(move || {
        let title = title.get();
        let detail = detail.get();
        if detail.is_empty() {
            title
        } else {
            format!("{title} — {detail}")
        }
    });
    let spin = motion();
    effect(move || {
        let snapshot = display_stats.get();
        if snapshot.active && snapshot.awaiting == 0 && !reduce_motion() {
            spin.play(MotionPreset::Spin);
        } else {
            spin.reset();
        }
    });
    let test_id = format!("process-group-{key}");
    // A single step shares the group button. Keep its step selector on the
    // title so both selectors resolve to the same disclosure, never two toggles.
    let mut title_text = text(move || title.get());
    if let Some(slot) = single {
        let kind = slot.data.with_untracked(|item| match item {
            ItemData::Thinking { .. } => "thinking",
            _ => "tool",
        });
        title_text = title_text.test_id(&format!("{kind}-step-{key}"));
    }
    let has_preview = single.is_none();
    let preview_slots = members[members.len().saturating_sub(PREVIEW_STEPS)..].to_vec();
    let preview = when(
        move || has_preview && live && !open.get(),
        move || {
            let slots = preview_slots.clone();
            view()
                .w_full()
                .test_id("process-preview")
                .pl(px(BODY_INSET))
                .py_1()
                .child(
                    view()
                        .w_full()
                        .flex_col()
                        .children(slots.into_iter().map(preview_summary_row)),
                )
        },
    );
    let content_members = members;
    let content = dynamic(move || {
        if let Some(slot) = single {
            return if slot
                .data
                .with_untracked(|data| matches!(data, ItemData::Thinking { .. }))
            {
                thinking_body(slot).into_element()
            } else {
                tool_expanded_content(slot, store).into_element()
            };
        }
        view()
            .w_full()
            .gap_1()
            .flex_col()
            .children(
                content_members
                    .iter()
                    .copied()
                    .map(|slot| process_member_view(slot, store)),
            )
            .into_element()
    });
    view().w_full().child(
        view()
            .w_full()
            .flex_col()
            .child(
                collapsible()
                    .open(open)
                    .reveal(move || !reduce_motion())
                    .content(content)
                    .child(
                        view()
                            .w_full()
                            .flex_col()
                            .child(
                                RowButton::new(move || accessible.get())
                                    .test_id(test_id)
                                    .size(ControlSize::Md)
                                    .expanded(move || open.get())
                                    .on_press(move || {
                                        if let Some(slot) = single {
                                            slot.open.update(|v| *v = !*v);
                                        } else {
                                            if awaiting.get_untracked() {
                                                return;
                                            }
                                            let next = !open.get_untracked();
                                            fold.set(Some(next));
                                        }
                                    })
                                    .child(
                                        view()
                                            .flex_none()
                                            .ml(px(-4.0))
                                            .size(px(24.0))
                                            .mr_6()
                                            .rounded_full()
                                            .bg(move || theme().background)
                                            .flex_row()
                                            .items_center()
                                            .justify_center()
                                            .child(dynamic(move || {
                                                let snapshot = display_stats.get();
                                                if snapshot.active {
                                                    if snapshot.awaiting > 0 {
                                                        view()
                                                            .text_color(move || {
                                                                ui_theme::warning_color()
                                                            })
                                                            .child(stroke_icon(
                                                                CIRCLE_ALERT_ICON,
                                                                17.0,
                                                            ))
                                                            .into_element()
                                                    } else {
                                                        view()
                                                            .bind_motion(&spin)
                                                            .text_color(crate::ui::theme::brand_accent())
                                                            .child(stroke_icon(ui_theme::signal_icon(), 20.0))
                                                            .into_element()
                                                    }
                                                } else if snapshot.failed > 0 {
                                                    view()
                                                        .text_color(move || theme().destructive)
                                                        .child(stroke_icon(CIRCLE_X_ICON, 17.0))
                                                        .into_element()
                                                } else if snapshot.interrupted > 0 {
                                                    view()
                                                        .text_color(move || {
                                                            theme().muted_foreground
                                                        })
                                                        .child(stroke_icon(CIRCLE_SLASH_ICON, 17.0))
                                                        .into_element()
                                                } else {
                                                    view()
                                                        .text_color(move || theme().muted_foreground)
                                                        .child(stroke_icon(ui_theme::signal_icon(), 20.0))
                                                        .into_element()
                                                }
                                            })),
                                    )
                                    .child(
                                        title_text
                                            .flex_shrink(if single.is_some() { 1.0 } else { 0.0 })
                                            .min_w(px(0.0))
                                            .truncate()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(move || {
                                                let snapshot = display_stats.get();
                                                if snapshot.failed > 0 || snapshot.awaiting > 0 {
                                                    theme().destructive
                                                } else {
                                                    theme().foreground
                                                }
                                            }),
                                    )
                                    .child(
                                        text(move || detail.get())
                                            .flex_shrink(1.0)
                                            .min_w(px(0.0))
                                            .truncate()
                                            .text_sm()
                                            .text_color(move || {
                                                let snapshot = display_stats.get();
                                                if snapshot.failed > 0 || snapshot.awaiting > 0 {
                                                    theme().destructive
                                                } else {
                                                    theme().muted_foreground
                                                }
                                            }),
                                    )
                                    .child(disclosure_chevron(open))
                                    .child(view().flex_1())
                                    .child(text(move || elapsed.get().map(|d| format!("{:.1} s", d.as_secs_f32())).unwrap_or_default())
                                        .text_size(px(13.0)).tabular_nums().text_color(move || theme().muted_foreground))
                                    .into_element(),
                            )
                            .child(preview),
                    ),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::{
        ProcessGroup, ProcessStats, TimelineRow, effective_open, group_detail, group_title,
        project_rows, row_spans,
    };
    use crate::state::{ItemData, ItemSlot};
    use nsh_core::prelude::*;
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;
    use std::sync::{Mutex, OnceLock};

    static SHAPE_RESULTS: OnceLock<Mutex<Vec<bool>>> = OnceLock::new();

    fn thinking_slot(key: u64, streaming: bool) -> ItemSlot {
        ItemSlot {
            key,
            id: key,
            data: signal(ItemData::Thinking {
                text: format!("thought {key}"),
                streaming,
                started_at: None,
                duration_ms: None,
            }),
            open: signal(false),
            fold: signal(None),
            started_at: None,
            finished_at: signal(None),
            created_at_ms: None,
        }
    }

    #[component]
    fn ShapeFixture() -> impl IntoElement {
        let items = vec![thinking_slot(10, true)];
        let live_rows = project_rows(&items, false);
        let settled_rows = project_rows(&items, true);
        SHAPE_RESULTS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .unwrap()
            .push(matches!(
                &live_rows[..],
                [TimelineRow::Process(ProcessGroup { live: true, members, .. })]
                    if members.len() == 1
            ));
        SHAPE_RESULTS.get().unwrap().lock().unwrap().push(matches!(
            &settled_rows[..],
            [TimelineRow::Process(ProcessGroup { live: false, members, .. })]
                if members.len() == 1
        ));
        view()
    }

    #[test]
    fn process_runs_use_one_group_row_shape_from_the_first_item() {
        let mut app = Headless::start(EngineConfig::new(
            nsh_testing::windowed_root::<ShapeFixture>(),
        ))
        .unwrap();
        app.settle();
        let results = SHAPE_RESULTS.get().unwrap().lock().unwrap().clone();
        assert_eq!(
            results,
            vec![true, true],
            "project_rows shape flags: {results:?}"
        );
    }

    #[test]
    fn row_spans_merge_only_consecutive_process_steps() {
        assert_eq!(
            row_spans([true, true, true, false, true, false, true, true]),
            vec![(0, 3), (3, 4), (4, 5), (5, 6), (6, 8)]
        );
        assert_eq!(row_spans([true]), vec![(0, 1)]);
        assert_eq!(row_spans([false, false]), vec![(0, 1), (1, 2)]);
        assert!(row_spans([]).is_empty());
    }

    #[test]
    fn group_summary_surfaces_failures_duration_and_counts() {
        let stats = ProcessStats {
            steps: 4,
            failed: 1,
            first_failure: Some("Failed to run pnpm build".to_owned()),
            read: 2,
            run: 1,
            ..Default::default()
        };
        let detail = group_detail(&stats, Some(12));
        assert!(detail.contains("1 failed"), "{detail}");
        assert!(detail.contains("Failed to run pnpm build"), "{detail}");
        assert!(detail.contains("12s"), "{detail}");
        assert!(detail.contains("2 reads"), "{detail}");
        assert!(detail.contains("1 run"), "{detail}");
        assert_eq!(group_title(&stats), "Processed 4 steps");
    }

    #[test]
    fn group_summary_prioritizes_approval_and_live_action() {
        let awaiting = ProcessStats {
            steps: 3,
            active: true,
            awaiting: 1,
            current_action: Some("Needs approval to run ls".to_owned()),
            ..Default::default()
        };
        assert_eq!(group_title(&awaiting), "Awaiting approval · 3 steps");
        let detail = group_detail(&awaiting, Some(5));
        assert!(detail.starts_with("Needs approval to run ls"), "{detail}");
        assert!(detail.ends_with("5s"), "{detail}");
    }

    #[test]
    fn group_open_follows_reader_choice_and_never_hides_approval() {
        assert!(!effective_open(None, false));
        assert!(effective_open(Some(true), false));
        assert!(!effective_open(Some(false), false));
        assert!(effective_open(Some(false), true));
    }

    #[test]
    fn live_group_keeps_an_earlier_failure_visible() {
        let stats = ProcessStats {
            steps: 3,
            active: true,
            failed: 1,
            first_failure: Some("Failed to run pnpm build".to_owned()),
            current_action: Some("Running pnpm test".to_owned()),
            ..Default::default()
        };
        let detail = group_detail(&stats, Some(4));
        assert!(
            detail.starts_with("1 failed: Failed to run pnpm build"),
            "{detail}"
        );
        assert!(detail.contains("Running pnpm test"), "{detail}");
        assert!(detail.ends_with("4s"), "{detail}");
    }
}
