//! Read OpenCode session history.
//!
//! OpenCode 1.x stores sessions in `$XDG_DATA_HOME/opencode/opencode.db`
//! (`~/.local/share/opencode` by default, `OPENCODE_DB` overrides the file)
//! with `session`/`message`/`part` tables; 2.x uses `session_v2` and
//! `session_message` (parts inline in 2.3, in `session_part` from 2.4).
//! Older installs kept JSON files under `storage/{session,message,part}`.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde_json::{Value, json};

use crate::agent::events::AgentEvent;
use crate::agent::opencode::tools;
use crate::agent::provider::{HistoryUsage, LoadedHistory};
use crate::agent::reducer;

type TimedEvent = (AgentEvent, Option<u64>);

struct SessionData {
    events: Vec<TimedEvent>,
    usage: HistoryUsage,
}


mod db;
mod load;
mod parts;
#[cfg(test)]
mod tests;

pub use db::*;
pub use load::*;
use parts::*;

