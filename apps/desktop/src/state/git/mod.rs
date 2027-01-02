//! Git types and helpers re-exported from `peno-daemon` (including its
//! `env_overrides`-aware Git execution). Branch switching and environment reads
//! for the composer go through daemon RPCs so snapshots stay authoritative.

pub use peno_daemon::state::git::{
    BranchBlocker, BranchChoices, BranchEnvironment, BranchRow, BranchSwitchError, BranchTarget,
    GitOperation, WorktreeStatus, branch_choices, is_valid_branch_name, load_branch_environment,
    read_github_owner, switch_branch,
};
pub use peno_daemon_api::state::git::GitCheckout;
