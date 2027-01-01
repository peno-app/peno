//! Devices / settings screen state and commands for the TSX shell.
//!
//! Rust owns the paired-device list, notification permission, speech preference,
//! alias/device-name dialogs and offline-cache cleanup; TSX only renders.

use super::super::*;
use super::chat;
use crate::chat::devices::Device;
use crate::i18n;
use nsh_core::notifications::NotificationPermission;
use peno_chat_presentation::speech::{SPEECH_LANGUAGE_OPTIONS, SpeechLanguage};

/// One paired desktop card.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct DesktopCardView {
    /// Stable device id.
    pub id: u64,
    /// Row test id (`desktop-<id>`).
    pub test_id: String,
    /// Localized accessibility label for the select button.
    pub accessibility_label: String,
    /// Displayed name.
    pub label: String,
    /// Connection route and status line.
    pub detail: String,
    /// Measured latency in milliseconds, when online.
    pub latency_ms: Option<u32>,
    /// Latency text (`<ms> ms`).
    pub latency_label: String,
    /// Theme token for the latency text.
    pub latency_tone: String,
    /// Whether this is the active desktop.
    pub active: bool,
    /// Whether the active desktop is online.
    pub online: bool,
    /// Whether selection is temporarily blocked.
    pub disabled: bool,
    /// Alias button test id.
    pub alias_test_id: String,
    /// Alias button accessibility label.
    pub alias_accessibility_label: String,
    /// Selection row trailing icon: `check` or `chevron`.
    pub trailing: String,
}

/// One speech-language option.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct VoiceLanguageOption {
    /// Language code (`auto`, `zh-CN`, …).
    pub code: String,
    /// Radio row test id.
    pub test_id: String,
    /// Localized option label.
    pub label: String,
    /// System language tag shown under "System".
    pub system_tag: Option<String>,
    /// Whether this option is selected.
    pub selected: bool,
}

/// The devices / settings screen state.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct DevicesState {
    /// Screen title.
    pub title: String,
    /// "This phone" group title.
    pub this_phone: String,
    /// "Paired computers" group title.
    pub paired_computers: String,
    /// "Approval notifications" group title.
    pub approval_notifications: String,
    /// Version label under About.
    pub version: String,
    /// About group title.
    pub about_title: String,
    /// Current effective device name.
    pub device_name: String,
    /// Accessibility label of the device-name row.
    pub device_name_accessibility: String,
    /// Localized device-name row title.
    pub device_name_title: String,
    /// Localized notification permission text.
    pub notifications: String,
    /// Theme token for the permission text.
    pub notification_tone: String,
    /// Whether to show "Enable notifications".
    pub notifications_default: bool,
    /// Localized "Enable notifications" label.
    pub enable_notices: String,
    /// Whether the OS settings link is available.
    pub settings_available: bool,
    /// Localized "Open system settings" label.
    pub open_system_settings: String,
    /// Help text under the notifications group.
    pub notification_help: String,
    /// Push registration status, when a desktop is active.
    pub push_status: Option<String>,
    /// Paired desktop cards.
    pub desktops: Vec<DesktopCardView>,
    /// Whether the Add desktop row is disabled.
    pub add_disabled: bool,
    /// Localized "Add desktop…" label.
    pub add_desktop: String,
    /// Speech language row title.
    pub voice_language_title: String,
    /// Current speech language label.
    pub voice_language_label: String,
    /// Speech language row accessibility label.
    pub voice_language_accessibility: String,
    /// Speech language sheet is open.
    pub voice_language_sheet_open: bool,
    /// Speech language radio options.
    pub voice_language_options: Vec<VoiceLanguageOption>,
    /// Android-only update check row.
    pub android_update: bool,
    /// Localized "Check for updates" label.
    pub check_updates: String,
    /// Localized update hint.
    pub check_updates_hint: String,
    /// Whether an active desktop can be unpaired.
    pub has_active_device: bool,
    /// Localized unpair button label.
    pub unpair_label: String,
    /// Localized unpair accessibility label.
    pub unpair_accessibility: String,
    /// Last localized error message.
    pub error: String,
}

fn latency_tone(ms: u32) -> &'static str {
    use peno_chat_presentation::latency::{LatencyQuality, latency_quality};
    match latency_quality(ms) {
        LatencyQuality::Good => "success",
        LatencyQuality::Fair => "warning",
        LatencyQuality::Poor => "destructive",
    }
}

fn notification_tone(permission: NotificationPermission) -> &'static str {
    match permission {
        NotificationPermission::Granted => "success",
        NotificationPermission::Denied => "destructive",
        _ => "muted-foreground",
    }
}

pub(in super::super) fn state() -> DevicesState {
    let chat = chat();
    let permission = chat.permission.get();
    let voice_language_title = i18n::voice_language_title().to_owned();
    let voice_language_lang = chat.voice_lang.get();
    let voice_language_label = if voice_language_lang == SpeechLanguage::System {
        let effective = crate::speech_prefs::effective_tag(voice_language_lang);
        if i18n::chinese() {
            format!("跟随系统（{effective}）")
        } else {
            format!("System ({effective})")
        }
    } else if i18n::chinese() {
        voice_language_lang.label_zh().to_owned()
    } else {
        voice_language_lang.label_en().to_owned()
    };
    let desktops = chat.devices.with(|d| {
        d.entries
            .iter()
            .map(|entry| {
                let id = entry.id;
                let active = d.active == Some(id);
                let online = active && chat.phase.get() == Phase::Online;
                let label = entry.label();
                let latency = if online { chat.latency.get() } else { None };
                let route =
                    if online && chat.transport.get() == Some(probe::link::Transport::Direct) {
                        i18n::connection_route_label("")
                    } else {
                        i18n::connection_route_label(&entry.credentials.url)
                    };
                let status = if online {
                    tr("Connected", "已连接")
                } else if active && chat.phase.get() == Phase::Reconnecting {
                    tr("Reconnecting…", "正在重连…")
                } else {
                    tr("Not connected", "未连接")
                };
                let detail = format!("{route} · {status}");
                let full_detail = match latency {
                    Some(ms) => format!("{detail} · {ms} ms"),
                    None => detail.clone(),
                };
                let accessibility_label = if active {
                    format!("{} · {} · {}", label, i18n::current_desktop(), full_detail)
                } else {
                    format!("{} · {}", label, full_detail)
                };
                DesktopCardView {
                    id,
                    test_id: format!("desktop-{id}"),
                    accessibility_label,
                    label: label.clone(),
                    detail,
                    latency_ms: latency,
                    latency_label: latency.map(|ms| format!("{ms} ms")).unwrap_or_default(),
                    latency_tone: latency
                        .map(latency_tone)
                        .unwrap_or("muted-foreground")
                        .to_owned(),
                    active,
                    online,
                    disabled: chat.pending.get() || chat.picking.get(),
                    alias_test_id: format!("desktop-alias-{id}"),
                    alias_accessibility_label: i18n::desktop_alias_label(&label),
                    trailing: if active { "check" } else { "chevron" }.to_owned(),
                }
            })
            .collect()
    });
    DevicesState {
        title: i18n::my_desktops().to_owned(),
        this_phone: tr("This phone", "本机").to_owned(),
        paired_computers: tr("Paired computers", "已配对的电脑").to_owned(),
        approval_notifications: tr("Approval notifications", "审批通知").to_owned(),
        version: crate::chat::devices::mobile_version(),
        about_title: i18n::about_title().to_owned(),
        device_name: chat.device_display_name(),
        device_name_accessibility: i18n::device_name_label(&chat.device_display_name()),
        device_name_title: i18n::device_name_title().to_owned(),
        notifications: i18n::notifications(permission).to_owned(),
        notification_tone: notification_tone(permission).to_owned(),
        notifications_default: permission == NotificationPermission::Default,
        enable_notices: tr("Enable notifications", "开启通知").to_owned(),
        settings_available: chat.settings_available.get(),
        open_system_settings: i18n::open_system_settings().to_owned(),
        notification_help: i18n::notification_help(permission).to_owned(),
        push_status: chat.has_active_device().then(|| {
            i18n::push_status(
                chat.relay_push.get(),
                chat.registered.get(),
                chat.saved
                    .with(|saved| saved.as_ref().is_some_and(|c| c.url.is_empty())),
            )
            .to_owned()
        }),
        desktops,
        add_disabled: chat.pending.get() || chat.picking.get(),
        add_desktop: tr("Add desktop…", "添加电脑…").to_owned(),
        voice_language_title: voice_language_title.clone(),
        voice_language_label: voice_language_label.clone(),
        voice_language_accessibility: format!("{voice_language_title} · {voice_language_label}"),
        voice_language_sheet_open: chat.voice_lang_sheet_open.get(),
        voice_language_options: SPEECH_LANGUAGE_OPTIONS
            .iter()
            .copied()
            .map(|lang| {
                let code = match lang {
                    SpeechLanguage::System => "auto".to_owned(),
                    SpeechLanguage::ChineseSimplified => "zh-CN".to_owned(),
                    SpeechLanguage::ChineseTraditional => "zh-TW".to_owned(),
                    SpeechLanguage::Cantonese => "yue-CN".to_owned(),
                    SpeechLanguage::EnglishUs => "en-US".to_owned(),
                    SpeechLanguage::Japanese => "ja-JP".to_owned(),
                    SpeechLanguage::Korean => "ko-KR".to_owned(),
                };
                use SpeechLanguage::*;
                let test_id = match lang {
                    System => "voice-lang-option-auto",
                    ChineseSimplified => "voice-lang-option-zh-CN",
                    ChineseTraditional => "voice-lang-option-zh-TW",
                    Cantonese => "voice-lang-option-yue-CN",
                    EnglishUs => "voice-lang-option-en-US",
                    Japanese => "voice-lang-option-ja-JP",
                    Korean => "voice-lang-option-ko-KR",
                };
                VoiceLanguageOption {
                    code,
                    test_id: test_id.to_owned(),
                    label: if i18n::chinese() {
                        lang.label_zh().to_owned()
                    } else {
                        lang.label_en().to_owned()
                    },
                    system_tag: (lang == SpeechLanguage::System)
                        .then(crate::speech_prefs::system_language_tag),
                    selected: voice_language_lang == lang,
                }
            })
            .collect(),
        android_update: cfg!(target_os = "android"),
        check_updates: i18n::check_updates().to_owned(),
        check_updates_hint: i18n::check_updates_hint().to_owned(),
        has_active_device: chat.has_active_device(),
        unpair_label: tr("Unpair current desktop…", "解除当前电脑配对…").to_owned(),
        unpair_accessibility: tr("Unpair current desktop", "解除当前电脑配对").to_owned(),
        error: chat.error.get(),
    }
}

/// Devices screen state and commands.
#[module]
pub struct Devices;

#[module]
impl Devices {
    /// The live devices screen state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<DevicesState> {
        let chat = chat();
        computed(move || {
            // Track the signals that are not already read inside `state()`.
            let _ = chat.phase.get();
            let _ = chat.latency.get();
            let _ = chat.transport.get();
            let _ = chat.device_name.get();
            let _ = chat.permission.get();
            let _ = chat.settings_available.get();
            let _ = chat.relay_push.get();
            let _ = chat.registered.get();
            let _ = chat.error.get();
            state()
        })
    }

    /// Selects (or reconnects to) a paired desktop.
    pub fn select_desktop(id: u64, _cx: &mut ModuleCx) {
        let chat = chat();
        let label = chat.devices.with_untracked(|d| {
            d.entries
                .iter()
                .find(|e| e.id == id)
                .map(Device::label)
                .unwrap_or_default()
        });
        chat.select_desktop(id, label);
    }

    /// Opens the Add desktop sheet.
    pub fn open_add(_cx: &mut ModuleCx) {
        chat().open_add();
    }

    /// Opens the native device-name dialog.
    pub fn rename_device_name(_cx: &mut ModuleCx) {
        chat().rename_device_name();
    }

    /// Opens the native alias dialog for a desktop.
    pub fn rename_desktop_alias(id: u64, _cx: &mut ModuleCx) {
        chat().rename_desktop_alias(id);
    }

    /// Requests notification permission when still undecided.
    pub fn check_permission(_cx: &mut ModuleCx) {
        chat().check_permission(true);
    }

    /// Opens the OS notification settings.
    pub fn open_app_settings(_cx: &mut ModuleCx) {
        spawn(async {
            let _ = open_app_settings().await;
        });
    }

    /// Sets the speech recognition language.
    pub fn set_voice_language(code: String, _cx: &mut ModuleCx) {
        let lang = match code.as_str() {
            "zh-CN" => SpeechLanguage::ChineseSimplified,
            "zh-TW" => SpeechLanguage::ChineseTraditional,
            "yue-CN" => SpeechLanguage::Cantonese,
            "en-US" => SpeechLanguage::EnglishUs,
            "ja-JP" => SpeechLanguage::Japanese,
            "ko-KR" => SpeechLanguage::Korean,
            _ => SpeechLanguage::System,
        };
        chat().set_voice_language(lang);
        chat().voice_lang_sheet_open.set(false);
    }

    /// Opens or closes the speech-language sheet.
    pub fn set_voice_language_sheet_open(open: bool, _cx: &mut ModuleCx) {
        chat().voice_lang_sheet_open.set(open);
    }

    /// Confirms unpairing the active desktop.
    pub fn confirm_forget(_cx: &mut ModuleCx) {
        chat().confirm_forget();
    }

    /// Starts the Android in-app update check.
    pub fn check_updates(_cx: &mut ModuleCx) {
        spawn(nsh_core::runtime::prompt_for_update(
            nsh_core::runtime::UpdatePromptOptions::default(),
        ));
    }
}

/// The Rust Add desktop sheet, mounted beside the TSX devices screen.
#[component]
pub fn AddDesktopSheet() -> impl IntoElement {
    chat().add_desktop_sheet()
}

/// The Rust speech-language sheet, mounted beside the TSX devices screen.
#[component]
pub fn VoiceLanguageSheet() -> impl IntoElement {
    crate::chat::devices::speech_language_sheet(chat())
}
