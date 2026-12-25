//! A directory is one logical update, even when it spans several reliable frames.
use super::{MAX_FRAME_BYTES, Problem, Update, View};

const MAX_DIRECTORY_FRAMES: usize = 512;

fn size(value: &impl serde::Serialize) -> usize {
    serde_json::to_vec(value)
        .expect("serialize directory data")
        .len()
}

impl Update {
    /// Split only on row boundaries. The first frame owns the shared agent catalog.
    pub fn into_frames(mut self) -> Result<Vec<Self>, Problem> {
        let View::Workspaces {
            active,
            workspaces,
            capabilities,
            ..
        } = &mut self.view
        else {
            return Ok(vec![self]);
        };
        let groups = std::mem::take(workspaces);
        let continuation = Self {
            reply: self.reply,
            view: View::Workspaces {
                active: *active,
                workspaces: vec![],
                agent: None,
                agents: vec![],
                agent_icons: Default::default(),
                capabilities: *capabilities,
                more: false,
            },
        };
        // `false` is one byte longer than `true`. Charge it for every envelope.
        let mut remaining = MAX_FRAME_BYTES
            .checked_sub(size(&self))
            .ok_or(Problem::Unavailable)?;
        let capacity = MAX_FRAME_BYTES - size(&continuation);
        let mut frames = Vec::new();
        for mut group in groups {
            let mut rows = std::mem::take(&mut group.sessions).into_iter().peekable();
            let header = size(&group) + 1;
            loop {
                let first = rows.peek().map_or(0, |row| size(row) + 1);
                if header + first > remaining {
                    if header + first > capacity || frames.len() + 1 >= MAX_DIRECTORY_FRAMES {
                        return Err(Problem::Unavailable);
                    }
                    if let View::Workspaces { more, .. } = &mut self.view {
                        *more = true;
                    }
                    frames.push(self);
                    self = continuation.clone();
                    remaining = capacity;
                }
                remaining -= header;
                let mut part = group.clone();
                while let Some(row) = rows.peek() {
                    let cost = size(row) + 1;
                    if cost > remaining {
                        break;
                    }
                    remaining -= cost;
                    part.sessions.push(rows.next().unwrap());
                }
                if let View::Workspaces { workspaces, .. } = &mut self.view {
                    workspaces.push(part);
                }
                if rows.peek().is_none() {
                    break;
                }
            }
        }
        frames.push(self);
        Ok(frames)
    }
}

/// Owned by the link, never by a recycled folder or an outstanding UI command.
#[derive(Default)]
pub struct DirectoryReceiver {
    pending: Option<Update>,
    frames: usize,
}

impl DirectoryReceiver {
    pub fn push(&mut self, next: Update) -> Result<Option<Update>, Problem> {
        let Some(pending) = &mut self.pending else {
            if matches!(next.view, View::Workspaces { more: true, .. }) {
                self.pending = Some(next);
                self.frames = 1;
                return Ok(None);
            }
            return Ok(Some(next));
        };
        self.frames += 1;
        let View::Workspaces {
            active,
            workspaces,
            more,
            ..
        } = &mut pending.view
        else {
            unreachable!()
        };
        let View::Workspaces {
            active: id,
            workspaces: parts,
            more: continuing,
            ..
        } = next.view
        else {
            return Err(Problem::Stale);
        };
        if next.reply != pending.reply
            || id != *active
            || parts.is_empty()
            || self.frames > MAX_DIRECTORY_FRAMES
        {
            return Err(Problem::Stale);
        }
        for part in parts {
            if let Some(last) = workspaces.last_mut().filter(|w| w.id == part.id) {
                last.sessions.extend(part.sessions);
            } else {
                workspaces.push(part);
            }
        }
        *more = continuing;
        Ok(if continuing {
            None
        } else {
            self.pending.take()
        })
    }
}
