//! Desktop voice recognition language preference (stored locally on this computer).

use nsh_core::prelude::*;
use nsh_core::storage::Storage;
use peno_chat_presentation::speech::{SpeechLanguage, normalize_system_tag};

const STORAGE_KEY: &str = "voice_recognition_lang_v1";

thread_local! {
    static SYSTEM_LOCALE_CAPTURED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Called before any interface-locale override runs so `System` reads the OS language.
pub fn capture_system_locale_early() {
    if try_os().is_none() {
        return;
    }
    let tag = locale_settings().languages.first().as_str().to_owned();
    SYSTEM_LOCALE_CAPTURED.with(|slot| {
        if slot.borrow().is_none() {
            *slot.borrow_mut() = Some(tag);
        }
    });
}

pub fn system_language_tag() -> String {
    if try_os().is_none() {
        return "zh-CN".into();
    }
    if let Some(tag) = SYSTEM_LOCALE_CAPTURED.with(|slot| slot.borrow().clone()) {
        return tag;
    }
    locale_settings().languages.first().as_str().to_owned()
}

pub fn load() -> SpeechLanguage {
    if try_os().is_none() {
        return SpeechLanguage::System;
    }
    Storage::get_item(STORAGE_KEY)
        .map(|s| SpeechLanguage::from_name(&s))
        .unwrap_or(SpeechLanguage::System)
}

pub fn save(pref: SpeechLanguage) {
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
    normalize_system_tag(&pref.resolve(&system_language_tag()))
}
