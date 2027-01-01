//! Settings window state and commands.

use nsh_core::element::computed;
use nsh_core::prelude::*;
use peno_chat_presentation::speech::{SPEECH_LANGUAGE_OPTIONS, SpeechLanguage};
use peno_daemon_api::proxy::{ProxyUrlError, normalize_bypass_rules, normalize_proxy_url};

use super::store;
use crate::i18n::{LanguagePreference, tr};
use crate::state::{FollowUpBehavior, SettingsTab, ThemePreference};

/// One speech recognition language choice.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SpeechOption {
    /// Stored value.
    pub value: String,
    /// Label in the interface language.
    pub label: String,
}

/// What the settings window shows.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SettingsState {
    /// The window is open.
    pub open: bool,
    /// `general`, `appearance`, `agents`, `advanced` or `about`.
    pub tab: String,
    /// `system`, `light` or `dark`.
    pub theme: String,
    /// `auto`, `en` or `zh`.
    pub language: String,
    /// Selected speech recognition language.
    pub speech_language: String,
    /// Speech recognition languages.
    pub speech_options: Vec<SpeechOption>,
    /// Refine session titles with AI.
    pub auto_title_summary: bool,
    /// `queue` or `steer`.
    pub follow_up: String,
    /// Saved HTTP proxy.
    pub http_proxy: String,
    /// Saved proxy bypass rules.
    pub http_proxy_bypass: String,
}

fn tab_name(tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::General => "general",
        SettingsTab::Appearance => "appearance",
        SettingsTab::Agents => "agents",
        SettingsTab::Advanced => "advanced",
        SettingsTab::About => "about",
    }
}

fn tab_from(name: &str) -> Option<SettingsTab> {
    Some(match name {
        "general" => SettingsTab::General,
        "appearance" => SettingsTab::Appearance,
        "agents" => SettingsTab::Agents,
        "advanced" => SettingsTab::Advanced,
        "about" => SettingsTab::About,
        _ => return None,
    })
}

fn proxy_error_message(code: ProxyUrlError) -> String {
    match code {
        ProxyUrlError::TooLong => tr("Proxy URL is too long.", "代理地址过长。"),
        ProxyUrlError::Invalid => tr("Enter a valid proxy URL.", "请输入有效的代理地址。"),
        ProxyUrlError::UnsupportedProtocol => tr(
            "Use an http, https, socks, socks4, or socks5 proxy URL.",
            "请使用 http、https、socks、socks4 或 socks5 代理地址。",
        ),
        ProxyUrlError::MissingHost => tr(
            "Enter a host name or IP address.",
            "请输入主机名或 IP 地址。",
        ),
    }
}

/// Settings state and commands.
#[module]
pub struct Settings;

#[module]
impl Settings {
    /// The settings window's live state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<SettingsState> {
        let store = store();
        computed(move || SettingsState {
            open: store.settings_open_signal().get(),
            tab: tab_name(store.settings_tab_signal().get()).to_owned(),
            theme: store.theme_signal().get().as_str().to_owned(),
            language: store.language_signal().get().as_str().to_owned(),
            speech_language: store.voice_language_signal().get().as_str().to_owned(),
            speech_options: SPEECH_LANGUAGE_OPTIONS
                .iter()
                .map(|lang| SpeechOption {
                    value: lang.as_str().to_owned(),
                    label: tr(lang.label_en(), lang.label_zh()),
                })
                .collect(),
            auto_title_summary: store.auto_title_summary_signal().get(),
            follow_up: match store.follow_up_behavior_signal().get() {
                FollowUpBehavior::Queue => "queue",
                FollowUpBehavior::Steer => "steer",
            }
            .to_owned(),
            http_proxy: store.http_proxy_signal().get(),
            http_proxy_bypass: store.http_proxy_bypass_signal().get(),
        })
    }

    /// Closes the settings window.
    pub fn close(_cx: &mut ModuleCx) {
        store().close_settings();
    }

    /// Shows a settings tab.
    pub fn set_tab(tab: String, _cx: &mut ModuleCx) {
        if let Some(tab) = tab_from(&tab) {
            store().set_settings_tab(tab);
            if tab == SettingsTab::About {
                store().refresh_update_access();
            }
        }
    }

    /// Chooses the appearance.
    pub fn set_theme(theme: String, _cx: &mut ModuleCx) {
        if let Some(theme) = ThemePreference::from_name(&theme) {
            store().set_theme(theme);
        }
    }

    /// Chooses the interface language.
    pub fn set_language(language: String, _cx: &mut ModuleCx) {
        if let Some(language) = LanguagePreference::from_name(&language) {
            store().set_language(language);
        }
    }

    /// Chooses the speech recognition language.
    pub fn set_speech_language(language: String, _cx: &mut ModuleCx) {
        store().set_voice_language(SpeechLanguage::from_name(&language));
    }

    /// Turns AI session titles on or off.
    pub fn set_auto_title_summary(enabled: bool, _cx: &mut ModuleCx) {
        store().set_auto_title_summary(enabled);
    }

    /// `queue` or `steer`.
    pub fn set_follow_up(behavior: String, _cx: &mut ModuleCx) {
        store().set_follow_up_behavior(match behavior.as_str() {
            "steer" => FollowUpBehavior::Steer,
            _ => FollowUpBehavior::Queue,
        });
    }

    /// Validates and saves the proxy; resolves with the normalized URL, or
    /// rejects with a message in the interface language.
    pub fn set_http_proxy(value: String, _cx: &mut ModuleCx) -> Result<(), String> {
        let store = store();
        let normalized = normalize_proxy_url(&value).map_err(proxy_error_message)?;
        if store.http_proxy_signal().get_untracked() != normalized {
            store.set_http_proxy(normalized);
        }
        Ok(())
    }

    /// Normalizes a proxy URL for display; the input itself when invalid.
    pub fn normalize_http_proxy(value: String) -> String {
        normalize_proxy_url(&value).unwrap_or(value)
    }

    /// Normalizes and saves the bypass rules; returns what was saved.
    pub fn set_http_proxy_bypass(value: String, _cx: &mut ModuleCx) -> String {
        let store = store();
        let normalized = normalize_bypass_rules(&value);
        if store.http_proxy_bypass_signal().get_untracked() != normalized {
            store.set_http_proxy_bypass(normalized.clone());
        }
        normalized
    }
}
