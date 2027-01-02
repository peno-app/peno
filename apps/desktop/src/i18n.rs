//! Interface language: English and Simplified Chinese, or follow the system.

use nsh_core::platform::{Locale, Os};
use nsh_core::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguagePreference {
    Auto,
    English,
    Chinese,
}

impl LanguagePreference {
    pub fn as_str(self) -> &'static str {
        match self {
            LanguagePreference::Auto => "auto",
            LanguagePreference::English => "en",
            LanguagePreference::Chinese => "zh",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "auto" => Some(LanguagePreference::Auto),
            "en" => Some(LanguagePreference::English),
            "zh" => Some(LanguagePreference::Chinese),
            _ => None,
        }
    }

    pub fn locale(self) -> Option<Locale> {
        match self {
            LanguagePreference::Auto => None,
            LanguagePreference::English => Some(Locale::parse("en").unwrap_or(Locale::EN_US)),
            LanguagePreference::Chinese => Some(Locale::parse("zh-CN").unwrap_or(Locale::EN_US)),
        }
    }
}

/// Whether the interface is showing Simplified Chinese.
pub fn chinese() -> bool {
    // Model-only code paths (unit tests) run without an engine environment;
    // they keep English, the default. `try_os` is a cheap probe for it.
    if try_os().is_none() {
        return false;
    }
    locale().as_str().starts_with("zh")
}

pub(crate) fn process_labels() -> peno_chat_presentation::ProcessLabels {
    peno_chat_presentation::ProcessLabels { chinese: chinese() }
}

/// The text in the active interface language.
pub fn tr(en: &'static str, zh: &'static str) -> String {
    if chinese() {
        zh.to_owned()
    } else {
        en.to_owned()
    }
}

/// Count + noun in the active language ("1 connected" / "1 台已连接").
pub(crate) fn tr_count(en: &'static str, zh: &'static str, count: usize) -> String {
    if chinese() {
        format!("{count} 台{zh}")
    } else {
        format!("{count} {en}")
    }
}

/// Relative time such as "5m ago" / "5分钟前".
pub(crate) fn tr_ago(en_unit: &'static str, zh_unit: &'static str, count: u64) -> String {
    if chinese() {
        format!("{count}{zh_unit}前")
    } else {
        format!("{count}{en_unit} ago")
    }
}

/// Platform-appropriate label for revealing a workspace folder in the
/// system file manager: (English, Chinese).
pub fn reveal_label_en_zh(os: Option<Os>) -> (&'static str, &'static str) {
    match os {
        Some(Os::Windows) => ("Reveal in Explorer", "在资源管理器中显示"),
        Some(Os::Linux) => ("Show in File Manager", "在文件管理器中显示"),
        _ => ("Reveal in Finder", "在访达中打开"),
    }
}

/// Apply a language preference to the surface.
pub fn apply_language(preference: LanguagePreference) {
    nsh_core::i18n::set_locale(preference.locale());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reveal_label_follows_platform() {
        assert_eq!(
            reveal_label_en_zh(Some(Os::MacOs)),
            ("Reveal in Finder", "在访达中打开")
        );
        assert_eq!(
            reveal_label_en_zh(Some(Os::Windows)),
            ("Reveal in Explorer", "在资源管理器中显示")
        );
        assert_eq!(
            reveal_label_en_zh(Some(Os::Linux)),
            ("Show in File Manager", "在文件管理器中显示")
        );
        assert_eq!(
            reveal_label_en_zh(Some(Os::Ios)),
            ("Reveal in Finder", "在访达中打开")
        );
    }

    fn placeholders(value: &str) -> std::collections::BTreeSet<String> {
        let mut found = std::collections::BTreeSet::new();
        let mut rest = value;
        while let Some(start) = rest.find("%{") {
            let Some(end) = rest[start..].find('}') else {
                break;
            };
            found.insert(rest[start + 2..start + end].to_owned());
            rest = &rest[start + end + 1..];
        }
        found
    }

    #[test]
    fn tsx_locale_catalogs_are_in_sync() {
        let en: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(include_str!("../locales/en.json")).unwrap();
        let zh: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(include_str!("../locales/zh-CN.json")).unwrap();
        assert_eq!(en.keys().collect::<Vec<_>>(), zh.keys().collect::<Vec<_>>());
        for (key, value) in &en {
            let en_text = value.as_str().unwrap_or_else(|| panic!("{key}: string"));
            let zh_text = zh[key].as_str().unwrap_or_else(|| panic!("{key}: string"));
            assert!(
                !en_text.trim().is_empty() && !zh_text.trim().is_empty(),
                "{key}"
            );
            assert_eq!(placeholders(en_text), placeholders(zh_text), "{key}");
        }
    }

    #[test]
    fn every_tsx_translation_key_exists_in_both_catalogs() {
        let en: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(include_str!("../locales/en.json")).unwrap();
        let zh: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(include_str!("../locales/zh-CN.json")).unwrap();
        let mut seen = 0usize;
        for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/app"))
            .unwrap()
            .flatten()
        {
            let mut stack = vec![entry.path()];
            while let Some(path) = stack.pop() {
                if path.is_dir() {
                    stack.extend(std::fs::read_dir(path).unwrap().flatten().map(|e| e.path()));
                } else if matches!(
                    path.extension().and_then(|ext| ext.to_str()),
                    Some("ts" | "tsx")
                ) {
                    let source = std::fs::read_to_string(&path).unwrap();
                    for line in source.lines() {
                        for (index, _) in line.match_indices("t(\"") {
                            let before = line[..index].chars().next_back();
                            if before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
                                continue;
                            }
                            let key = line[index + 3..].split('"').next().unwrap();
                            if key.is_empty()
                                || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                            {
                                continue;
                            }
                            assert!(
                                en.contains_key(key) && zh.contains_key(key),
                                "missing key {key} in {}",
                                path.display()
                            );
                            seen += 1;
                        }
                    }
                }
            }
        }
        assert!(seen > 400, "expected migrated UI strings, found {seen}");
    }
}
