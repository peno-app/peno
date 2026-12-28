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

pub(crate) fn sign_in_instructions() -> String {
    if cfg!(windows) {
        tr(
            "To sign in, run in PowerShell:",
            "如需登录，请在 PowerShell 中运行：",
        )
    } else {
        tr("To sign in, run in Terminal:", "如需登录，请在终端运行：")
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

pub(crate) fn use_default_model() -> String {
    tr("Use default model", "使用默认模型")
}

pub(crate) fn loading_usage() -> String {
    tr("Loading usage…", "正在读取用量…")
}

pub(crate) fn search_result_count(count: usize) -> String {
    if chinese() {
        format!("{count} 条结果")
    } else if count == 1 {
        "1 result".to_owned()
    } else {
        format!("{count} results")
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
}
