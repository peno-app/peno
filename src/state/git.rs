//! Read the current checkout (branch or detached commit) of a workspace
//! without spawning `git`.
//!
//! Mirrors the approach used by Crush and Orca: walk up from the workspace to
//! the nearest `.git` directory (or `gitdir:` pointer used by worktrees and
//! submodules) and read its small `HEAD` file. It is cheap enough to refresh
//! on workspace switches, window focus and turn completion rather than every
//! frame.

use crate::i18n::tr;
use std::fs;
use std::path::{Path, PathBuf};

/// What the workspace's `HEAD` currently points at.
#[derive(Debug, Clone, PartialEq, Eq)]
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
                format!("{} · {} {short}", tr("Detached HEAD", "分离 HEAD"), tr("commit", "提交"))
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
    let is_hash = (7..=64).contains(&head.len())
        && head.chars().all(|c| c.is_ascii_hexdigit());
    is_hash.then(|| GitCheckout::Detached(head.chars().take(7).collect()))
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
        let dir = std::env::temp_dir().join(format!(
            "nsh-agent-ide-git-{tag}-{}-{nanos}",
            std::process::id()
        ));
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
