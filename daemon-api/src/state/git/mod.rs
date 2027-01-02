//! Serializable Git checkout state.

use serde::{Deserialize, Serialize};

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

    /// Human-readable description for the tooltip, using the caller's translator.
    pub fn description_with(&self, tr: impl Fn(&'static str, &'static str) -> String) -> String {
        match self {
            GitCheckout::Branch(name) => format!("{} {name}", tr("Git branch", "Git 分支")),
            GitCheckout::Detached(short) => format!(
                "{} · {} {short}",
                tr("Detached HEAD", "分离 HEAD"),
                tr("commit", "提交")
            ),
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
