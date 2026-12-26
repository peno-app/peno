//! Mobile voice recognition language preference (local to the phone).

use std::sync::Mutex;

use nsh_core::platform::Locale;
use nsh_core::prelude::*;
use nsh_core::storage::Storage;
use peno_chat_presentation::speech::{SpeechLanguage, normalize_system_tag};

const STORAGE_KEY: &str = "voice_recognition_lang_v1";
/// System locale captured before any interface override.
static SYSTEM_LOCALE: std::sync::OnceLock<Mutex<Option<String>>> = std::sync::OnceLock::new();

fn capture_slot() -> &'static Mutex<Option<String>> {
    SYSTEM_LOCALE.get_or_init(|| Mutex::new(None))
}

pub fn capture_system_locale_early() {
    if try_os().is_none() {
        return;
    }
    let tag = locale_settings().languages.first().as_str().to_owned();
    if let Ok(mut slot) = capture_slot().lock()
        && slot.is_none()
    {
        *slot = Some(tag);
    }
}

pub fn system_language_tag() -> String {
    if try_os().is_none() {
        return "zh-CN".into();
    }
    if let Ok(slot) = capture_slot().lock()
        && let Some(tag) = slot.as_ref()
    {
        return tag.clone();
    }
    normalize_system_tag(locale_settings().languages.first().as_str())
}

pub fn load() -> SpeechLanguage {
    #[cfg(test)]
    if let Ok(slot) = TEST_STORE.lock()
        && let Some(value) = slot.as_ref()
    {
        return SpeechLanguage::from_name(value);
    }
    if try_os().is_none() {
        return SpeechLanguage::System;
    }
    Storage::get_item(STORAGE_KEY)
        .map(|s| SpeechLanguage::from_name(&s))
        .unwrap_or(SpeechLanguage::System)
}

pub fn save(pref: SpeechLanguage) {
    #[cfg(test)]
    if let Ok(mut slot) = TEST_STORE.lock() {
        *slot = Some(pref.as_str().to_owned());
        return;
    }
    if try_os().is_none() {
        return;
    }
    if pref == SpeechLanguage::System {
        Storage::remove_item(STORAGE_KEY);
    } else {
        let _ = Storage::set_item(STORAGE_KEY, pref.as_str());
    }
}

pub fn effective_tag(pref: SpeechLanguage) -> String {
    let tag = pref.resolve(&system_language_tag());
    // Some recognizers prefer canonical tags without region variants for zh.
    if Locale::parse(&tag).is_some() {
        tag
    } else {
        normalize_system_tag("zh-CN")
    }
}

#[cfg(test)]
static TEST_STORE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

#[cfg(test)]
pub fn reset_for_tests() {
    if let Ok(mut slot) = TEST_STORE.lock() {
        *slot = None;
    }
}
