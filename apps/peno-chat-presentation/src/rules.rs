//! Pure option-fallback rules shared by chat clients.

pub fn fallback_model_effort(
    agent_default: Option<String>,
    catalog_selected: Option<String>,
    tracks_model_config: bool,
    is_codex: bool,
    session_selected: impl FnOnce() -> Option<String>,
) -> Option<String> {
    agent_default.or_else(|| {
        if tracks_model_config {
            catalog_selected
        } else if is_codex {
            None
        } else {
            session_selected()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_model_effort_matches_daemon_precedence() {
        assert_eq!(
            fallback_model_effort(
                Some("low".to_owned()),
                Some("high".to_owned()),
                true,
                false,
                || Some("medium".to_owned()),
            ),
            Some("low".to_owned())
        );
        assert_eq!(
            fallback_model_effort(None, Some("high".to_owned()), true, false, || Some(
                "medium".to_owned()
            ),),
            Some("high".to_owned())
        );
        assert_eq!(
            fallback_model_effort(None, Some("high".to_owned()), false, true, || Some(
                "medium".to_owned()
            ),),
            None
        );
        assert_eq!(
            fallback_model_effort(None, None, false, false, || Some("medium".to_owned()),),
            Some("medium".to_owned())
        );
    }
}
