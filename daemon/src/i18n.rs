//! Minimal daemon-side localization helpers. The desktop UI keeps its own
//! interface language; daemon notices default to English.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguagePreference {
    Auto,
    English,
    Chinese,
}

impl LanguagePreference {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::English => "en",
            Self::Chinese => "zh",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "auto" => Some(Self::Auto),
            "en" => Some(Self::English),
            "zh" => Some(Self::Chinese),
            _ => None,
        }
    }
}

use std::sync::atomic::{AtomicU8, Ordering};

static CURRENT_LANGUAGE: AtomicU8 = AtomicU8::new(0);

fn encode(preference: LanguagePreference) -> u8 {
    match preference {
        LanguagePreference::Auto => 0,
        LanguagePreference::English => 1,
        LanguagePreference::Chinese => 2,
    }
}

fn current_preference() -> LanguagePreference {
    match CURRENT_LANGUAGE.load(Ordering::Relaxed) {
        1 => LanguagePreference::English,
        2 => LanguagePreference::Chinese,
        _ => LanguagePreference::Auto,
    }
}

fn locale_is_chinese(locale: &str) -> bool {
    let normalized = locale.trim().to_ascii_lowercase();
    !normalized.is_empty()
        && normalized != "c"
        && normalized != "posix"
        && normalized.starts_with("zh")
}

pub(crate) fn resolve_chinese(preference: LanguagePreference, locale: Option<&str>) -> bool {
    match preference {
        LanguagePreference::English => false,
        LanguagePreference::Chinese => true,
        LanguagePreference::Auto => locale.is_some_and(locale_is_chinese),
    }
}

fn system_locale() -> Option<String> {
    for key in ["LC_ALL", "LANG"] {
        if let Ok(value) = std::env::var(key)
            && !value.trim().is_empty()
        {
            let trimmed = value.trim();
            if !trimmed.eq_ignore_ascii_case("c") && !trimmed.eq_ignore_ascii_case("posix") {
                return Some(value);
            }
        }
    }
    None
}

pub fn chinese() -> bool {
    resolve_chinese(current_preference(), system_locale().as_deref())
}

pub fn tr(en: &'static str, zh: &'static str) -> String {
    if chinese() {
        zh.to_owned()
    } else {
        en.to_owned()
    }
}

pub fn apply_language(preference: LanguagePreference) {
    CURRENT_LANGUAGE.store(encode(preference), Ordering::Relaxed);
}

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

    #[test]
    fn auto_preference_resolves_chinese_locales() {
        assert!(resolve_chinese(
            LanguagePreference::Auto,
            Some("zh_CN.UTF-8")
        ));
        assert!(resolve_chinese(
            LanguagePreference::Auto,
            Some("zh-Hant-TW")
        ));
        assert!(!resolve_chinese(
            LanguagePreference::Auto,
            Some("en_US.UTF-8")
        ));
        assert!(!resolve_chinese(LanguagePreference::Auto, Some("C")));
        assert!(!resolve_chinese(LanguagePreference::Auto, Some("POSIX")));
        assert!(!resolve_chinese(LanguagePreference::Auto, None));
        assert!(resolve_chinese(LanguagePreference::Chinese, Some("en_US")));
        assert!(!resolve_chinese(LanguagePreference::English, Some("zh_CN")));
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
