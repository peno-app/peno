//! Foreground session client. The desktop owns session identity, prompts and history.
use super::*;
use crate::i18n::{
    delete_session_message, link_error, reconnect_progress, reconnect_reason, request_error,
    resume_error, session_access,
};
use crate::ui::{ICON_CHEVRON_RIGHT, ICON_CLOSE, icon, sessions::ICON_PLUS};
use nsh_base::text_view::{MarkdownOptions, TextViewCodeAction};
use nsh_base::{
    AlertDialogInput, MenuPresentation, SheetEvent, alert_dialog, collapsible, dialog, menu,
    menu_item, menu_separator, sheet,
};
use nsh_core::HeaderSystemItem;
use nsh_core::element::desktop::MenuItem;
use nsh_core::element::header::HeaderItem;
use nsh_core::notifications::{Notification, NotificationPermission};
use nsh_core::platform::Os;
use nsh_core::storage::Storage;
use probe::{
    Credentials,
    app::{
        ATTACHMENT_CHUNK_BYTES, AgentOption, Capabilities, Command, Decision, Interaction,
        MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS, MAX_PROMPT_BYTES, Message, ModelOption, NoticeTone,
        Problem, ProviderQuota, Query, Session, SessionControls, Status, ToolStatus, Update, View,
    },
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use tokio::sync::{Notify, mpsc};

mod connection;
mod controls;
mod conversation;
mod devices;
use devices::{Devices, Target};
mod index;
mod pairing;
mod preview;
use preview::{AttachmentView, Previews};
mod rows;
mod skills;
mod state;
mod usage;
mod voice;

#[cfg(test)]
mod contrast_tests;

mod attachments;
use attachments::{DraftAttachment, PendingPick};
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
    fn describe(self) -> String {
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
    phase: Signal<Phase>,
    cancel: Stored<Option<oneshot::Sender<()>>>,
    approval: Stored<Option<oneshot::Sender<()>>>,
    commands: Stored<Option<mpsc::Sender<Command>>>,
    workspace: Signal<String>,
    workspaces: Signal<Vec<probe::app::Workspace>>,
    workspace_agent_icons: Signal<BTreeMap<String, String>>,
    active_workspace: Signal<u64>,
    workspace_expanded: Signal<HashSet<u64>>,
    workspace_state_initialized: Stored<bool>,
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
    attachments: Signal<Vec<DraftAttachment>>,
    file_drafts: Stored<HashMap<u64, Vec<DraftAttachment>>>,
    upload: Signal<Option<usize>>,
    picking: Signal<bool>,
    pending_pick: Stored<Option<PendingPick>>,
    agents: Signal<Vec<AgentOption>>,
    queued: Signal<Vec<String>>,
    controls: Signal<SessionControls>,
    // None browses the list; Some("") is an open, empty search field.
    query: Signal<Option<String>>,
    sheet_open: Signal<bool>,
    attach_sheet_open: Signal<bool>,
    composer_height: Signal<Points>,
    voice: voice::VoiceInput,
    voice_lang: Signal<peno_chat_presentation::speech::SpeechLanguage>,
    voice_lang_sheet_open: Signal<bool>,
    voice_input_ref: Stored<Option<ElementRef>>,
    timeline: ElementRef,
    follow_animated: Signal<bool>,
    saved: Stored<Option<Credentials>>,
    devices: Signal<Devices>,
    switching: Stored<Option<Target>>,
    add_open: Signal<bool>,
    add_error: Signal<String>,
    add_phase: Signal<Phase>,
    add_invitation: Signal<String>,
    scan: crate::scan::ScanSheet,
    add_approval: Stored<Option<oneshot::Sender<()>>>,
    add_cancel: Stored<Option<oneshot::Sender<()>>>,
    permission: Signal<NotificationPermission>,
    settings_available: Signal<bool>,
    relay_push: Signal<Option<bool>>,
    registered: Signal<bool>,
    transport: Signal<Option<probe::link::Transport>>,
    refresh: Stored<bool>,
    quotas: Signal<Vec<ProviderQuota>>,
    provider_icons: Signal<BTreeMap<String, String>>,
    usage_sheet: Signal<Option<String>>,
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
        let messages = signal(Vec::<Message>::new());
        let previews = Previews::new(current);
        previews.restore(devices.draft_key());
        let chat = Self {
            owner: Owner::current(),
            routes,
            invitation: signal(String::new()),
            phase: signal(phase),
            cancel: stored(None),
            approval: stored(None),
            commands: stored(None),
            workspace: signal(String::new()),
            workspaces: signal(Vec::new()),
            workspace_agent_icons: signal(BTreeMap::new()),
            active_workspace: signal(0),
            workspace_expanded: signal(HashSet::new()),
            workspace_state_initialized: stored(false),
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
            switching: stored(None),
            add_open: signal(false),
            add_error: signal(String::new()),
            add_phase: signal(Phase::Offline),
            add_invitation: signal(String::new()),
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
            refresh: stored(false),
            quotas: signal(Vec::new()),
            provider_icons: signal(BTreeMap::new()),
            usage_sheet: signal(None),
            usage_timeout_task: stored(None),
            parked_files: stored(HashMap::new()),
            previews,
            attachments: signal(Vec::new()),
            file_drafts: stored(HashMap::new()),
            upload: signal(None),
            picking: signal(false),
            pending_pick: stored(None),
            agents: signal(Vec::new()),
            queued: signal(Vec::new()),
            controls: signal(empty_controls()),
            query: signal(None),
            sheet_open: signal(false),
            attach_sheet_open: signal(false),
            composer_height: signal(px(44.)),
            voice: voice::VoiceInput::new(Owner::current()),
            voice_lang: signal(crate::speech_prefs::load()),
            voice_lang_sheet_open: signal(false),
            voice_input_ref: stored(None),
            timeline: element_ref(),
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
        }
        if self.saved.with(|saved| saved.is_some()) && self.cancel.with(|cancel| cancel.is_none()) {
            self.resume();
        }
    }

    pub(crate) fn close_scan(self) {
        self.scan.close();
    }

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

    pub(super) fn home_page(self, _routes: Signal<Vec<Route>>) -> NavPage {
        let online = move || self.phase.get() == Phase::Online;
        let title = move || {
            if online() {
                let label = self.active_desktop_label();
                if label != tr("电脑", "电脑") && !label.starts_with("Desktop ") {
                    label
                } else {
                    tr("Sessions", "会话").to_owned()
                }
            } else {
                tr("Connect desktop", "连接桌面").to_owned()
            }
        };
        let back_title = move || {
            if online() {
                tr("Sessions", "会话")
            } else {
                tr("Connect desktop", "连接桌面")
            }
        };
        let searching = computed(move || self.query.with(Option::is_some));
        let show_desktop_title = move || {
            online() && !searching.get() && self.has_active_device()
        };
        let devices = move || online() && !searching.get() && self.has_devices();
        nav_page()
            .title(title)
            .header_back_title(back_title)
            .header_style_with(move |s| {
                s.bg(PANEL).text_color(INK).tint_color(INK)
            })
            .header_title(when(
                move || online() && searching.get(),
                move || self.session_search(),
            ))
            .header_title(when(
                show_desktop_title,
                move || self.home_online_title_view(),
            ))
            .header_left_items(move || {
                if devices() {
                    vec![
                        HeaderItem::symbol("desktopcomputer")
                            .key("chat-devices")
                            .label(i18n::my_desktops())
                            .on_press(move || self.open_devices()),
                    ]
                } else {
                    Vec::new()
                }
            })
            .header_left(when(devices, move || {
                crate::ui::folders::desktops(move || self.open_devices())
            }))
            .header_right_items(move || self.session_header_items(searching.get()))
            .header_right(when(online, move || self.session_actions(searching)))
            .child(
                view()
                    .flex_1()
                    .w_full()
                    .items_center()
                    .pl_safe_area()
                    .pr_safe_area()
                    .bg(PAPER)
                    .child(
                        view()
                            .w_full()
                            .flex_1()
                            .max_w(px(620.))
                            .pb_keyboard()
                            .child(when(online, move || self.index(searching)).otherwise(
                                move || {
                                    view()
                                        .w_full()
                                        .flex_1()
                                        .pb_safe_area_plus(px(10.))
                                        .child(self.pairing())
                                },
                            )),
                    ),
            )
    }

    fn home_online_title_view(self) -> impl IntoElement {
        button()
            .test_id("chat-home-desktop-title")
            .accessibility_label(move || Some(SharedString::from(format!(
                "{} · {}", self.active_desktop_label(), i18n::switch_desktop()
            ))))
            .h(px(44.))
            .max_w(px(230.))
            .px(px(8.))
            .rounded(px(12.))
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(5.))
            .active(|s| s.opacity(0.65))
            .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
            .on_press(move || self.open_devices())
            .child(
                text(move || self.active_desktop_label())
                    .min_w_0()
                    .flex_shrink(1.)
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(INK)
                    .truncate(),
            )
            .child(icon(ICON_CHEVRON_DOWN, 13., MUTED))
    }

    /// Resolve the provider SVG icon for a session's agent from the workspace icon catalog.
    pub(super) fn agent_icon_source(
        self,
        agent_id: Option<String>,
        agent_name: String,
    ) -> Memo<Option<ImageSrc>> {
        let agent_id_cloned = agent_id.clone();
        let agent_name_cloned = agent_name.clone();
        computed(move || {
            let agent_id = agent_id_cloned.clone();
            let agent_name = agent_name_cloned.clone();
            self.workspace_agent_icons.with(|icons| {
                if let Some(id) = agent_id.as_deref() {
                    if let Some(svg) = icons.get(id) {
                        if nsh_core::svg::size(svg.as_bytes()).is_ok() {
                            return Some(ImageSrc::svg_markup(svg));
                        }
                    }
                }
                let want = agent_name.to_lowercase();
                for (key, svg) in icons.iter() {
                    let k = key.to_lowercase();
                    if (want.contains(&k) || k.contains(&want)) && nsh_core::svg::size(svg.as_bytes()).is_ok() {
                        return Some(ImageSrc::svg_markup(svg));
                    }
                }
                None
            })
        })
    }

    pub(super) fn conversation_page(self) -> NavPage {
        let title = move || {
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
        };
        let status = move || {
            self.current
                .get()
                .map(|s| {
                    let access = session_access(s.status, s.writable);
                    if s.agent.is_empty() {
                        access.to_owned()
                    } else {
                        format!("{} · {access}", s.agent)
                    }
                })
                .unwrap_or_default()
        };
        nav_page()
                .title(title)
                .header_style_with(|s| s.bg(PANEL).text_color(INK).tint_color(BLUE))
                .header_title(
                    view()
                        .items_center()
                        .min_w(px(0.))
                        .gap(px(2.))
                        .child(
                            text(title)
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(16.))
                                .text_color(INK),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(5.))
                                .child(
                                    view()
                                        .accessibility_elements_hidden(true)
                                        .size(px(5.5))
                                        .rounded_full()
                                        .bg(move || {
                                            self.current
                                                .get()
                                                .map(|s| crate::ui::sessions::status_color(s.status))
                                                .unwrap_or(MUTED)
                                        }),
                                )
                                .child(
                                    text(status)
                                        .test_id("chat-status")
                                        .truncate()
                                        .text_size(px(11.5))
                                        .text_color(move || {
                                            match self.current.get().map(|s| s.status) {
                                                Some(Status::Approval) => RED,
                                                Some(Status::Running | Status::Loading) => BLUE,
                                                _ => MUTED,
                                            }
                                        }),
                                ),
                        ),
                )
                .header_right_items(move || {
                    if !self.capabilities.with(|c| c.manage) {
                        return Vec::new();
                    }
                    let pinned = self.current.get().is_some_and(|s| s.pinned);
                    let busy = self.pending.get();
                    vec![
                        HeaderItem::symbol("ellipsis")
                            .key("chat-more")
                            .label(tr("More", "更多"))
                            .menu([
                                MenuItem::new(tr("Rename", "重命名"))
                                    .symbol("pencil")
                                    .disabled(busy)
                                    .on_select(move || self.rename()),
                                MenuItem::new(if pinned {
                                    tr("Unpin", "取消置顶")
                                } else {
                                    tr("Pin", "置顶")
                                })
                                .symbol(if pinned { "pin.slash" } else { "pin" })
                                .disabled(busy)
                                .on_select(move || self.pin_session()),
                                MenuItem::new(tr("Archive", "归档"))
                                    .symbol("archivebox")
                                    .disabled(busy)
                                    .on_select(move || self.archive_session()),
                                MenuItem::new(tr("Delete", "删除"))
                                    .symbol("trash")
                                    .destructive(true)
                                    .disabled(busy)
                                    .on_select(move || self.delete_session()),
                            ]),
                    ]
                })
                .header_right(when(
                    move || self.capabilities.with(|c| c.manage),
                    move || self.more_menu(),
                ))
                .on_dismiss(move || self.leave_conversation())
        .child(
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
                ),
        )
    }
}

fn composer_bottom_padding() -> Points {
    px(10.0)
        + if keyboard_height() > px(0.0) {
            px(0.0)
        } else {
            safe_area().bottom
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;

    #[test]
    fn composer_bottom_padding_drops_safe_area_above_keyboard() -> Result<(), String> {
        #[component]
        fn Fixture() -> impl IntoElement {
            view()
                .w_full()
                .h_full()
                .flex_col()
                .pb_keyboard()
                .child(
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

fn label(name: impl Fn() -> &'static str + 'static) -> impl IntoElement {
    text(name).text_size(px(14.)).text_color(MUTED)
}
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
fn link(
    id: &'static str,
    name: impl Fn() -> &'static str + 'static,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    link_styled(id, name, false, press)
}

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

const ICON_ARROW_UP: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 19V5"/><path d="m5 12 7-7 7 7"/></svg>"#;
const ICON_LIST_PLUS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M3 12h10"/><path d="M3 18h18"/><path d="M18 10v4"/><path d="M16 12h4"/></svg>"#;
const ICON_STOP: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="7" y="7" width="10" height="10" rx="2.5" fill="currentColor"/></svg>"#;
const ICON_SLIDERS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 7h9"/><path d="M17 7h3"/><circle cx="15" cy="7" r="2"/><path d="M4 17h3"/><path d="M11 17h9"/><circle cx="9" cy="17" r="2"/></svg>"#;
const ICON_CHEVRON_DOWN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;
const ICON_MORE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><circle cx="5" cy="12" r="1.9"/><circle cx="12" cy="12" r="1.9"/><circle cx="19" cy="12" r="1.9"/></svg>"#;
const ICON_IMAGE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="3"/><circle cx="8.5" cy="8.5" r="1.5"/><path d="m21 15-5-5L5 21"/></svg>"#;
const ICON_FILE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><path d="M14 2v6h6M8 13h8M8 17h8"/></svg>"#;
