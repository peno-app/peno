//! Bot data models and prompt documents.

pub mod model;
pub mod prompt;

pub use model::*;
pub use prompt::*;

pub const SOUL_FILE: &str = "SOUL.md";
pub const MEMORY_FILE: &str = "MEMORY.md";
