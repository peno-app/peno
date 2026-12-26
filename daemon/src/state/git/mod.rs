//! Git state for a workspace: cheap `HEAD` reads plus branch listing and
//! in-place switching through the local `git` CLI.
//!
//! The `HEAD` reader mirrors Crush and Orca: walk up from the workspace to
//! the nearest `.git` directory (or `gitdir:` pointer used by worktrees and
//! submodules) and read its small `HEAD` file. It is cheap enough to refresh
//! on workspace switches, window focus and turn completion rather than every
//! frame. Branch operations live in `branch.rs`; process execution in `exec.rs`.

pub mod branch;
mod exec;

pub use branch::{
    BranchBlocker, BranchChoices, BranchEnvironment, BranchRow, BranchSwitchError, BranchTarget,
    GitOperation, WorktreeStatus, branch_choices, is_valid_branch_name, load_branch_environment,
    switch_branch,
};

use crate::i18n::tr;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// What the workspace's `HEAD` currently points at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum GitCheckout {
    /// A branch (`ref: refs/heads/<name>`).
    Branch(String),
    /// A detached commit (short hash).
    Detached(String),
}

impl GitCheckout {
    /// Compact text shown in the composer status strip.
    pub fn label(&self) -> String {
        match self {
            GitCheckout::Branch(name) => name.clone(),
            GitCheckout::Detached(short) => format!("@{short}"),
        }
    }

    /// Human-readable description for the tooltip.
    pub fn description(&self) -> String {
        match self {
            GitCheckout::Branch(name) => format!("{} {name}", tr("Git branch", "Git 分支")),
            GitCheckout::Detached(short) => {
                format!(
                    "{} · {} {short}",
                    tr("Detached HEAD", "分离 HEAD"),
                    tr("commit", "提交")
                )
            }
        }
    }

    /// Value copied when the chip is pressed.
    pub fn copy_text(&self) -> String {
        match self {
            GitCheckout::Branch(name) => name.clone(),
            GitCheckout::Detached(short) => short.clone(),
        }
    }
}

/// Read the checkout of `dir`, or `None` when it is not inside a Git repo or
/// HEAD cannot be understood.
pub fn read_checkout(dir: &Path) -> Option<GitCheckout> {
    let git_dir = find_git_dir(dir)?;
    let head = fs::read_to_string(git_dir.join("HEAD")).ok()?;
    parse_head(head.trim())
}

fn parse_head(head: &str) -> Option<GitCheckout> {
    if let Some(branch) = head.strip_prefix("ref: refs/heads/") {
        let branch = branch.trim();
        return (!branch.is_empty()).then(|| GitCheckout::Branch(branch.to_owned()));
    }
    // Unborn/unusual symbolic refs still name a branch in the repo's refs.
    if let Some(reference) = head.strip_prefix("ref: ") {
        let reference = reference.trim();
        let branch = reference
            .strip_prefix("refs/heads/")
            .or_else(|| reference.rsplit('/').next())?;
        return (!branch.is_empty()).then(|| GitCheckout::Branch(branch.to_owned()));
    }
    // Detached HEAD: a raw commit object id (SHA-1 or SHA-256).
    let is_hash = (7..=64).contains(&head.len()) && head.chars().all(|c| c.is_ascii_hexdigit());
    is_hash.then(|| GitCheckout::Detached(head.chars().take(7).collect()))
}

/// The GitHub owner (user or organization) of a workspace's `origin`
/// remote, when it points at github.com.
pub fn read_github_owner(dir: &Path) -> Option<String> {
    let git_dir = find_git_dir(dir)?;
    let config = fs::read_to_string(git_dir.join("config")).ok()?;
    github_owner_from_config(&config)
}

fn github_owner_from_config(config: &str) -> Option<String> {
    let mut in_origin = false;
    for raw in config.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_origin = line.eq_ignore_ascii_case("[remote \"origin\"]");
            continue;
        }
        if !in_origin {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("url") {
            let value = value.trim().trim_matches('"');
            if let Some(owner) = github_owner_from_url(value) {
                return Some(owner);
            }
        }
    }
    None
}

/// Extract the owner from a GitHub remote URL (`https://`, `ssh://`,
/// `git@github.com:owner/repo.git`, ...). Other hosts give `None`.
pub fn github_owner_from_url(url: &str) -> Option<String> {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_suffix(".git").unwrap_or(url);
    let (host, path) = if let Some((_, rest)) = url.split_once("://") {
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit('@').next().unwrap_or(authority);
        let host = host.split(':').next().unwrap_or(host);
        (host, path)
    } else {
        let (authority, path) = url.split_once(':')?;
        let host = authority.rsplit('@').next().unwrap_or(authority);
        (host, path)
    };
    if !host.eq_ignore_ascii_case("github.com") && !host.eq_ignore_ascii_case("www.github.com") {
        return None;
    }
    let owner = path.split('/').find(|segment| !segment.is_empty())?;
    let valid = owner
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    valid.then(|| owner.to_owned())
}

fn find_git_dir(dir: &Path) -> Option<PathBuf> {
    let mut current = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    loop {
        let dot_git = current.join(".git");
        if let Ok(metadata) = fs::metadata(&dot_git) {
            if metadata.is_dir() {
                return Some(dot_git);
            }
            let content = fs::read_to_string(&dot_git).ok()?;
            let target = content.trim().strip_prefix("gitdir:")?.trim();
            if target.is_empty() {
                return None;
            }
            let target = PathBuf::from(target);
            return Some(if target.is_absolute() {
                target
            } else {
                current.join(target)
            });
        }
        if !current.pop() {
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("nsh-peno-git-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_branch_from_head() {
        let dir = temp_dir("branch");
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::write(dir.join(".git/HEAD"), "ref: refs/heads/feature/composer\n").unwrap();
        let nested = dir.join("src/ui");
        fs::create_dir_all(&nested).unwrap();
        assert_eq!(
            read_checkout(&nested),
            Some(GitCheckout::Branch("feature/composer".to_owned()))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_detached_short_hash() {
        let dir = temp_dir("detached");
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::write(
            dir.join(".git/HEAD"),
            "0123456789abcdef0123456789abcdef01234567\n",
        )
        .unwrap();
        assert_eq!(
            read_checkout(&dir),
            Some(GitCheckout::Detached("0123456".to_owned()))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_github_remote_owners() {
        assert_eq!(
            github_owner_from_url("https://github.com/makecindy/cindy.git").as_deref(),
            Some("makecindy")
        );
        assert_eq!(
            github_owner_from_url("git@github.com:acme/widgets.git").as_deref(),
            Some("acme")
        );
        assert_eq!(
            github_owner_from_url("ssh://git@github.com/org/repo").as_deref(),
            Some("org")
        );
        assert_eq!(
            github_owner_from_url("https://gitlab.com/org/repo.git"),
            None
        );
        assert_eq!(
            github_owner_from_url("https://github.com/bad%20owner/repo"),
            None
        );
        let config = r#"[remote "upstream"]
    url = https://github.com/other/repo.git
[remote "origin"]
    url = git@github.com:my-org/my-repo.git
"#;
        assert_eq!(github_owner_from_config(config).as_deref(), Some("my-org"));
    }

    #[test]
    fn follows_gitdir_pointer_for_worktrees() {
        let root = temp_dir("worktree");
        let repo = root.join("repo/.git/worktrees/wt");
        let work = root.join("wt");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(&work).unwrap();
        fs::write(repo.join("HEAD"), "ref: refs/heads/wt-branch\n").unwrap();
        fs::write(work.join(".git"), "gitdir: ../repo/.git/worktrees/wt\n").unwrap();
        assert_eq!(
            read_checkout(&work),
            Some(GitCheckout::Branch("wt-branch".to_owned()))
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn non_repo_returns_none() {
        let dir = temp_dir("none");
        // A temp dir under /tmp is not inside a git repo on CI/dev machines.
        assert_eq!(read_checkout(&dir), None);
        let _ = fs::remove_dir_all(&dir);
    }
}
