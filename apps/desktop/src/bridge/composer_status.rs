//! Composer status strip: workspace, Git branch picker, token speed and
//! context usage. Rust owns the state and daemon RPCs; TSX renders the chips
//! and their HoverCard tooltips.

use std::time::Duration;

use nsh_core::element::{computed, create_root, global};
use nsh_core::prelude::*;
use serde_json::{Value, json};

use super::store;
use crate::i18n::{chinese, reveal_label_en_zh, tr};
use crate::state::{
    BranchBlocker, BranchEnvironment, BranchRow, BranchSwitchError, BranchTarget, GitCheckout,
    GitOperation, SessionMeta, SessionStats, Store, WorktreeStatus, branch_choices,
};
use crate::ui::sidebar::workspace_display_name;

/// One branch-picker row.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BranchOptionView {
    /// The row creates a new branch rather than switching to an existing one.
    pub create: bool,
    /// Row label.
    pub label: String,
}

/// Branch picker state.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BranchPickerView {
    /// Popover is open.
    pub open: bool,
    /// Search text.
    pub query: String,
    /// Highlighted row.
    pub highlight: u32,
    /// Branches are loading.
    pub loading: bool,
    /// Localized load failure.
    pub load_error: Option<String>,
    /// A switch is in flight.
    pub pending: bool,
    /// Localized switch failure.
    pub error: Option<String>,
    /// Branch name was copied.
    pub copied: bool,
    /// Current branch, when on a branch.
    pub current: Option<String>,
    /// Localized blocker keeping switching disabled.
    pub blocker: Option<String>,
    /// Filtered rows.
    pub options: Vec<BranchOptionView>,
    /// Empty-state message when there are no rows.
    pub empty: Option<String>,
}

/// Git checkout chip and picker state.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GitView {
    /// `branch` or `detached`.
    pub kind: String,
    /// Chip label.
    pub label: String,
    /// Accessible description of the checkout.
    pub description: String,
    /// Text copied by the detached chip.
    pub copy_text: String,
}

/// Token generation speed values.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SpeedView {
    /// The turn is streaming.
    pub live: bool,
    /// Current estimated speed.
    pub live_speed_tps: Option<f64>,
    /// Current estimated output tokens.
    pub live_output_tokens: Option<u64>,
    /// Last completed turn speed.
    pub last_speed_tps: Option<f64>,
    /// Last completed turn output tokens.
    pub last_output_tokens: Option<u64>,
    /// Last completed turn generation time in milliseconds.
    pub last_generation_ms: Option<u64>,
    /// Completed turns.
    pub turns: u64,
    /// Input tokens.
    pub input_tokens: u64,
    /// Output tokens.
    pub output_tokens: u64,
    /// Cache read and creation tokens.
    pub cached_tokens: u64,
    /// Average speed across completed turns.
    pub average_speed_tps: Option<f64>,
    /// Peak speed.
    pub peak_speed_tps: Option<f64>,
    /// All tokens billed or tracked.
    pub total_tokens: u64,
    /// Session cost in USD.
    pub cost_usd: Option<f64>,
}

/// Context usage values.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ContextView {
    /// Rounded percentage, when known.
    pub percent: Option<u32>,
    /// Used context tokens.
    pub tokens: Option<u64>,
    /// Context window tokens.
    pub window: Option<u64>,
    /// Reported usage ratio.
    pub ratio: Option<f64>,
}

/// Composer status strip state.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ComposerStatusState {
    /// Active workspace name on a started session.
    pub workspace_name: Option<String>,
    /// Localized "reveal in file manager" label.
    pub reveal_label: String,
    /// Git checkout of the active workspace.
    pub git: Option<GitView>,
    /// Detached commit hash was copied.
    pub detached_copied: bool,
    /// Speed/context chips are visible (not a draft session).
    pub show_right: bool,
    /// Token speed, when any speed is known.
    pub speed: Option<SpeedView>,
    /// Context usage.
    pub context: ContextView,
    /// Branch picker.
    pub picker: BranchPickerView,
}

#[derive(Clone, Copy)]
struct StatusSignals {
    open: Signal<bool>,
    query: Signal<String>,
    highlight: Signal<usize>,
    loading: Signal<bool>,
    branches: Signal<Vec<String>>,
    status: Signal<Option<WorktreeStatus>>,
    load_error: Signal<Option<String>>,
    pending: Signal<bool>,
    error: Signal<Option<String>>,
    copied: Signal<bool>,
    detached_copied: Signal<bool>,
    load_generation: Signal<u64>,
}

fn signals() -> StatusSignals {
    let slot = global::<Option<StatusSignals>>();
    if let Some(existing) = slot.get_untracked() {
        return existing;
    }
    let (_, created) = create_root(|| StatusSignals {
        open: signal(false),
        query: signal(String::new()),
        highlight: signal(0usize),
        loading: signal(false),
        branches: signal(Vec::<String>::new()),
        status: signal(Option::<WorktreeStatus>::None),
        load_error: signal(Option::<String>::None),
        pending: signal(false),
        error: signal(Option::<String>::None),
        copied: signal(false),
        detached_copied: signal(false),
        load_generation: signal(0u64),
    });
    slot.set(Some(created));
    created
}

fn current_branch(git: Option<&GitCheckout>) -> Option<String> {
    match git {
        Some(GitCheckout::Branch(name)) => Some(name.clone()),
        _ => None,
    }
}

fn git_view(git: Option<&GitCheckout>) -> Option<GitView> {
    match git? {
        GitCheckout::Branch(name) => Some(GitView {
            kind: "branch".to_owned(),
            label: name.clone(),
            description: name.clone(),
            copy_text: name.clone(),
        }),
        GitCheckout::Detached(_) => {
            let checkout = git?;
            Some(GitView {
                kind: "detached".to_owned(),
                label: checkout.label(),
                description: checkout.description_with(crate::i18n::tr),
                copy_text: checkout.copy_text(),
            })
        }
    }
}

fn speed_view(meta: &SessionMeta, stats: &SessionStats) -> Option<SpeedView> {
    if stats.live_speed_tps.is_none() && stats.last_speed_tps.is_none() {
        return None;
    }
    Some(SpeedView {
        live: stats.live_speed_tps.is_some(),
        live_speed_tps: stats.live_speed_tps,
        live_output_tokens: stats.live_output_tokens,
        last_speed_tps: stats.last_speed_tps,
        last_output_tokens: stats.last_output_tokens,
        last_generation_ms: stats.last_generation_ms,
        turns: stats.turns,
        input_tokens: stats.input_tokens,
        output_tokens: stats.output_tokens,
        cached_tokens: stats
            .cache_read_tokens
            .saturating_add(stats.cache_creation_tokens),
        average_speed_tps: stats.average_speed_tps(),
        peak_speed_tps: stats.peak_speed_tps,
        total_tokens: stats.total_tokens(),
        cost_usd: meta.cost_usd,
    })
}

fn context_percent(meta: &SessionMeta) -> Option<u8> {
    if let (Some(tokens), Some(window)) = (
        meta.context_tokens,
        meta.context_window.filter(|window| *window > 0),
    ) {
        let pct = ((tokens as f64 / window as f64) * 100.0).round();
        return Some(pct.clamp(0.0, 100.0) as u8);
    }
    let ratio = meta
        .context_ratio
        .filter(|ratio| ratio.is_finite() && *ratio > 0.0)?;
    let pct = (ratio * 100.0).round();
    Some(pct.clamp(0.0, 100.0) as u8)
}

fn context_view(meta: &SessionMeta) -> ContextView {
    ContextView {
        percent: context_percent(meta).map(u32::from),
        tokens: meta.context_tokens,
        window: meta.context_window.filter(|window| *window > 0),
        ratio: meta
            .context_ratio
            .filter(|ratio| ratio.is_finite() && *ratio > 0.0),
    }
}

fn blocker_now(store: Store, signals: &StatusSignals) -> Option<BranchBlocker> {
    let workspace = store.active_workspace()?;
    if store.workspace_has_running_agent(workspace) {
        return Some(BranchBlocker::AgentRunning);
    }
    let status = signals.status.get()?;
    if let Some(operation) = status.operation {
        return Some(BranchBlocker::Operation(operation));
    }
    if status.dirty_files > 0 {
        return Some(BranchBlocker::Dirty(status.dirty_files));
    }
    None
}

fn operation_label(operation: GitOperation) -> String {
    match operation {
        GitOperation::Merge => tr("merge", "合并"),
        GitOperation::Rebase => tr("rebase", "变基"),
        GitOperation::CherryPick => tr("cherry-pick", "拣选"),
        GitOperation::Revert => tr("revert", "还原"),
    }
}

fn load_error_message(error: &str) -> String {
    if chinese() {
        format!("无法读取分支：{error}")
    } else {
        format!("Couldn't read branches: {error}")
    }
}

fn switch_error_message(error: &BranchSwitchError) -> String {
    match error {
        BranchSwitchError::InvalidName => tr("That isn't a valid branch name.", "分支名无效。"),
        BranchSwitchError::Failed(detail) => {
            if chinese() {
                format!("切换分支失败：{detail}")
            } else {
                format!("Couldn't switch branches: {detail}")
            }
        }
        BranchSwitchError::Blocked(blocker) => blocker_message(blocker),
        BranchSwitchError::AlreadyCurrent => String::new(),
    }
}

fn blocker_message(blocker: &BranchBlocker) -> String {
    match blocker {
        BranchBlocker::AgentRunning => {
            tr("Wait for the agent to finish.", "等待智能体完成当前任务。")
        }
        BranchBlocker::Operation(operation) => {
            let label = operation_label(*operation);
            if chinese() {
                format!("请先完成或中止进行中的{label}，再切换分支。")
            } else {
                format!("Finish or abort the {label} in progress before switching branches.")
            }
        }
        BranchBlocker::Dirty(count) => {
            if chinese() {
                format!("请先提交或丢弃 {count} 个已更改文件再切换分支。")
            } else if *count == 1 {
                "Commit or discard 1 changed file before switching branches.".to_owned()
            } else {
                format!("Commit or discard {count} changed files before switching branches.")
            }
        }
        BranchBlocker::Unavailable(error) => load_error_message(error),
    }
}

fn option_label(row: &BranchRow, current: &str) -> String {
    match row {
        BranchRow::Local(name) => name.clone(),
        BranchRow::Create(name) => {
            if chinese() {
                format!("从 {current} 创建分支 {name}")
            } else {
                format!("Create branch {name} from {current}")
            }
        }
    }
}

fn choices(store: Store, signals: &StatusSignals) -> (Option<String>, Vec<BranchRow>) {
    let git = store
        .active_workspace()
        .and_then(|workspace| workspace.git.get());
    let current = current_branch(git.as_ref());
    let choices = branch_choices(
        &signals.branches.get(),
        current.as_deref(),
        &signals.query.get(),
    );
    (current, choices.options)
}

fn selectable_options(store: Store, signals: &StatusSignals) -> Vec<BranchRow> {
    if signals.loading.get() || signals.load_error.get().is_some() {
        return Vec::new();
    }
    choices(store, signals).1
}

fn parse_switch_result(value: Value) -> Result<(), BranchSwitchError> {
    if value.is_null() {
        Ok(())
    } else {
        match serde_json::from_value::<BranchSwitchError>(value) {
            Ok(error) => Err(error),
            Err(error) => Err(BranchSwitchError::Failed(error.to_string())),
        }
    }
}

fn parse_environment_result(value: Value) -> Result<BranchEnvironment, String> {
    serde_json::from_value(value).map_err(|error| error.to_string())
}

fn finish_switch(store: Store, signals: StatusSignals, result: Result<(), BranchSwitchError>) {
    signals.pending.set(false);
    match result {
        Ok(()) => {
            signals.open.set(false);
            signals.query.set(String::new());
            signals.error.set(None);
        }
        Err(BranchSwitchError::AlreadyCurrent) => {
            signals.open.set(false);
        }
        Err(BranchSwitchError::Blocked(blocker)) => match blocker {
            BranchBlocker::Operation(operation) => {
                signals.load_error.set(None);
                signals.status.set(Some(WorktreeStatus {
                    dirty_files: 0,
                    operation: Some(operation),
                }));
            }
            BranchBlocker::Dirty(count) => {
                signals.load_error.set(None);
                signals.status.set(Some(WorktreeStatus {
                    dirty_files: count,
                    operation: None,
                }));
            }
            BranchBlocker::AgentRunning => {}
            BranchBlocker::Unavailable(_) => reload(store, signals),
        },
        Err(error) => {
            signals.error.set(Some(switch_error_message(&error)));
            reload(store, signals);
        }
    }
}

fn reload(store: Store, signals: StatusSignals) {
    let Some(workspace) = store.active_workspace() else {
        return;
    };
    signals
        .load_generation
        .update(|generation| *generation += 1);
    let generation = signals.load_generation.get_untracked();
    signals.loading.set(true);
    signals.load_error.set(None);
    let workspace_id = workspace.id;
    store.owner_handle().run(|| {
        spawn(async move {
            let result = store
                .call_method(
                    "load_branch_environment",
                    json!({ "workspace": workspace_id }),
                )
                .await
                .and_then(parse_environment_result);
            if signals.load_generation.get_untracked() != generation {
                return;
            }
            signals.loading.set(false);
            match result {
                Ok(environment) => {
                    signals.branches.set(environment.branches);
                    signals.status.set(Some(environment.status));
                    signals.load_error.set(None);
                }
                Err(error) => {
                    signals.branches.set(Vec::new());
                    signals.status.set(None);
                    signals.load_error.set(Some(error));
                }
            }
        });
    });
}

fn activate_option(store: Store, signals: StatusSignals, row: BranchRow) {
    if signals.pending.get_untracked() || blocker_now(store, &signals).is_some() {
        return;
    }
    let Some(workspace) = store.active_workspace() else {
        return;
    };
    let target = match &row {
        BranchRow::Local(name) => BranchTarget::Existing(name.clone()),
        BranchRow::Create(name) => BranchTarget::Create(name.clone()),
    };
    signals.pending.set(true);
    signals.error.set(None);
    let workspace_id = workspace.id;
    store.owner_handle().run(|| {
        spawn(async move {
            let result = match store
                .call_method(
                    "switch_branch",
                    json!({ "workspace": workspace_id, "target": target }),
                )
                .await
            {
                Ok(value) => parse_switch_result(value),
                Err(error) => Err(BranchSwitchError::Failed(error)),
            };
            finish_switch(store, signals, result);
        });
    });
}

fn pick_highlighted(store: Store, signals: StatusSignals) {
    let options = selectable_options(store, &signals);
    if options.is_empty() {
        return;
    }
    let index = signals.highlight.get_untracked().min(options.len() - 1);
    activate_option(store, signals, options[index].clone());
}

/// Composer status strip state and commands.
#[module]
pub struct ComposerStatus;

#[module]
impl ComposerStatus {
    /// The status strip and branch picker state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<ComposerStatusState> {
        let store = store();
        let signals = signals();
        computed(move || {
            let session = store.active_session();
            let meta = session.map(|session| session.meta.get());
            let stats = session.map(|session| session.stats.get());
            let workspace = store.active_workspace();
            let git = workspace.and_then(|workspace| workspace.git.get());
            let draft = meta.as_ref().is_some_and(|meta| meta.draft);
            let workspace_name = if draft {
                None
            } else {
                workspace.map(|workspace| workspace_display_name(&workspace))
            };
            let (reveal_en, reveal_zh) = reveal_label_en_zh(try_os());
            let (current, rows) = choices(store, &signals);
            let loading = signals.loading.get();
            let load_error = signals.load_error.get();
            let blocker = blocker_now(store, &signals).map(|blocker| blocker_message(&blocker));
            let options = if loading || load_error.is_some() {
                Vec::new()
            } else {
                let current_label = current.clone().unwrap_or_else(|| "HEAD".to_owned());
                rows.iter()
                    .map(|row| BranchOptionView {
                        create: matches!(row, BranchRow::Create(_)),
                        label: option_label(row, &current_label),
                    })
                    .collect()
            };
            let empty = if !loading && load_error.is_none() && options.is_empty() {
                Some(if signals.query.get().trim().is_empty() {
                    tr("No local branches", "暂无本地分支").to_owned()
                } else {
                    tr("No matching branches", "没有匹配的分支").to_owned()
                })
            } else {
                None
            };
            let highlight = if options.is_empty() {
                0
            } else {
                signals.highlight.get().min(options.len() - 1) as u32
            };
            ComposerStatusState {
                workspace_name,
                reveal_label: tr(reveal_en, reveal_zh).to_owned(),
                git: git_view(git.as_ref()),
                detached_copied: signals.detached_copied.get(),
                show_right: !draft,
                speed: match (meta.as_ref(), stats.as_ref()) {
                    (Some(meta), Some(stats)) if !draft => speed_view(meta, stats),
                    _ => None,
                },
                context: meta.as_ref().map(context_view).unwrap_or(ContextView {
                    percent: None,
                    tokens: None,
                    window: None,
                    ratio: None,
                }),
                picker: BranchPickerView {
                    open: signals.open.get(),
                    query: signals.query.get(),
                    highlight,
                    loading,
                    load_error: load_error.map(|error| load_error_message(&error)),
                    pending: signals.pending.get(),
                    error: signals.error.get(),
                    copied: signals.copied.get(),
                    current,
                    blocker,
                    options,
                    empty,
                },
            }
        })
    }

    /// Opens or closes the branch picker, reloading when it opens.
    pub fn set_branch_open(open: bool, _cx: &mut ModuleCx) {
        let signals = signals();
        signals.open.set(open);
        if open {
            signals.query.set(String::new());
            signals.highlight.set(0);
            signals.error.set(None);
            signals.copied.set(false);
            reload(store(), signals);
        } else {
            signals.error.set(None);
        }
    }

    /// Filters the branch list.
    pub fn set_branch_query(query: String, _cx: &mut ModuleCx) {
        let signals = signals();
        signals.query.set(query);
        signals.highlight.set(0);
    }

    /// Highlights one branch row.
    pub fn set_branch_highlight(index: u32, _cx: &mut ModuleCx) {
        signals().highlight.set(index as usize);
    }

    /// Moves the branch highlight up or down.
    pub fn move_branch(down: bool, _cx: &mut ModuleCx) {
        let store = store();
        let signals = signals();
        let count = selectable_options(store, &signals).len();
        if count == 0 {
            return;
        }
        signals.highlight.update(|index| {
            *index = if down {
                (*index + 1) % count
            } else if *index == 0 {
                count - 1
            } else {
                *index - 1
            };
        });
    }

    /// Activates the highlighted branch row.
    pub fn pick_branch_highlighted(_cx: &mut ModuleCx) {
        pick_highlighted(store(), signals());
    }

    /// Activates one branch row.
    pub fn pick_branch(index: u32, _cx: &mut ModuleCx) {
        let store = store();
        let signals = signals();
        let options = selectable_options(store, &signals);
        if let Some(row) = options.get(index as usize).cloned() {
            activate_option(store, signals, row);
        }
    }

    /// Reloads the branch list after an error.
    pub fn retry_branches(_cx: &mut ModuleCx) {
        reload(store(), signals());
    }

    /// Copies the current branch name.
    pub fn copy_branch(_cx: &mut ModuleCx) {
        let store = store();
        let signals = signals();
        let Some(workspace) = store.active_workspace() else {
            return;
        };
        let Some(name) = current_branch(workspace.git.get().as_ref()) else {
            return;
        };
        drop(set_clipboard_text(name));
        signals.copied.set(true);
        store.owner_handle().run(|| {
            drop(set_timeout(Duration::from_millis(1200), move || {
                signals.copied.set(false);
            }));
        });
    }

    /// Copies the detached commit hash.
    pub fn copy_detached(_cx: &mut ModuleCx) {
        let store = store();
        let signals = signals();
        let Some(workspace) = store.active_workspace() else {
            return;
        };
        let Some(checkout) = workspace.git.get() else {
            return;
        };
        if !matches!(checkout, GitCheckout::Detached(_)) {
            return;
        }
        drop(set_clipboard_text(checkout.copy_text()));
        signals.detached_copied.set(true);
        store.owner_handle().run(|| {
            drop(set_timeout(Duration::from_millis(1200), move || {
                signals.detached_copied.set(false);
            }));
        });
    }

    /// Reveals the active workspace in the system file manager.
    pub fn reveal_workspace(_cx: &mut ModuleCx) {
        let store = store();
        let Some(workspace) = store.active_workspace() else {
            return;
        };
        let path = workspace.path.get_untracked().to_string();
        store.owner_handle().run(|| {
            spawn(async move {
                let _ = reveal_path(path).await;
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::events::PermissionMode;
    use crate::agent::provider::ProviderKind;
    use crate::state::{SessionStatus, TitleSource, TitleStage};

    fn meta() -> SessionMeta {
        SessionMeta {
            title: String::new(),
            title_source: TitleSource::Default,
            title_stage: TitleStage::Seed,
            status: SessionStatus::Idle,
            provider: ProviderKind::Qoder,
            session_id: None,
            started: false,
            draft: false,
            model: None,
            permission_mode: PermissionMode::Ask,
            cost_usd: None,
            context_tokens: None,
            context_window: None,
            context_ratio: None,
            updated_at: 0,
            pinned: false,
            archived: false,
            automation_id: None,
            bot_id: None,
            bot_home: false,
        }
    }

    #[test]
    fn context_ratio_is_used_when_window_is_unknown() {
        let mut meta = meta();
        meta.context_ratio = Some(0.13812);
        assert_eq!(context_percent(&meta), Some(14));
        assert_eq!(context_view(&meta).percent, Some(14));
    }

    #[test]
    fn token_and_window_take_precedence_over_ratio() {
        let mut meta = meta();
        meta.context_tokens = Some(12_500);
        meta.context_window = Some(200_000);
        meta.context_ratio = Some(0.9);
        assert_eq!(context_percent(&meta), Some(6));
    }

    #[test]
    fn switch_result_decodes_daemon_json_contract() {
        assert_eq!(parse_switch_result(Value::Null), Ok(()));
        for error in [
            BranchSwitchError::AlreadyCurrent,
            BranchSwitchError::InvalidName,
            BranchSwitchError::Blocked(BranchBlocker::Dirty(2)),
            BranchSwitchError::Blocked(BranchBlocker::Operation(GitOperation::Merge)),
            BranchSwitchError::Failed("fatal: checkout failed".to_owned()),
        ] {
            let value = serde_json::to_value(&error).unwrap();
            assert_eq!(parse_switch_result(value), Err(error));
        }
    }

    #[test]
    fn environment_result_and_filter_helpers_share_daemon_rules() {
        let environment = BranchEnvironment {
            branches: vec!["main".to_owned(), "feature/a".to_owned()],
            status: WorktreeStatus {
                dirty_files: 0,
                operation: None,
            },
        };
        let value = serde_json::to_value(&environment).unwrap();
        assert_eq!(parse_environment_result(value), Ok(environment));

        let choices = branch_choices(
            &["main".to_owned(), "feature/a".to_owned()],
            Some("main"),
            "feature/a",
        );
        assert_eq!(choices.current.as_deref(), Some("main"));
        assert_eq!(
            choices.options,
            vec![BranchRow::Local("feature/a".to_owned())]
        );
    }
}
