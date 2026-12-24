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

pub fn chinese() -> bool {
    false
}

pub fn tr(en: &'static str, _zh: &'static str) -> String {
    en.to_owned()
}

pub fn apply_language(_preference: LanguagePreference) {}

pub fn process_labels() -> peno_chat_presentation::ProcessLabels {
    peno_chat_presentation::ProcessLabels { chinese: false }
}
