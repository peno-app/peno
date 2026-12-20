//! Interface language: English and Simplified Chinese, or follow the system.

use nsh_core::platform::Locale;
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

/// A type used only to ask whether a reactive runtime is available.
#[derive(Default)]
struct RuntimeProbe;

/// Whether the interface is showing Simplified Chinese.
pub fn chinese() -> bool {
    // Model-only code paths (unit tests) run without an engine environment;
    // they keep English, the default.
    if nsh_core::element::try_global::<RuntimeProbe>().is_none() {
        return false;
    }
    locale().as_str().starts_with("zh")
}

/// The text in the active interface language.
pub fn tr(en: &'static str, zh: &'static str) -> String {
    if chinese() {
        zh.to_owned()
    } else {
        en.to_owned()
    }
}

/// Apply a language preference to the surface.
pub fn apply_language(preference: LanguagePreference) {
    nsh_core::i18n::set_locale(preference.locale());
}
