//! Foreground session client. The desktop owns session identity, prompts and history.
use super::*;
#[cfg(test)]
use crate::i18n::reconnect_progress;
use crate::i18n::{
    delete_session_message, link_error, reconnect_reason, request_error, resume_error,
    session_access,
};
#[cfg(test)]
use crate::ui::ICON_CHEVRON_RIGHT;
#[cfg(test)]
use crate::ui::ICON_CLOSE;
use crate::ui::icon;
#[cfg(test)]
use crate::ui::sessions::ICON_PLUS;
#[cfg(test)]
use nsh_base::SheetEvent;
#[cfg(test)]
use nsh_base::dialog;
#[cfg(test)]
use nsh_base::text_view::{MarkdownOptions, TextViewCodeAction};
use nsh_base::{AlertDialogInput, alert_dialog, collapsible};
#[cfg(test)]
use nsh_base::{MenuPresentation, menu};
#[cfg(test)]
use nsh_core::HeaderSystemItem;
use nsh_core::notifications::{Notification, NotificationPermission};
#[cfg(test)]
use nsh_core::platform::Os;
use nsh_core::storage::Storage;
use probe::{
    Credentials,
    app::{
        ATTACHMENT_CHUNK_BYTES, AgentOption, Capabilities, Command, Decision, Interaction,
        MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS, MAX_PROMPT_BYTES, Message, ModelOption, NoticeTone,
        Problem, ProviderQuota, Query, QueuedPrompt, Session, SessionControls, Status, ToolStatus,
        Update, View,
    },
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tokio::sync::{Notify, mpsc};

mod connection;
mod controls;
mod conversation;
mod devices;
use devices::{Devices, Target};
mod draft_session;
mod index;
mod latency;
mod offline_cache;
mod pairing;
mod preview;
use preview::{AttachmentView, Previews};
mod rows;
mod skills;
mod state;
pub(crate) mod usage;
mod voice;
mod workspace_icons;
mod workspace_settings;

#[cfg(test)]
mod contrast_tests;

mod attachments;
use attachments::{DraftAttachment, PendingPick};
pub(super) mod bridge;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum OptionsPage {
    Home,
    Workspace,
    Agent,
    Model,
    Effort,
    Permission,
}

const PUSH_TOKEN_KEY: &str = "push_token_v1";
const DIAG_KEY: &str = "reconnect_diag_v1";
const MAX_DIAG_ENTRIES: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum DiagEvent {
    ResumeStarted,
    ConnectStarted,
    AttemptFailed(Failure),
    ConnectionLost(Failure),
    Connected,
    ConnectedDirect,
    ConnectedRelay,
    RetryNow,
}

impl DiagEvent {
    pub(super) fn describe(self) -> String {
        match self {
            Self::ResumeStarted => {
                tr("Reconnecting with saved pairing", "使用已保存配对开始重连").to_owned()
            }
            Self::ConnectStarted => tr("Pairing with desktop", "开始与桌面端配对").to_owned(),
            Self::AttemptFailed(error) => format!(
                "{} · {}",
                tr("Attempt failed", "重连失败"),
                reconnect_reason(error, false)
            ),
            Self::ConnectionLost(error) => format!(
                "{} · {}",
                tr("Connection lost", "连接断开"),
                reconnect_reason(error, true)
            ),
            Self::Connected => tr("Connected to desktop", "已连接桌面端").to_owned(),
            Self::ConnectedDirect => tr("Connected over LAN direct", "已通过局域网直连").to_owned(),
            Self::ConnectedRelay => tr("Connected through relay", "已通过中继连接").to_owned(),
            Self::RetryNow => tr("Retry requested", "手动重试").to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct DiagEntry {
    time: String,
    event: DiagEvent,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ReconnectState {
    attempt: u32,
    last_error: Option<Failure>,
    dropped: bool,
    retry_ms: u64,
}

impl ReconnectState {
    fn initial() -> Self {
        Self {
            attempt: 0,
            last_error: None,
            dropped: false,
            retry_ms: 0,
        }
    }
}

fn load_push_token() -> String {
    Storage::get_item(PUSH_TOKEN_KEY).unwrap_or_default()
}

fn save_push_token(token: &str) {
    let _ = Storage::set_item(PUSH_TOKEN_KEY, token);
}

fn load_drafts(key: &str) -> HashMap<u64, String> {
    Storage::get_item(key)
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

impl Chat {
    fn save_drafts(self, drafts: &HashMap<u64, String>) {
        if let Some(key) = self.devices.with_untracked(Devices::draft_key)
            && let Ok(text) = serde_json::to_string(drafts)
        {
            let _ = Storage::set_item(key, text);
        }
    }
}

fn load_diag() -> Vec<DiagEntry> {
    Storage::get_item(DIAG_KEY)
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_diag(entries: &[DiagEntry]) {
    if let Ok(text) = serde_json::to_string(entries) {
        let _ = Storage::set_item(DIAG_KEY, text);
    }
}

fn empty_controls() -> SessionControls {
    SessionControls {
        model: None,
        models: Vec::new(),
        effort: None,
        effort_options: Vec::new(),
        allow_default_effort: false,
        permission_mode: String::new(),
        permission_modes: Vec::new(),
    }
}

fn message_id(message: &Message) -> u64 {
    match message {
        Message::User { id, .. }
        | Message::Assistant { id, .. }
        | Message::Thinking { id, .. }
        | Message::Tool { id, .. }
        | Message::Notice { id, .. } => *id,
    }
}

#[derive(Clone, PartialEq)]
enum Phase {
    Offline,
    Connecting,
    Reconnecting,
    Verify(String),
    Waiting,
    Online,
}

#[derive(Clone, Copy)]
pub(super) struct Chat {
    owner: Owner,
    routes: Signal<Vec<Route>>,
    invitation: Signal<String>,
    pairing_guide_open: Signal<bool>,
    phase: Signal<Phase>,
    cancel: Stored<Option<oneshot::Sender<()>>>,
    approval: Stored<Option<oneshot::Sender<()>>>,
    approval_code: Signal<String>,
    commands: Stored<Option<mpsc::Sender<Command>>>,
    workspace: Signal<String>,
    workspaces: Signal<Vec<probe::app::Workspace>>,
    active_workspace: Signal<u64>,
    workspace_expanded: Signal<HashSet<u64>>,
    workspace_state_initialized: Stored<bool>,
    workspace_settings: Signal<Option<u64>>,
    new_session_workspace: Signal<Option<u64>>,
    options_page: Signal<OptionsPage>,
    preserve_draft_on_open: Stored<bool>,
    workspace_icon_cache: Signal<HashMap<String, SharedString>>,
    workspace_icon_queue: Stored<Vec<(u64, String)>>,
    workspace_icon_attempted: Stored<HashSet<String>>,
    workspace_icon_upload: Stored<Option<DraftAttachment>>,
    workspace_icon_pick: Stored<Option<u64>>,
    workspace_target: Stored<Option<(u64, u64)>>,
    agent: Signal<Option<String>>,
    current: Signal<Option<Session>>,
    messages: Signal<Vec<Message>>,
    timeline_rows: Memo<Vec<rows::TimelineRow>>,
    expanded: Signal<rows::Disclosures>,
    reconnect: Signal<Option<ReconnectState>>,
    diag: Signal<Vec<DiagEntry>>,
    diag_open: Signal<bool>,
    diag_copied: Signal<bool>,
    interaction: Signal<Option<Interaction>>,
    capabilities: Signal<Capabilities>,
    has_more: Signal<bool>,
    loading_older: Signal<bool>,
    truncated: Signal<bool>,
    pending: Signal<bool>,
    sending: Signal<bool>,
    error: Signal<String>,
    draft: Signal<String>,
    draft_caret: Stored<Option<u32>>,
    picked_skill: Signal<Option<String>>,
    skills: Signal<skills::Catalog>,
    drafts: Stored<HashMap<u64, String>>,
    previews: Previews,
    offline: offline_cache::OfflineCache,
    directory_from_cache: Signal<bool>,
    messages_from_cache: Signal<bool>,
    cache_directory_token: Stored<u64>,
    cache_session_token: Stored<u64>,
    cache_pending_directory: Stored<bool>,
    cache_pending_session: Stored<Option<u64>>,
    cache_timer: Stored<Option<Spawned<()>>>,
    attachments: Signal<Vec<DraftAttachment>>,
    file_drafts: Stored<HashMap<u64, Vec<DraftAttachment>>>,
    upload: Signal<Option<usize>>,
    picking: Signal<bool>,
    pending_pick: Stored<Option<PendingPick>>,
    agents: Signal<Vec<AgentOption>>,
    queued: Signal<Vec<QueuedPrompt>>,
    queue_paused: Signal<bool>,
    can_steer: Signal<bool>,
    steering_id: Signal<Option<u64>>,
    steer_interrupts: Signal<bool>,
    controls: Signal<SessionControls>,
    // None browses the list; Some("") is an open, empty search field.
    query: Signal<Option<String>>,
    sheet_open: Signal<bool>,
    header_menu_open: Signal<bool>,
    attach_sheet_open: Signal<bool>,
    composer_height: Signal<Points>,
    voice: voice::VoiceInput,
    picker: Stored<Option<skills::Picker>>,
    voice_lang: Signal<peno_chat_presentation::speech::SpeechLanguage>,
    voice_lang_sheet_open: Signal<bool>,
    timeline: ElementRef,
    opening_disclosure: Signal<bool>,
    follow_animated: Signal<bool>,
    saved: Stored<Option<Credentials>>,
    devices: Signal<Devices>,
    device_name: Signal<String>,
    device_name_tx: Stored<Option<mpsc::UnboundedSender<Option<String>>>>,
    switching: Stored<Option<Target>>,
    add_open: Signal<bool>,
    add_error: Signal<String>,
    add_phase: Signal<Phase>,
    add_invitation: Signal<String>,
    add_code: Signal<String>,
    scan: crate::scan::ScanSheet,
    add_approval: Stored<Option<oneshot::Sender<()>>>,
    add_cancel: Stored<Option<oneshot::Sender<()>>>,
    permission: Signal<NotificationPermission>,
    settings_available: Signal<bool>,
    relay_push: Signal<Option<bool>>,
    registered: Signal<bool>,
    transport: Signal<Option<probe::link::Transport>>,
    latency: Signal<Option<u32>>,
    refresh: Stored<bool>,
    quotas: Signal<Vec<ProviderQuota>>,
    pending_usage: Signal<Vec<String>>,
    visible_quotas: Memo<Vec<ProviderQuota>>,
    usage_sheet: Signal<Option<String>>,
    usage_clock: Signal<u64>,
    usage_timeout_task: Stored<Option<Spawned<()>>>,
    parked_files: Stored<HashMap<String, HashMap<u64, Vec<DraftAttachment>>>>,
    push_token: Signal<String>,
    push_tx: Stored<Option<mpsc::UnboundedSender<String>>>,
    wake: Stored<Arc<Notify>>,
    retry_wake: Stored<Arc<Notify>>,
    notice: Stored<Option<u64>>,
    // Queued navigation intent: (target workspace, session). Flushed in order once
    // the single command slot is idle; never blocks entering the conversation page.
    pending_open: Stored<Option<(u64, u64)>>,
    opening_new: Stored<bool>,
    started: Stored<bool>,
}

impl Chat {
    pub(super) fn new(routes: Signal<Vec<Route>>) -> Self {
        let self_slot = stored(None::<Chat>);
        let devices = Devices::load();
        let saved = devices.current();
        let drafts = devices
            .draft_key()
            .map(|key| load_drafts(&key))
            .unwrap_or_default();
        let phase = if saved.is_some() {
            Phase::Reconnecting
        } else {
            Phase::Offline
        };
        let reconnect = saved.as_ref().map(|_| ReconnectState::initial());
        let diag = if saved.is_some() {
            load_diag()
        } else {
            Vec::new()
        };
        let current = signal(None);
        let quotas = signal(Vec::new());
        let pending_usage = signal(Vec::new());
        let messages = signal(Vec::<Message>::new());
        let previews = Previews::new(current);
        previews.restore(devices.draft_key());
        let offline = offline_cache::OfflineCache::new(self_slot);
        let chat = Self {
            owner: Owner::current(),
            routes,
            invitation: signal(String::new()),
            pairing_guide_open: signal(false),
            phase: signal(phase),
            cancel: stored(None),
            approval: stored(None),
            approval_code: signal(String::new()),
            commands: stored(None),
            workspace: signal(String::new()),
            workspaces: signal(Vec::new()),
            active_workspace: signal(0),
            workspace_expanded: signal(HashSet::new()),
            workspace_state_initialized: stored(false),
            workspace_settings: signal(None),
            new_session_workspace: signal(None),
            options_page: signal(OptionsPage::Home),
            preserve_draft_on_open: stored(false),
            workspace_icon_cache: signal(HashMap::new()),
            workspace_icon_queue: stored(Vec::new()),
            workspace_icon_attempted: stored(HashSet::new()),
            workspace_icon_upload: stored(None),
            workspace_icon_pick: stored(None),
            workspace_target: stored(None),
            agent: signal(None),
            current,
            messages,
            timeline_rows: computed(move || messages.with(|items| rows::project(items))),
            expanded: signal(rows::Disclosures::default()),
            reconnect: signal(reconnect),
            diag: signal(diag),
            diag_open: signal(false),
            diag_copied: signal(false),
            interaction: signal(None),
            capabilities: signal(Capabilities::default()),
            has_more: signal(false),
            loading_older: signal(false),
            truncated: signal(false),
            pending: signal(false),
            sending: signal(false),
            error: signal(if devices.locked {
                crate::i18n::pairings_locked().into()
            } else {
                String::new()
            }),
            draft: signal(String::new()),
            draft_caret: stored(None),
            picked_skill: signal(None),
            skills: signal(Default::default()),
            drafts: stored(drafts),
            devices: signal(devices),
            device_name: signal(crate::device_name::stored_custom_name().unwrap_or_default()),
            device_name_tx: stored(None),
            switching: stored(None),
            add_open: signal(false),
            add_error: signal(String::new()),
            add_phase: signal(Phase::Offline),
            add_invitation: signal(String::new()),
            add_code: signal(String::new()),
            scan: crate::scan::ScanSheet::new(move |invitation, target| {
                if let Some(chat) = self_slot.with(|slot| *slot) {
                    match target {
                        crate::scan::ScanTarget::Main => chat.accept_invitation(invitation),
                        crate::scan::ScanTarget::AddDesktop => chat.connect_scanned_add(invitation),
                    }
                }
            }),
            add_approval: stored(None),
            add_cancel: stored(None),
            permission: signal(NotificationPermission::Default),
            settings_available: signal(false),
            relay_push: signal(None),
            registered: signal(false),
            transport: signal(None),
            latency: signal(None),
            refresh: stored(false),
            quotas,
            pending_usage,
            visible_quotas: usage::visible_quotas(quotas, pending_usage),
            usage_sheet: signal(None),
            usage_clock: signal(usage::now_ms()),
            usage_timeout_task: stored(None),
            parked_files: stored(HashMap::new()),
            previews,
            offline,
            directory_from_cache: signal(false),
            messages_from_cache: signal(false),
            cache_directory_token: stored(0),
            cache_session_token: stored(0),
            cache_pending_directory: stored(false),
            cache_pending_session: stored(None),
            cache_timer: stored(None),
            attachments: signal(Vec::new()),
            file_drafts: stored(HashMap::new()),
            upload: signal(None),
            picking: signal(false),
            pending_pick: stored(None),
            agents: signal(Vec::new()),
            queued: signal(Vec::new()),
            queue_paused: signal(false),
            can_steer: signal(false),
            steering_id: signal(None),
            steer_interrupts: signal(false),
            controls: signal(empty_controls()),
            query: signal(None),
            sheet_open: signal(false),
            header_menu_open: signal(false),
            attach_sheet_open: signal(false),
            composer_height: signal(px(44.)),
            voice: voice::VoiceInput::new(Owner::current()),
            picker: stored(None),
            voice_lang: signal(crate::speech_prefs::load()),
            voice_lang_sheet_open: signal(false),
            timeline: element_ref(),
            opening_disclosure: signal(false),
            follow_animated: signal(false),
            saved: stored(saved),
            push_token: signal(load_push_token()),
            push_tx: stored(None),
            wake: stored(Arc::new(Notify::new())),
            retry_wake: stored(Arc::new(Notify::new())),
            notice: stored(None),
            pending_open: stored(None),
            opening_new: stored(false),
            started: stored(false),
        };
        self_slot.replace(Some(chat));
        chat.restore_offline_directory();
        chat
    }

    pub(super) fn set_voice_language(self, pref: peno_chat_presentation::speech::SpeechLanguage) {
        crate::speech_prefs::save(pref);
        self.voice_lang.set(pref);
        if self.voice.is_active() {
            self.voice.stop_for_navigation();
        }
    }

    pub(super) fn start(self) {
        if !self.started.replace(true) {
            self.start_push();
            self.observe_lifecycle();
            #[cfg(target_os = "android")]
            spawn(nsh_core::runtime::prompt_for_update(
                nsh_core::runtime::UpdatePromptOptions::default().quiet(true),
            ));
        }
        if self.saved.with(|saved| saved.is_some()) && self.cancel.with(|cancel| cancel.is_none()) {
            self.resume();
        }
    }

    pub(crate) fn close_scan(self) {
        self.scan.close();
    }

    #[cfg(test)]
    pub(super) fn scan_overlay(self) -> impl IntoElement {
        self.scan.sheet()
    }

    pub(super) fn connect_scanned_add(self, invitation: String) {
        if self.add_phase.get_untracked() != Phase::Offline {
            return;
        }
        self.add_open.set(true);
        self.add_error.set(String::new());
        self.add_invitation.set(invitation);
        self.connect_add();
    }

    pub(super) fn accept_invitation(self, invitation: String) {
        if self.phase.get_untracked() != Phase::Offline {
            if self.saved.with(|v| v.is_some()) {
                self.offer_pairing(invitation);
            }
            return;
        }
        self.close_add();
        self.routes.set(vec![Route::Home]);
        self.invitation.set(invitation);
        self.connect();
    }

    #[cfg(test)]
    fn error_view(self) -> impl IntoElement {
        when(
            move || !self.error.get().is_empty(),
            move || {
                view()
                    .w_full()
                    .rounded(px(12.))
                    .bg(RED.opacity(0.09))
                    .border_1()
                    .border_color(RED.opacity(0.16))
                    .px(px(12.))
                    .py(px(8.))
                    .my(px(4.))
                    .child(
                        text(move || self.error.get())
                            .test_id("chat-error")
                            .text_size(px(13.5))
                            .line_height(px(19.))
                            .text_color(RED),
                    )
            },
        )
    }

    #[cfg(test)]
    fn offline_directory_banner(self) -> impl IntoElement {
        view()
            .test_id("chat-offline-banner")
            .w_full()
            .flex_row()
            .items_center()
            .gap_2()
            .px(px(18.))
            .py_2()
            .bg(SIDE)
            .child(
                text(|| {
                    tr(
                        "Showing saved sessions · Reconnecting…",
                        "正在显示已保存的会话 · 正在重连…",
                    )
                })
                .flex_1()
                .min_w_0()
                .text_sm()
                .text_color(MUTED),
            )
            .child(when(
                move || self.phase.get() == Phase::Reconnecting,
                move || {
                    button()
                        .test_id("chat-cache-retry")
                        .px(px(10.))
                        .py(px(5.))
                        .rounded_lg()
                        .bg(BLUE_BUTTON)
                        .active(|s| s.opacity(0.8))
                        .on_press(move || self.retry_now())
                        .child(
                            text(|| tr("Retry", "重试"))
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(BUTTON_TEXT),
                        )
                },
            ))
    }

    #[cfg(test)]
    pub(crate) fn routes_signal(self) -> Signal<Vec<Route>> {
        self.routes
    }

    /// Whether the home page shows the sessions directory (online or cached workspaces).
    pub(super) fn home_show_directory(self) -> bool {
        self.phase.get() == Phase::Online
            || !self.workspaces.with(|workspaces| workspaces.is_empty())
    }

    /// The system title of the home page.
    pub(super) fn home_title(self) -> String {
        if self.phase.get() == Phase::Online || !self.workspaces.with(|w| !w.is_empty()) {
            tr("Sessions", "会话").to_owned()
        } else {
            i18n::connect_desktop().to_owned()
        }
    }

    /// The system title of the conversation page.
    pub(super) fn conversation_title(self) -> String {
        self.current
            .get()
            .map(|s| {
                if s.title.is_empty() {
                    tr("Loading…", "加载中…").to_string()
                } else {
                    s.title
                }
            })
            .unwrap_or_default()
    }

    #[cfg(test)]
    pub(super) fn home_page(self, _routes: Signal<Vec<Route>>) -> NavPage {
        nav_page()
            .title(move || self.home_title())
            .header_back_title(tr("Sessions", "会话"))
            // The root has no Back action. Keep search and the agent sheet in one
            // full-width toolbar instead of duplicating them in UIKit's menu.
            .header_visible(false)
            .header_shadow_visible(false)
            .child(self.home_content())
    }

    /// The home screen's content, kept for Rust layout tests.
    #[cfg(test)]
    pub(super) fn home_content(self) -> impl IntoElement {
        let online = move || self.phase.get() == Phase::Online;
        let show_directory =
            move || online() || self.workspaces.with(|workspaces| !workspaces.is_empty());
        let searching = computed(move || self.query.with(Option::is_some));
        view()
            .flex_1()
            .w_full()
            .items_center()
            // Both root states share the headerless page and the same system inset.
            .pt(|| safe_area().top)
            .pl_safe_area()
            .pr_safe_area()
            .bg(PAPER)
            .child(
                view()
                    .w_full()
                    .flex_1()
                    .max_w(px(620.))
                    .pb_keyboard()
                    .child(
                        when(show_directory, move || {
                            view()
                                .flex_1()
                                .w_full()
                                .child(when(
                                    move || self.phase.get() != Phase::Online,
                                    move || self.offline_directory_banner(),
                                ))
                                .child(self.directory_toolbar(searching))
                                .child(self.index(searching))
                        })
                        .otherwise(move || self.pairing_form(false)),
                    ),
            )
    }

    #[cfg(test)]
    fn directory_toolbar(self, searching: Memo<bool>) -> impl IntoElement {
        view()
            .test_id("sessions-toolbar")
            .flex_none()
            .w_full()
            .min_h(px(56.))
            .pl(px(18.))
            .pr_4()
            .flex_row()
            .items_center()
            .gap_1()
            .child(view().flex_1().min_w_0().justify_center().child(
                when(searching, move || self.session_search()).otherwise(move || {
                    view().items_start().child(
                        when(
                            move || self.has_devices(),
                            move || ui::folders::desktops(move || self.open_devices()),
                        )
                        .otherwise(ui::folders::directory_title),
                    )
                }),
            ))
            .child(self.session_actions(searching))
    }

    #[cfg(test)]
    pub(super) fn conversation_page(self) -> NavPage {
        nav_page()
            .title(move || self.conversation_title())
            .header_title_align(nsh_core::HeaderTitleAlign::Center)
            .header_style_with(|s| s.bg(PAPER).text_color(INK).tint_color(INK))
            .header_title(self.conversation_header_title())
            .header_right(self.conversation_header_right())
            .on_dismiss(move || self.leave_conversation())
            .child(self.conversation_content())
    }

    /// The conversation header's title and status view.
    #[cfg(test)]
    pub(super) fn conversation_header_title(self) -> impl IntoElement {
        let status = move || {
            self.current.with(|session| {
                let Some(session) = session else {
                    return String::new();
                };
                if session.status == Status::Idle && session.writable {
                    return self.workspace.with(|workspace| {
                        [workspace.as_str(), session.agent.as_str()]
                            .into_iter()
                            .filter(|part| !part.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ")
                    });
                }
                let access = session_access(session.status, session.writable);
                if session.agent.is_empty() {
                    access.to_owned()
                } else {
                    format!("{access} · {}", session.agent)
                }
            })
        };
        view()
            .items_center()
            .min_w(px(0.))
            .gap(px(2.))
            .child(
                text(move || self.conversation_title())
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(17.))
                    .text_color(INK),
            )
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(5.))
                    .child(when(
                        move || {
                            self.current
                                .with(|s| s.as_ref().is_some_and(|s| s.status != Status::Idle))
                        },
                        move || {
                            view()
                                .accessibility_elements_hidden(true)
                                .size(px(6.))
                                .rounded_full()
                                .bg(move || {
                                    self.current.with(|s| {
                                        s.as_ref()
                                            .map(|s| crate::ui::sessions::status_color(s.status))
                                            .unwrap_or(MUTED)
                                    })
                                })
                        },
                    ))
                    .child(
                        text(status)
                            .test_id("chat-status")
                            .min_w_0()
                            .flex_shrink(1.)
                            .truncate()
                            .text_size(px(13.))
                            .text_color(move || match self.current.get().map(|s| s.status) {
                                Some(Status::Approval) => RED,
                                Some(Status::Running | Status::Loading) => BLUE,
                                _ => MUTED,
                            }),
                    ),
            )
    }

    /// The conversation header's trailing actions.
    #[cfg(test)]
    pub(super) fn conversation_header_right(self) -> impl IntoElement {
        when(
            move || self.capabilities.with(|c| c.manage) && self.phase.get() == Phase::Online,
            move || self.more_menu(),
        )
    }

    /// The conversation screen's content, retained for the Rust layout tests.
    #[cfg(test)]
    pub(super) fn conversation_content(self) -> impl IntoElement {
        view()
            .flex_1()
            .w_full()
            .items_center()
            .bg(PAPER)
            .pl_safe_area()
            .pr_safe_area()
            .pb_keyboard()
            .child(
                view()
                    .w_full()
                    .flex_1()
                    .max_w(px(620.))
                    // Above the home indicator, unless the keyboard covers it.
                    .pb(composer_bottom_padding)
                    .child(self.conversation()),
            )
    }
}

#[cfg(test)]
fn composer_bottom_padding() -> Points {
    px(10.0)
        + if keyboard_height() > px(0.0) {
            px(0.0)
        } else {
            safe_area().bottom
        }
}

#[cfg(test)]
fn action<S: Into<SharedString> + 'static>(
    id: &'static str,
    name: impl Fn() -> S + 'static,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(id)
        .h(px(50.))
        .w_full()
        .rounded(px(14.))
        .items_center()
        .justify_center()
        .bg(BLUE_BUTTON)
        .transition_colors()
        .duration(120.)
        .active(|s| s.opacity(0.82))
        .on_press(press)
        .child(
            text(move || name().into())
                .text_size(px(16.))
                .text_color(BUTTON_TEXT)
                .font_weight(FontWeight::SEMIBOLD),
        )
}
#[cfg(test)]
fn link(
    id: &'static str,
    name: impl Fn() -> &'static str + 'static,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    link_styled(id, name, false, press)
}

#[cfg(test)]
fn link_styled(
    id: &'static str,
    name: impl Fn() -> &'static str + 'static,
    dark: bool,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(id)
        .h(px(44.))
        .px(px(12.))
        .rounded(px(12.))
        .items_center()
        .justify_center()
        .active(|s| s.bg(WHITE.opacity(0.08)).opacity(0.8))
        .on_press(press)
        .child(
            text(name)
                .text_size(px(15.))
                .text_color(if dark { BRAND_ORANGE } else { BLUE })
                .font_weight(FontWeight::MEDIUM),
        )
}

fn format_attachment_size(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
const ICON_ARROW_UP: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 19V5"/><path d="m5 12 7-7 7 7"/></svg>"#;
#[cfg(test)]
const ICON_LIST_PLUS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M3 12h10"/><path d="M3 18h18"/><path d="M18 10v4"/><path d="M16 12h4"/></svg>"#;
#[cfg(test)]
const ICON_STOP: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="7" y="7" width="10" height="10" rx="2.5" fill="currentColor"/></svg>"#;
#[cfg(test)]
const ICON_MORE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><circle cx="5" cy="12" r="1.9"/><circle cx="12" cy="12" r="1.9"/><circle cx="19" cy="12" r="1.9"/></svg>"#;
#[cfg(test)]
const ICON_IMAGE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="3"/><circle cx="8.5" cy="8.5" r="1.5"/><path d="m21 15-5-5L5 21"/></svg>"#;
#[cfg(test)]
const ICON_FILE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><path d="M14 2v6h6M8 13h8M8 17h8"/></svg>"#;

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;

    #[test]
    fn composer_bottom_padding_drops_safe_area_above_keyboard() -> Result<(), String> {
        #[component]
        fn Fixture() -> impl IntoElement {
            view().w_full().h_full().flex_col().pb_keyboard().child(
                view()
                    .w_full()
                    .flex_1()
                    .flex_col()
                    .justify_end()
                    .pb(composer_bottom_padding)
                    .child(view().test_id("composer-bar").w_full().h(px(44.))),
            )
        }

        let mut config = EngineConfig::new(nsh_testing::windowed_root::<Fixture>());
        config.viewport = Size::new(px(390.), px(844.));
        config.environment.safe_area.bottom = px(34.);
        let mut app = Headless::start(config).map_err(|e| e.to_string())?;
        app.wait_for("id:composer-bar")?;
        let hidden_bottom = app
            .screen()
            .layout("id:composer-bar")?
            .ok_or("missing composer bar")?
            .bounds
            .origin
            .y;
        assert!(
            (hidden_bottom.0 - (844. - 10. - 34. - 44.)).abs() < 0.5,
            "hidden_bottom={hidden_bottom:?}, expected 756"
        );

        app.set_environment("keyboard shown", |env| env.keyboard_height = px(300.))?;
        let keyboard_bottom = app
            .screen()
            .layout("id:composer-bar")?
            .ok_or("missing composer bar")?
            .bounds
            .origin
            .y;
        assert!(
            (keyboard_bottom.0 - (844. - 300. - 10. - 44.)).abs() < 0.5,
            "keyboard_bottom={keyboard_bottom:?}, expected 490"
        );
        Ok(())
    }
}
