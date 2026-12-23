//! Process rows: consecutive thinking/tool steps grouped behind one disclosure.

use std::time::Instant;

use super::thinking::thinking_view;
use super::tools::{ToolAction, tool_action, tool_row_label, tool_view};
use super::*;

/// How many recent steps stay visible under a collapsed, still-running group.
const PREVIEW_STEPS: usize = 2;

/// A run of adjacent thinking/tool steps. The first member owns the reader's
/// explicit fold choice so it survives virtual-list row recycling and session switches.
#[derive(Clone)]
pub(super) struct ProcessGroup {
    /// Stable key of the first member (globally unique across history and live slots).
    pub key: u64,
    pub members: Vec<ItemSlot>,
}

/// One rendered timeline row: a plain item or a grouped process run.
#[derive(Clone)]
pub(super) enum TimelineRow {
    Item {
        slot: ItemSlot,
        /// The last assistant prose of its turn, which owns the reply copy action.
        final_answer: bool,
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
                },
                TimelineRow::Item {
                    slot: b,
                    final_answer: fb,
                },
            ) => a.key == b.key && fa == fb,
            (TimelineRow::Process(a), TimelineRow::Process(b)) => {
                a.key == b.key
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
    pub(super) fn is_process(&self) -> bool {
        match self {
            TimelineRow::Item { slot, .. } => slot_is_process(*slot),
            TimelineRow::Process(_) => true,
        }
    }
}

fn slot_is_process(slot: ItemSlot) -> bool {
    slot.data.with_untracked(|data| {
        matches!(data, ItemData::Thinking { .. } | ItemData::Tool(_))
    })
}

/// Group consecutive thinking/tool items; single steps stay as plain rows.
/// Runs end at user/assistant prose, notices and turn results.
pub(super) fn project_rows(items: &[ItemSlot], trailing_settled: bool) -> Vec<TimelineRow> {
    let process: Vec<bool> = items
        .iter()
        .map(|slot| slot_is_process(*slot))
        .collect();
    let mut rows: Vec<TimelineRow> = row_spans(&process)
        .into_iter()
        .map(|(start, end)| {
            if end - start > 1 {
                let members = items[start..end].to_vec();
                TimelineRow::Process(ProcessGroup {
                    key: members[0].key,
                    members,
                })
            } else {
                TimelineRow::Item {
                    slot: items[start],
                    final_answer: false,
                }
            }
        })
        .collect();
    mark_final_answers(&mut rows, trailing_settled);
    rows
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
        if is_user
            && let Some(last) = pending.take() {
                mark_final_answer(&mut rows[last]);
            }
        if is_assistant {
            // A later assistant row in the same turn takes ownership.
            pending = Some(index);
        }
    }
    // The still-running trailing turn has no final answer yet; earlier turns
    // were flushed by their following user message.
    if trailing_settled
        && let Some(last) = pending {
            mark_final_answer(&mut rows[last]);
        }
}

fn mark_final_answer(row: &mut TimelineRow) {
    if let TimelineRow::Item { final_answer, .. } = row {
        *final_answer = true;
    }
}

/// Half-open ranges over the rows: contiguous process steps merge, everything else is one row.
fn row_spans(process: &[bool]) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut index = 0;
    while index < process.len() {
        let start = index;
        if process[index] {
            index += 1;
            while index < process.len() && process[index] {
                index += 1;
            }
        } else {
            index += 1;
        }
        spans.push((start, index));
    }
    spans
}

/// Aggregated view of one process group, recomputed only when a member changes.
#[derive(Default, Clone, PartialEq)]
struct ProcessStats {
    steps: usize,
    active: bool,
    awaiting: usize,
    failed: usize,
    first_failure: Option<String>,
    interrupted: usize,
    first_interrupted: Option<String>,
    current_action: Option<String>,
    read: usize,
    write: usize,
    edit: usize,
    run: usize,
    search: usize,
    fetch: usize,
    delegate: usize,
    other: usize,
    start: Option<Instant>,
    end: Option<Instant>,
}

/// The part of a step's data the process summary depends on. Text deltas
/// update `ItemData` without changing this value, so the summary does not
/// rescan the whole group while a thinking block streams.
#[derive(Clone, PartialEq)]
enum ProcessStep {
    Other,
    Thinking { streaming: bool },
    Tool {
        action: ToolAction,
        status: ToolStatus,
        label: String,
    },
}

fn slot_process_step(slot: ItemSlot) -> ProcessStep {
    slot.data.with(|data| match data {
        ItemData::Thinking { streaming, .. } => ProcessStep::Thinking {
            streaming: *streaming,
        },
        ItemData::Tool(tool) => {
            let action = tool_action(&tool.name);
            let status = tool.status;
            let label = match status {
                ToolStatus::Running
                | ToolStatus::AwaitingPermission
                | ToolStatus::Failed
                | ToolStatus::Interrupted => tool_row_label(&tool.name, &tool.input, status),
                ToolStatus::Done | ToolStatus::Denied => String::new(),
            };
            ProcessStep::Tool {
                action,
                status,
                label,
            }
        }
        _ => ProcessStep::Other,
    })
}

fn collect_stats(members: &[ItemSlot], steps: &[ProcessStep]) -> ProcessStats {
    let mut stats = ProcessStats {
        steps: members.len(),
        ..Default::default()
    };
    for step in steps {
        match step {
            ProcessStep::Thinking { streaming: true } => {
                stats.active = true;
                stats.current_action = Some(tr("Thinking…", "正在思考…"));
            }
            ProcessStep::Tool {
                action,
                status,
                label,
            } => {
                match action {
                    ToolAction::Read => stats.read += 1,
                    ToolAction::Write => stats.write += 1,
                    ToolAction::Edit => stats.edit += 1,
                    ToolAction::Run => stats.run += 1,
                    ToolAction::Search => stats.search += 1,
                    ToolAction::Fetch => stats.fetch += 1,
                    ToolAction::Delegate => stats.delegate += 1,
                    ToolAction::Other => stats.other += 1,
                }
                match status {
                    ToolStatus::Running => {
                        stats.active = true;
                        stats.current_action = Some(label.clone());
                    }
                    ToolStatus::AwaitingPermission => {
                        stats.active = true;
                        stats.awaiting += 1;
                        stats.current_action = Some(label.clone());
                    }
                    ToolStatus::Failed => {
                        stats.failed += 1;
                        if stats.first_failure.is_none() {
                            stats.first_failure = Some(label.clone());
                        }
                    }
                    ToolStatus::Interrupted => {
                        stats.interrupted += 1;
                        if stats.first_interrupted.is_none() {
                            stats.first_interrupted = Some(label.clone());
                        }
                    }
                    ToolStatus::Done | ToolStatus::Denied => {}
                }
            }
            ProcessStep::Other | ProcessStep::Thinking { streaming: false } => {}
        }
    }
    stats.start = members.iter().filter_map(|slot| slot.started_at).min();
    stats.end = members
        .iter()
        .filter_map(|slot| slot.finished_at.get())
        .max();
    stats
}

fn steps_phrase(count: usize) -> String {
    if chinese() {
        format!("{count} 步")
    } else if count == 1 {
        "1 step".to_owned()
    } else {
        format!("{count} steps")
    }
}

fn group_title(stats: &ProcessStats) -> String {
    let steps = steps_phrase(stats.steps);
    if chinese() {
        if stats.awaiting > 0 {
            format!("等待审批 · {steps}")
        } else if stats.active {
            format!("正在处理 · {steps}")
        } else {
            format!("已处理 {steps}")
        }
    } else if stats.awaiting > 0 {
        format!("Awaiting approval · {steps}")
    } else if stats.active {
        format!("Working · {steps}")
    } else {
        format!("Processed {steps}")
    }
}

fn duration_text(secs: u64) -> String {
    if chinese() {
        if secs == 0 {
            "不足 1 秒".to_owned()
        } else {
            format!("{secs} 秒")
        }
    } else if secs == 0 {
        "<1s".to_owned()
    } else {
        format!("{secs}s")
    }
}

fn count_phrase(count: usize, en: (&str, &str), zh: &str) -> String {
    if chinese() {
        format!("{zh} {count}")
    } else {
        let noun = if count == 1 { en.0 } else { en.1 };
        format!("{count} {noun}")
    }
}

fn group_detail(stats: &ProcessStats, elapsed: Option<u64>) -> String {
    let mut parts: Vec<String> = Vec::new();
    // A failure stays visible even while later steps keep the group live.
    if stats.failed > 0 {
        let count = if chinese() {
            format!("{} 项失败", stats.failed)
        } else if stats.failed == 1 {
            "1 failed".to_owned()
        } else {
            format!("{} failed", stats.failed)
        };
        let failure = match &stats.first_failure {
            Some(first) if chinese() => format!("{count}：{first}"),
            Some(first) => format!("{count}: {first}"),
            None => count,
        };
        parts.push(failure);
    }
    if stats.interrupted > 0 {
        let count = if chinese() {
            format!("{} 项中断", stats.interrupted)
        } else if stats.interrupted == 1 {
            "1 interrupted".to_owned()
        } else {
            format!("{} interrupted", stats.interrupted)
        };
        let interrupted = match &stats.first_interrupted {
            Some(first) if chinese() => format!("{count}：{first}"),
            Some(first) => format!("{count}: {first}"),
            None => count,
        };
        parts.push(interrupted);
    }
    if stats.active {
        if let Some(action) = &stats.current_action {
            parts.push(action.clone());
        }
        if let Some(secs) = elapsed {
            parts.push(duration_text(secs));
        }
        return parts.join(" · ");
    }
    if let Some(secs) = elapsed {
        parts.push(duration_text(secs));
    }
    let mut counts: Vec<String> = Vec::new();
    if stats.read > 0 {
        counts.push(count_phrase(stats.read, ("read", "reads"), "读取"));
    }
    if stats.write > 0 {
        counts.push(count_phrase(stats.write, ("write", "writes"), "写入"));
    }
    if stats.edit > 0 {
        counts.push(count_phrase(stats.edit, ("edit", "edits"), "编辑"));
    }
    if stats.run > 0 {
        counts.push(count_phrase(stats.run, ("run", "runs"), "运行"));
    }
    if stats.search > 0 {
        counts.push(count_phrase(stats.search, ("search", "searches"), "搜索"));
    }
    if stats.fetch > 0 {
        counts.push(count_phrase(stats.fetch, ("fetch", "fetches"), "获取"));
    }
    if stats.delegate > 0 {
        counts.push(count_phrase(
            stats.delegate,
            ("delegate", "delegates"),
            "委派",
        ));
    }
    if stats.other > 0 {
        counts.push(count_phrase(stats.other, ("other", "others"), "其他"));
    }
    if !counts.is_empty() {
        parts.push(counts.join(" · "));
    }
    parts.join(" · ")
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

/// A reader's explicit choice wins; otherwise the group follows its live state.
/// Pending approval always reveals the group.
fn effective_open(fold: Option<bool>, active: bool, awaiting: bool) -> bool {
    if awaiting {
        true
    } else {
        fold.unwrap_or(active)
    }
}

pub(super) fn process_view(group: ProcessGroup, store: Store) -> impl IntoElement {
    let ProcessGroup { key, members } = group;
    let fold = members[0].fold;
    let stats_members = members.clone();
    let member_steps: Vec<_> = members
        .iter()
        .map(|slot| {
            let slot = *slot;
            computed(move || slot_process_step(slot))
        })
        .collect();
    let stats = computed(move || {
        let steps: Vec<ProcessStep> = member_steps.iter().map(|step| step.get()).collect();
        collect_stats(&stats_members, &steps)
    });
    let awaiting = computed(move || stats.get().awaiting > 0);
    // Unchosen groups follow their live state: open while running, collapsed once settled.
    // A pending approval always wins so the reader can see what is waiting.
    let open = computed(move || effective_open(fold.get(), stats.get().active, awaiting.get()));
    let clock = store.clock_signal();
    let elapsed = computed(move || {
        let snapshot = stats.get();
        let start = snapshot.start?;
        let end = if snapshot.active {
            // Subscribes only while live, so settled headers never wake on the clock tick.
            clock.get();
            Instant::now()
        } else {
            snapshot.end?
        };
        Some(end.saturating_duration_since(start).as_secs())
    });
    let title = computed(move || group_title(&stats.get()));
    let detail = computed(move || group_detail(&stats.get(), elapsed.get()));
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
        let snapshot = stats.get();
        if snapshot.active && snapshot.awaiting == 0 && !reduce_motion() {
            spin.play(MotionPreset::Spin);
        } else {
            spin.reset();
        }
    });
    let test_id = format!("process-group-{key}");
    let preview_slots = members[members.len().saturating_sub(PREVIEW_STEPS)..].to_vec();
    let preview = when(
        move || {
            let snapshot = stats.get();
            snapshot.active && !open.get()
        },
        move || {
            let slots = preview_slots.clone();
            view()
                .w_full()
                .pl(px(13.0))
                .pb(px(2.0))
                .pt(px(1.0))
                .child(
                    view()
                        .w_full()
                        .border_l_1()
                        .border_l_color(move || theme().border)
                        .pl(px(15.0))
                        .py(px(2.0))
                        .flex_col()
                        .children(slots.into_iter().map(|slot| process_member_view(slot, store))),
                )
        },
    );
    let content_members = members;
    let content = dynamic(move || {
        let members = content_members.clone();
        view()
            .w_full()
            .pl(px(13.0))
            .pb(px(4.0))
            .pt(px(2.0))
            .child(
                view()
                    .w_full()
                    .border_l_1()
                    .border_l_color(move || theme().border)
                    .pl(px(15.0))
                    .py(px(2.0))
                    .flex_col()
                    .children(
                        members
                            .into_iter()
                            .map(|slot| process_member_view(slot, store)),
                    ),
            )
    });
    view().w_full().child(
        collapsible()
            .open(open)
            .reveal(true)
            .content(content)
            .child(
                view().w_full().flex_col().child(
                    button()
                        .test_id(&test_id)
                        .expanded(move || Some(open.get()))
                        .accessibility_label(move || Some(SharedString::from(accessible.get())))
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(4.0))
                        .py(px(2.0))
                        .rounded(px(7.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(move || theme().muted.opacity(0.55)))
                        .active(|s| s.opacity(0.65))
                        .on_press(move || {
                            if awaiting.get_untracked() {
                                return;
                            }
                            let next = !open.get_untracked();
                            fold.set(Some(next));
                        })
                        .child(
                            view()
                                .flex_none()
                                .w(px(18.0))
                                .h(px(18.0))
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .child(dynamic(move || {
                                    let snapshot = stats.get();
                                    if snapshot.active {
                                        if snapshot.awaiting > 0 {
                                            view()
                                                .text_color(move || theme().destructive)
                                                .child(stroke_icon(CIRCLE_ALERT_ICON, 15.0))
                                                .into_element()
                                        } else {
                                            view()
                                                .bind_motion(&spin)
                                                .text_color(move || theme().primary)
                                                .child(stroke_icon(LOADER_ICON, 15.0))
                                                .into_element()
                                        }
                                    } else if snapshot.failed > 0 {
                                        view()
                                            .text_color(move || theme().destructive)
                                            .child(stroke_icon(CIRCLE_X_ICON, 15.0))
                                            .into_element()
                                    } else if snapshot.interrupted > 0 {
                                        view()
                                            .text_color(move || theme().muted_foreground)
                                            .child(stroke_icon(CIRCLE_SLASH_ICON, 15.0))
                                            .into_element()
                                    } else {
                                        view()
                                            .text_color(move || theme().muted_foreground)
                                            .child(stroke_icon(CIRCLE_CHECK_ICON, 15.0))
                                            .into_element()
                                    }
                                })),
                        )
                        .child(
                            text(move || title.get())
                                .flex_none()
                                .text_size(px(13.0))
                                .text_color(move || {
                                    let snapshot = stats.get();
                                    if snapshot.failed > 0 || snapshot.awaiting > 0 {
                                        theme().destructive
                                    } else if snapshot.active {
                                        theme().foreground
                                    } else {
                                        theme().muted_foreground
                                    }
                                }),
                        )
                        .child(
                            text(move || detail.get())
                                .flex_1()
                                .min_w(px(0.0))
                                .truncate()
                                .text_size(px(12.0))
                                .text_color(move || {
                                    let snapshot = stats.get();
                                    if snapshot.failed > 0 || snapshot.awaiting > 0 {
                                        theme().destructive
                                    } else {
                                        theme().muted_foreground
                                    }
                                }),
                        )
                        .child(disclosure_chevron(open)),
                )
                .child(preview),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::{ProcessStats, effective_open, group_detail, group_title, row_spans};

    #[test]
    fn row_spans_merge_only_consecutive_process_steps() {
        assert_eq!(
            row_spans(&[true, true, true, false, true, false, true, true]),
            vec![(0, 3), (3, 4), (4, 5), (5, 6), (6, 8)]
        );
        assert_eq!(row_spans(&[true]), vec![(0, 1)]);
        assert_eq!(row_spans(&[false, false]), vec![(0, 1), (1, 2)]);
        assert!(row_spans(&[]).is_empty());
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
    fn open_state_follows_live_then_reader_choice_and_never_hides_approval() {
        assert!(effective_open(None, true, false));
        assert!(!effective_open(None, false, false));
        assert!(effective_open(Some(true), false, false));
        assert!(!effective_open(Some(false), true, false));
        assert!(effective_open(Some(false), true, true));
        assert!(effective_open(Some(false), false, true));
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
