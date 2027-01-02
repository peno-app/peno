//! Bookkeeping for the model-switch dividers in a session's timeline.
//!
//! Timelines are rebuilt from provider transcripts, which know nothing about
//! these dividers, so each one is saved with an anchor to the user message
//! below it.

use serde::{Deserialize, Serialize};

use crate::agent::events::ModelInfo;
use crate::agent::reducer::{Item, Reducer};

/// How far a transcript timestamp may drift from the daemon's send time.
const ANCHOR_TOLERANCE_MS: u64 = 60_000;
/// Tighter bound when the text differs (a CLI may rewrite what it was sent).
const TIME_ONLY_TOLERANCE_MS: u64 = 5_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelLog {
    /// Model of the last sent message, set once the user picks another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub switched_from: Option<ModelInfo>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dividers: Vec<ModelDivider>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelDivider {
    pub from: String,
    pub to: String,
    /// Hash of the anchoring user message's text.
    pub text_hash: u64,
    /// Earlier user messages with the same text.
    pub nth: usize,
    pub at_ms: u64,
}

impl ModelLog {
    pub fn is_empty(&self) -> bool {
        self.switched_from.is_none() && self.dividers.is_empty()
    }

    /// Remember the model in use before a switch; later switches keep the first.
    pub fn switching_from(&mut self, model: ModelInfo) {
        self.switched_from.get_or_insert(model);
    }

    /// A message is being sent with `model`: returns the divider to show above it.
    pub fn take_divider(
        &mut self,
        model: Option<&ModelInfo>,
        text: &str,
        nth: usize,
        at_ms: u64,
    ) -> Option<ModelDivider> {
        let from = self.switched_from.take()?;
        let model = model.filter(|model| !model.same_model(&from))?;
        let divider = ModelDivider {
            from: display_name(&from),
            to: display_name(model),
            text_hash: text_hash(text),
            nth,
            at_ms,
        };
        self.dividers.push(divider.clone());
        Some(divider)
    }
}

fn display_name(model: &ModelInfo) -> String {
    if model.name.is_empty() {
        model.id.clone()
    } else {
        model.name.clone()
    }
}

/// FNV-1a: saved hashes must stay comparable across builds.
pub fn text_hash(text: &str) -> u64 {
    text.trim()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

/// Put saved dividers back into a replayed transcript. A divider whose message
/// cannot be found is left out.
pub fn restore_dividers(items: &mut Vec<Item>, reducer: &mut Reducer, dividers: &[ModelDivider]) {
    for divider in dividers {
        let matches: Vec<(usize, Option<u64>)> = items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| match item {
                Item::User {
                    text,
                    created_at_ms,
                    ..
                } if text_hash(text) == divider.text_hash => Some((index, *created_at_ms)),
                _ => None,
            })
            .collect();
        let index = if matches.iter().any(|(_, at)| at.is_some()) {
            matches
                .iter()
                .filter_map(|(index, at)| Some((*index, at.as_ref()?.abs_diff(divider.at_ms))))
                .filter(|(_, drift)| *drift <= ANCHOR_TOLERANCE_MS)
                .min_by_key(|(_, drift)| *drift)
                .map(|(index, _)| index)
        } else {
            matches.get(divider.nth).map(|(index, _)| *index)
        };
        let index = index.or_else(|| {
            items
                .iter()
                .enumerate()
                .filter_map(|(index, item)| match item {
                    Item::User { created_at_ms, .. } => {
                        Some((index, created_at_ms.as_ref()?.abs_diff(divider.at_ms)))
                    }
                    _ => None,
                })
                .filter(|(_, drift)| *drift <= TIME_ONLY_TOLERANCE_MS)
                .min_by_key(|(_, drift)| *drift)
                .map(|(index, _)| index)
        });
        if let Some(index) = index {
            let item = reducer.model_switch_item(divider.from.clone(), divider.to.clone());
            items.insert(index, item);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str) -> ModelInfo {
        ModelInfo::from_observed(id.to_owned())
    }

    fn user(id: u64, text: &str, at: Option<u64>) -> Item {
        Item::User {
            id,
            text: text.to_owned(),
            attachments: Vec::new(),
            created_at_ms: at,
        }
    }

    fn positions(items: &[Item]) -> Vec<usize> {
        items
            .iter()
            .enumerate()
            .filter(|(_, item)| matches!(item, Item::ModelSwitch { .. }))
            .map(|(index, _)| index)
            .collect()
    }

    #[test]
    fn switches_collapse_and_switching_back_shows_nothing() {
        let mut log = ModelLog::default();
        log.switching_from(model("a"));
        log.switching_from(model("b"));
        let divider = log.take_divider(Some(&model("c")), "hi", 0, 1).unwrap();
        assert_eq!((divider.from.as_str(), divider.to.as_str()), ("a", "c"));
        log.switching_from(model("c"));
        log.switching_from(model("a"));
        assert!(log.take_divider(Some(&model("c")), "hi", 1, 2).is_none());
        assert_eq!(log.dividers.len(), 1);
    }

    #[test]
    fn restores_by_timestamp_or_occurrence_and_drops_unmatched() {
        let mut log = ModelLog::default();
        log.switching_from(model("a"));
        log.take_divider(Some(&model("b")), "go", 1, 500_000);

        let mut timed = vec![user(1, "go", Some(1_000)), user(2, "go", Some(501_000))];
        restore_dividers(&mut timed, &mut Reducer::new(), &log.dividers);
        assert_eq!(positions(&timed), [1]);

        let mut untimed = vec![user(1, "go", None), user(2, "go", None)];
        restore_dividers(&mut untimed, &mut Reducer::new(), &log.dividers);
        assert_eq!(positions(&untimed), [1]);

        let mut other = vec![user(1, "go", Some(1_000)), user(2, "else", None)];
        restore_dividers(&mut other, &mut Reducer::new(), &log.dividers);
        assert!(positions(&other).is_empty());

        let mut rewritten = vec![user(1, "go\n@file", Some(500_400))];
        restore_dividers(&mut rewritten, &mut Reducer::new(), &log.dividers);
        assert_eq!(positions(&rewritten), [0]);
    }
}
