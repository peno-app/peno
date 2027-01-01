//! Process rows: consecutive thinking/tool steps grouped behind one disclosure.

#[cfg(test)]
use crate::i18n::process_labels;
use crate::state::{ItemData, ItemSlot};
use crate::ui::chat::tools::tool_row_label;
#[cfg(test)]
use peno_chat_presentation::ProcessStats;
use peno_chat_presentation::{ProcessStep, group_live, row_spans};

/// A run of adjacent thinking/tool steps. The first member owns the reader's
/// explicit fold choice so it survives virtual-list row recycling and session switches.
#[derive(Clone)]
pub(crate) struct ProcessGroup {
    /// Stable key of the first member (globally unique across history and live slots).
    pub key: u64,
    pub members: Vec<ItemSlot>,
    /// Turn-level live tail marker: drives header activity and preview, not body fold.
    pub live: bool,
}

/// One rendered timeline row: a plain item or a grouped process run.
#[derive(Clone)]
pub(crate) enum TimelineRow {
    Item {
        slot: ItemSlot,
        /// The last assistant prose of its turn, which owns the reply copy action.
        final_answer: bool,
        /// Completed-turn usage shown in the final answer's footer row.
        turn_result: Option<ItemSlot>,
    },
    Process(ProcessGroup),
}

impl TimelineRow {
    pub(crate) fn first_slot(&self) -> ItemSlot {
        match self {
            Self::Item { slot, .. } => *slot,
            Self::Process(group) => group.members[0],
        }
    }

    pub(crate) fn is_user(&self) -> bool {
        self.first_slot()
            .data
            .with_untracked(|data| matches!(data, ItemData::User { .. }))
    }

    pub(crate) fn is_response(&self) -> bool {
        self.first_slot().data.with_untracked(|data| {
            matches!(
                data,
                ItemData::Assistant { .. } | ItemData::Tool(_) | ItemData::Thinking { .. }
            )
        })
    }

    pub(crate) fn is_process(&self) -> bool {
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
pub(crate) fn project_rows(items: &[ItemSlot], trailing_settled: bool) -> Vec<TimelineRow> {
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

/// One reply action holder per turn: only the last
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
pub(crate) fn slot_process_step(slot: ItemSlot) -> Option<ProcessStep> {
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

#[cfg(test)]
pub(crate) fn group_title(stats: &ProcessStats) -> String {
    process_labels().group_title(stats)
}

#[cfg(test)]
pub(crate) fn group_detail(stats: &ProcessStats, elapsed: Option<u64>) -> String {
    process_labels().group_detail(stats, elapsed)
}

#[cfg(test)]
mod tests {
    use super::{ProcessGroup, TimelineRow, group_detail, group_title, project_rows};
    use crate::state::{ItemData, ItemSlot};
    use nsh_core::prelude::*;
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;
    use peno_chat_presentation::ProcessStats;
    use peno_chat_presentation::{effective_open, row_spans};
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
