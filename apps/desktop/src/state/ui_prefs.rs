//! Client-local desktop UI preferences persisted via NSH Storage.

use nsh_core::prelude::try_os;
use nsh_core::storage::Storage;

use crate::i18n::LanguagePreference;

use super::types::ThemePreference;

const THEME_KEY: &str = "desktop_ui_theme_v1";
const LANGUAGE_KEY: &str = "desktop_ui_language_v1";
const SIDEBAR_WIDTH_KEY: &str = "desktop_sidebar_width_v1";

pub fn load_theme() -> ThemePreference {
    if try_os().is_none() {
        return ThemePreference::System;
    }
    Storage::get_item(THEME_KEY)
        .as_deref()
        .and_then(ThemePreference::from_name)
        .unwrap_or(ThemePreference::System)
}

pub fn save_theme(theme: ThemePreference) {
    if try_os().is_some() {
        let _ = Storage::set_item(THEME_KEY, theme.as_str());
    }
}

pub fn load_language() -> LanguagePreference {
    if try_os().is_none() {
        return LanguagePreference::Auto;
    }
    Storage::get_item(LANGUAGE_KEY)
        .as_deref()
        .and_then(LanguagePreference::from_name)
        .unwrap_or(LanguagePreference::Auto)
}

pub fn save_language(language: LanguagePreference) {
    if try_os().is_some() {
        let _ = Storage::set_item(LANGUAGE_KEY, language.as_str());
    }
}

pub fn load_sidebar_width() -> Option<f32> {
    try_os()?;
    Storage::get_item(SIDEBAR_WIDTH_KEY)
        .and_then(|raw| raw.parse::<f32>().ok())
        .filter(|width| width.is_finite())
}

pub fn save_sidebar_width(width: f32) {
    if try_os().is_some() {
        let _ = Storage::set_item(SIDEBAR_WIDTH_KEY, width.to_string());
    }
}
