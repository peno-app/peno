//! Minimal daemon-side localization helpers. The desktop UI keeps its own
//! interface language; daemon notices default to English.

pub use peno_daemon_api::i18n::{LanguagePreference, apply_language, chinese, tr};

pub fn process_labels() -> peno_chat_presentation::ProcessLabels {
    peno_chat_presentation::ProcessLabels { chinese: chinese() }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ResetLanguage;

    impl Drop for ResetLanguage {
        fn drop(&mut self) {
            apply_language(LanguagePreference::Auto);
            crate::compat::set_data_dir(None);
        }
    }

    #[test]
    fn chinese_preference_drives_tr_and_process_labels() {
        let _reset = ResetLanguage;
        apply_language(LanguagePreference::Chinese);
        assert!(chinese());
        assert_eq!(tr("Cancel", "取消"), "取消");
        assert!(process_labels().chinese);

        apply_language(LanguagePreference::English);
        assert!(!chinese());
        assert_eq!(tr("Cancel", "取消"), "Cancel");
        assert!(!process_labels().chinese);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn persisted_language_applies_when_store_loads() {
        let _reset = ResetLanguage;
        apply_language(LanguagePreference::English);
        let dir = tempfile::tempdir().expect("temp dir");
        let state = crate::state::persist::PersistedState {
            language: Some("zh".to_owned()),
            ..Default::default()
        };
        crate::state::persist::save_to(dir.path(), &state).unwrap();

        tokio::task::LocalSet::new()
            .run_until(async {
                crate::compat::set_data_dir(Some(dir.path().to_path_buf()));
                let store = crate::state::Store::new();
                assert_eq!(
                    store.language_signal().get_untracked(),
                    LanguagePreference::Chinese
                );
                assert!(chinese());
                assert_eq!(tr("Cancel", "取消"), "取消");
            })
            .await;
    }
}
