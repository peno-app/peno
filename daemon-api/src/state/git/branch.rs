//! Local branch listing, switch preconditions and in-place branch switches.
//!
//! Pure parsing/selection rules live next to the small synchronous Git
//! operations so UI code can stay reactive: the composer runs the blocking
//! calls through `nsh_core::element::blocking`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::exec::{failure_detail, run_git};
use super::{GitCheckout, find_git_dir, read_checkout};

const BRANCH_LIST_LIMIT: usize = 50;
const MAX_BRANCH_NAME_BYTES: usize = 200;

/// A Git operation that must finish or abort before switching branches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum GitOperation {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

/// Working tree conditions that affect whether a switch is safe.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorktreeStatus {
    #[serde(default)]
    pub dirty_files: usize,
    #[serde(default)]
    pub operation: Option<GitOperation>,
}

/// One selectable row in the branch picker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum BranchRow {
    Local(String),
    Create(String),
}

impl BranchRow {
    pub fn name(&self) -> &str {
        match self {
            BranchRow::Local(name) | BranchRow::Create(name) => name,
        }
    }
}

/// Current branch pinned above the filtered, selectable rows.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BranchChoices {
    #[serde(default)]
    pub current: Option<String>,
    #[serde(default)]
    pub options: Vec<BranchRow>,
}

/// What a branch pick performs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum BranchTarget {
    Existing(String),
    Create(String),
}

/// Why switching is currently refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum BranchBlocker {
    AgentRunning,
    Operation(GitOperation),
    Dirty(usize),
    Unavailable(String),
}

/// Failure of a switch attempt; `Blocked` carries conditions found by the
/// guard right before touching the checkout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum BranchSwitchError {
    Blocked(BranchBlocker),
    AlreadyCurrent,
    InvalidName,
    Failed(String),
}

/// Branch list plus preconditions, read when the picker opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchEnvironment {
    pub branches: Vec<String>,
    pub status: WorktreeStatus,
}

/// Whether `name` is a valid branch name for `git checkout -b`.
///
/// Mirrors `git check-ref-format --branch` without spawning Git so the
/// "Create branch" row can appear while typing.
pub fn is_valid_branch_name(name: &str) -> bool {
    if name.is_empty() || name.len() > MAX_BRANCH_NAME_BYTES {
        return false;
    }
    if name == "@"
        || name.starts_with('-')
        || name.starts_with('/')
        || name.ends_with('/')
        || name.ends_with('.')
    {
        return false;
    }
    if name.contains("..") || name.contains("@{") || name.contains("//") {
        return false;
    }
    if name.chars().any(|ch| {
        ch.is_ascii_control() || ch == ' ' || matches!(ch, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
    }) {
        return false;
    }
    name.split('/')
        .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
}

/// Filter and rank branches for `query`, pinning `current` and offering a
/// create row when the trimmed query is a valid, unused branch name.
pub fn branch_choices(branches: &[String], current: Option<&str>, query: &str) -> BranchChoices {
    let query = query.trim();
    let current = current.map(str::trim).filter(|name| !name.is_empty());
    let lowered = query.to_lowercase();
    let mut matched: Vec<&String> = branches
        .iter()
        .filter(|name| current != Some(name.as_str()))
        .filter(|name| lowered.is_empty() || name.to_lowercase().contains(&lowered))
        .collect();
    if !lowered.is_empty() {
        matched.sort_by_key(|name| {
            let lower = name.to_lowercase();
            let rank = if lower == lowered {
                0
            } else if lower.starts_with(&lowered) {
                1
            } else {
                2
            };
            (rank, lower)
        });
    }
    let mut options: Vec<BranchRow> = matched
        .into_iter()
        .take(BRANCH_LIST_LIMIT)
        .map(|name| BranchRow::Local(name.clone()))
        .collect();
    if !query.is_empty() && is_valid_branch_name(query) {
        // Compare case-insensitively: creating `A` when `a` exists breaks on
        // case-insensitive filesystems and is rarely intended anyway.
        let exists = current.is_some_and(|name| name.to_lowercase() == lowered)
            || branches.iter().any(|name| name.to_lowercase() == lowered);
        if !exists {
            options.push(BranchRow::Create(query.to_owned()));
        }
    }
    BranchChoices {
        current: current.map(str::to_owned),
        options,
    }
}

/// Local branches and working tree conditions for `dir`.
pub fn load_branch_environment(dir: &Path) -> Result<BranchEnvironment, String> {
    let branches = list_local_branches(dir)?;
    let status = read_worktree_status(dir)?;
    Ok(BranchEnvironment { branches, status })
}

fn list_local_branches(dir: &Path) -> Result<Vec<String>, String> {
    let output = run_git(
        dir,
        &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
    )?;
    if !output.success {
        return Err(failure_detail(&output));
    }
    Ok(parse_branch_list(&output.stdout))
}

fn parse_branch_list(stdout: &str) -> Vec<String> {
    let mut names: Vec<String> = stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    names.sort();
    names.dedup();
    names
}

fn read_worktree_status(dir: &Path) -> Result<WorktreeStatus, String> {
    if let Some(operation) = operation_in_progress(dir) {
        return Ok(WorktreeStatus {
            dirty_files: 0,
            operation: Some(operation),
        });
    }
    let output = run_git(
        dir,
        &["status", "--porcelain=v1", "--untracked-files=normal"],
    )?;
    if !output.success {
        return Err(failure_detail(&output));
    }
    Ok(WorktreeStatus {
        dirty_files: parse_dirty_count(&output.stdout),
        operation: None,
    })
}

fn parse_dirty_count(stdout: &str) -> usize {
    stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count()
}

fn operation_in_progress(dir: &Path) -> Option<GitOperation> {
    let git_dir = find_git_dir(dir)?;
    if git_dir.join("rebase-merge").exists() || git_dir.join("rebase-apply").exists() {
        return Some(GitOperation::Rebase);
    }
    if git_dir.join("MERGE_HEAD").exists() {
        return Some(GitOperation::Merge);
    }
    if git_dir.join("CHERRY_PICK_HEAD").exists() {
        return Some(GitOperation::CherryPick);
    }
    if git_dir.join("REVERT_HEAD").exists() {
        return Some(GitOperation::Revert);
    }
    None
}

/// Switch to a local branch or create one from `HEAD`, refusing when the
/// checkout has changes or an operation in progress.
pub fn switch_branch(dir: &Path, target: &BranchTarget) -> Result<(), BranchSwitchError> {
    let name = match target {
        BranchTarget::Existing(name) | BranchTarget::Create(name) => name.as_str(),
    };
    if !is_valid_branch_name(name) {
        return Err(BranchSwitchError::InvalidName);
    }
    let status = read_worktree_status(dir)
        .map_err(|error| BranchSwitchError::Blocked(BranchBlocker::Unavailable(error)))?;
    if let Some(operation) = status.operation {
        return Err(BranchSwitchError::Blocked(BranchBlocker::Operation(
            operation,
        )));
    }
    if status.dirty_files > 0 {
        return Err(BranchSwitchError::Blocked(BranchBlocker::Dirty(
            status.dirty_files,
        )));
    }
    if matches!(target, BranchTarget::Existing(_))
        && matches!(read_checkout(dir), Some(GitCheckout::Branch(current)) if current == name)
    {
        return Err(BranchSwitchError::AlreadyCurrent);
    }
    let args: Vec<&str> = match target {
        BranchTarget::Existing(_) => vec!["checkout", name],
        BranchTarget::Create(_) => vec!["checkout", "-b", name],
    };
    let output = run_git(dir, &args).map_err(BranchSwitchError::Failed)?;
    if output.success {
        return Ok(());
    }
    // Git can exit non-zero after moving HEAD (a failing post-checkout hook
    // or a file it could not replace). The switch still landed, so let the
    // caller refresh the checkout instead of reporting a failure.
    let landed =
        matches!(read_checkout(dir), Some(GitCheckout::Branch(current)) if current == name);
    if landed {
        Ok(())
    } else {
        Err(BranchSwitchError::Failed(failure_detail(&output)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn names(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    struct TestTemp(tempfile::TempDir);

    impl std::ops::Deref for TestTemp {
        type Target = Path;

        fn deref(&self) -> &Path {
            self.0.path()
        }
    }

    impl AsRef<Path> for TestTemp {
        fn as_ref(&self) -> &Path {
            self.0.path()
        }
    }

    fn temp_dir(tag: &str) -> TestTemp {
        TestTemp(
            tempfile::Builder::new()
                .prefix(&format!("git-branch-{tag}-"))
                .tempdir()
                .expect("temp dir"),
        )
    }

    #[test]
    fn accepts_valid_branch_names() {
        for name in [
            "main",
            "feature/composer",
            "fix-123",
            "release/1.0",
            "a_b",
            "feature/中文",
        ] {
            assert!(is_valid_branch_name(name), "expected valid: {name}");
        }
    }

    #[test]
    fn rejects_invalid_branch_names() {
        for name in [
            "",
            "@",
            "-main",
            "/main",
            "main/",
            "main.",
            "a..b",
            "a b",
            "a~1",
            "a^",
            "a:b",
            "a?",
            "a*",
            "a[",
            "a\\b",
            "a@{1}",
            "a//b",
            ".hidden",
            "feature/.hidden",
            "feature/x.lock",
            "a\nb",
            "a\tb",
        ] {
            assert!(!is_valid_branch_name(name), "expected invalid: {name:?}");
        }
    }

    #[test]
    fn branch_choices_pins_current_and_excludes_it_from_options() {
        let branches = names(&["feature/a", "feature/b", "fix/a", "main"]);
        let choices = branch_choices(&branches, Some("main"), "");
        assert_eq!(choices.current.as_deref(), Some("main"));
        assert_eq!(
            choices.options,
            vec![
                BranchRow::Local("feature/a".to_owned()),
                BranchRow::Local("feature/b".to_owned()),
                BranchRow::Local("fix/a".to_owned()),
            ]
        );
    }

    #[test]
    fn branch_choices_ranks_exact_then_prefix_then_contains() {
        let branches = names(&["a", "ab", "b", "ba", "main"]);
        let choices = branch_choices(&branches, Some("main"), "A");
        assert_eq!(
            choices.options,
            vec![
                BranchRow::Local("a".to_owned()),
                BranchRow::Local("ab".to_owned()),
                BranchRow::Local("ba".to_owned()),
            ]
        );
    }

    #[test]
    fn branch_choices_offers_create_only_for_new_valid_names() {
        let branches = names(&["main", "release"]);
        let fresh = branch_choices(&branches, Some("main"), "  feature/new  ");
        assert_eq!(
            fresh.options,
            vec![BranchRow::Create("feature/new".to_owned())]
        );
        let existing = branch_choices(&branches, Some("main"), "release");
        assert_eq!(
            existing.options,
            vec![BranchRow::Local("release".to_owned())]
        );
        let invalid = branch_choices(&branches, Some("main"), "bad name");
        assert!(invalid.options.is_empty());
        let current_name = branch_choices(&branches, Some("main"), "main");
        assert!(current_name.options.is_empty());
        assert_eq!(current_name.current.as_deref(), Some("main"));
    }

    #[test]
    fn branch_choices_keeps_current_pinned_for_non_matching_queries() {
        let branches = names(&["fix/a", "main"]);
        let choices = branch_choices(&branches, Some("main"), "fix");
        assert_eq!(choices.current.as_deref(), Some("main"));
        assert_eq!(
            choices.options,
            vec![
                BranchRow::Local("fix/a".to_owned()),
                BranchRow::Create("fix".to_owned()),
            ]
        );
        let invalid_prefix = branch_choices(&branches, Some("main"), "fix/");
        assert_eq!(
            invalid_prefix.options,
            vec![BranchRow::Local("fix/a".to_owned())]
        );
    }

    #[test]
    fn branch_choices_caps_the_list() {
        let branches: Vec<String> = (0..60).map(|index| format!("branch-{index:02}")).collect();
        let choices = branch_choices(&branches, None, "");
        assert_eq!(choices.options.len(), BRANCH_LIST_LIMIT);
    }

    #[test]
    fn parses_branch_list_sorted_without_blanks_or_duplicates() {
        assert_eq!(
            parse_branch_list(" b \na\n\nb\n"),
            vec!["a".to_owned(), "b".to_owned()]
        );
    }

    #[test]
    fn counts_dirty_porcelain_entries() {
        assert_eq!(parse_dirty_count(" M src/app.rs\n?? notes.txt\n\n"), 2);
        assert_eq!(parse_dirty_count(""), 0);
    }

    #[test]
    fn detects_in_progress_operations_from_git_dir() {
        let dir = temp_dir("ops");
        fs::create_dir_all(dir.join(".git/rebase-merge")).unwrap();
        assert_eq!(operation_in_progress(&dir), Some(GitOperation::Rebase));
        // Status reporting uses the marker without spawning Git.
        let status = read_worktree_status(&dir).unwrap();
        assert_eq!(status.operation, Some(GitOperation::Rebase));

        fs::remove_dir_all(dir.join(".git/rebase-merge")).unwrap();
        fs::write(dir.join(".git/MERGE_HEAD"), "0123456\n").unwrap();
        assert_eq!(operation_in_progress(&dir), Some(GitOperation::Merge));
        fs::remove_file(dir.join(".git/MERGE_HEAD")).unwrap();
        fs::write(dir.join(".git/CHERRY_PICK_HEAD"), "0123456\n").unwrap();
        assert_eq!(operation_in_progress(&dir), Some(GitOperation::CherryPick));
        fs::remove_file(dir.join(".git/CHERRY_PICK_HEAD")).unwrap();
        fs::write(dir.join(".git/REVERT_HEAD"), "0123456\n").unwrap();
        assert_eq!(operation_in_progress(&dir), Some(GitOperation::Revert));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn switch_rejects_an_invalid_name_before_running_git() {
        let dir = temp_dir("invalid");
        let result = switch_branch(&dir, &BranchTarget::Create("bad name".to_owned()));
        assert_eq!(result, Err(BranchSwitchError::InvalidName));
        let _ = fs::remove_dir_all(&dir);
    }
}
