//! Git state re-exported from `peno-daemon-api`, plus the daemon-local
//! localized checkout tooltip.

pub use peno_daemon_api::state::git::{
    BranchBlocker, BranchChoices, BranchEnvironment, BranchRow, BranchSwitchError, BranchTarget,
    GitCheckout, GitOperation, WorktreeStatus, branch_choices, github_owner_from_url,
    is_valid_branch_name, load_branch_environment, read_checkout, read_github_owner, switch_branch,
};

/// Localized tooltip description for a checkout.
pub trait GitCheckoutExt {
    fn description(&self) -> String;
}

impl GitCheckoutExt for GitCheckout {
    fn description(&self) -> String {
        self.description_with(crate::i18n::tr)
    }
}
