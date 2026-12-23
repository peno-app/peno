//! Foreground session client. The desktop owns session identity, prompts and history.
use super::*;
use crate::i18n::{
    delete_session_message, link_error, reconnect_progress, reconnect_reason, request_error,
    resume_error, status_label,
};
use crate::ui::{ICON_CHEVRON_RIGHT, ICON_CLOSE, icon, sessions::ICON_PLUS};
use nsh_base::text_view::{MarkdownOptions, TextViewCodeAction};
use nsh_base::{
    AlertDialogInput, MenuPresentation, SelectEntry, SelectItem, SheetEvent, alert_dialog,
    collapsible, menu, menu_item, menu_separator, select, sheet,
};
use nsh_core::element::desktop::MenuItem;
use nsh_core::element::header::HeaderItem;
use nsh_core::notifications::{Notification, NotificationPermission};
use nsh_core::storage::Storage;
use probe::{
    app::{
        ATTACHMENT_CHUNK_BYTES, AgentOption, Capabilities, Command, Decision, Interaction,
        MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS, MAX_PROMPT_BYTES, Message, ModelOption, NoticeTone,
        Problem, Query, Session, SessionControls, Status, ToolStatus, Update, View,
    },
    sessions::{self, Credentials},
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

const LINK_KEY: &str = "session_link_v1";
const PUSH_TOKEN_KEY: &str = "push_token_v1";
const DRAFTS_KEY: &str = "drafts_v1";
mod attachments;
use attachments::{DraftAttachment, PendingPick};
const DIAG_KEY: &str = "reconnect_diag_v1";
const MAX_DIAG_ENTRIES: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum DiagEvent {
    ResumeStarted,
    ConnectStarted,
    AttemptFailed(Failure),
    ConnectionLost(Failure),
    Connected,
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

fn load_link() -> Option<Credentials> {
    Storage::get_item(LINK_KEY).and_then(|text| serde_json::from_str(&text).ok())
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
    address: Signal<String>,
    routes: Signal<Vec<Route>>,
    invitation: Signal<String>,
    phase: Signal<Phase>,
    cancel: Stored<Option<oneshot::Sender<()>>>,
    approval: Stored<Option<oneshot::Sender<()>>>,
    commands: Stored<Option<mpsc::Sender<Command>>>,
    workspace: Signal<String>,
    workspace_count: Signal<usize>,
    workspaces: Signal<Vec<probe::app::Workspace>>,
    active_workspace: Signal<u64>,
    agent: Signal<Option<String>>,
    agent_icons: Signal<BTreeMap<String, String>>,
    sessions: Signal<Vec<Session>>,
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
    timeline: ElementRef,
    follow_animated: Signal<bool>,
    saved: Stored<Option<Credentials>>,
    devices: Signal<Devices>,
    switching: Stored<Option<Target>>,
    permission: Signal<NotificationPermission>,
    settings_available: Signal<bool>,
    relay_push: Signal<Option<bool>>,
    registered: Signal<bool>,
    refresh: Stored<bool>,
    parked_files: Stored<HashMap<String, HashMap<u64, Vec<DraftAttachment>>>>,
    push_token: Signal<String>,
    push_tx: Stored<Option<mpsc::UnboundedSender<String>>>,
    wake: Stored<Arc<Notify>>,
    retry_wake: Stored<Arc<Notify>>,
    notice: Stored<Option<u64>>,
    pending_open: Stored<Option<u64>>,
    started: Stored<bool>,
}

impl Chat {
    pub(super) fn new(address: Signal<String>, routes: Signal<Vec<Route>>) -> Self {
        let devices = Devices::load();
        let saved = devices.current();
        let drafts = devices
            .draft_key()
            .map(|key| load_drafts(&key))
            .unwrap_or_default();
        if let Some(credentials) = &saved {
            address.set(credentials.url.clone());
        }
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
        Self {
            owner: Owner::current(),
            address,
            routes,
            invitation: signal(String::new()),
            phase: signal(phase),
            cancel: stored(None),
            approval: stored(None),
            commands: stored(None),
            workspace: signal(String::new()),
            workspace_count: signal(0),
            workspaces: signal(Vec::new()),
            active_workspace: signal(0),
            agent: signal(None),
            agent_icons: signal(BTreeMap::new()),
            sessions: signal(vec![]),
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
            picked_skill: signal(None),
            skills: signal(Default::default()),
            drafts: stored(drafts),
            devices: signal(devices),
            switching: stored(None),
            permission: signal(NotificationPermission::Default),
            settings_available: signal(false),
            relay_push: signal(None),
            registered: signal(false),
            refresh: stored(false),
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
            timeline: element_ref(),
            follow_animated: signal(false),
            saved: stored(saved),
            push_token: signal(load_push_token()),
            push_tx: stored(None),
            wake: stored(Arc::new(Notify::new())),
            retry_wake: stored(Arc::new(Notify::new())),
            notice: stored(None),
            pending_open: stored(None),
            started: stored(false),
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

    pub(super) fn accept_link(self, link: probe::PairLink) {
        if self.phase.get_untracked() != Phase::Offline {
            if self.saved.with(|v| v.is_some()) {
                self.offer_pairing(link);
            }
            return;
        }
        self.routes.set(vec![Route::Home]);
        self.address.set(link.relay);
        self.invitation.set(link.ticket);
        self.connect();
    }

    fn error_view(self) -> impl IntoElement {
        when(
            move || !self.error.get().is_empty(),
            move || {
                text(move || self.error.get())
                    .test_id("chat-error")
                    .text_size(px(14.))
                    .text_color(RED)
                    .py(px(8.))
            },
        )
    }

    pub(super) fn open_workspaces(self) {
        if self.phase.get_untracked() != Phase::Online {
            return;
        }
        self.routes.update(|routes| {
            if !routes.contains(&Route::Workspaces) {
                routes.push(Route::Workspaces);
            }
        });
        self.workspace_count.set(0);
        self.workspaces.set(Vec::new());
        self.refresh.replace(true);
        self.flush_navigation();
    }

    pub(super) fn select_workspace(self, workspace: u64) {
        if self.pending.get_untracked() {
            return;
        }
        if self.active_workspace.get_untracked() == workspace {
            self.routes
                .update(|routes| routes.retain(|route| *route != Route::Workspaces));
            self.refresh.replace(true);
            self.flush_navigation();
            return;
        }
        self.request(Command::SelectWorkspace { workspace });
    }

    pub(super) fn workspaces_page(self) -> NavPage {
        header_style(
            nav_page()
                .title(|| tr("Workspaces", "工作区"))
                .on_dismiss(move || {
                    self.routes
                        .update(|routes| routes.retain(|route| *route != Route::Workspaces));
                    if self.phase.get_untracked() == Phase::Online {
                        self.refresh.replace(true);
                        self.flush_navigation();
                    }
                }),
        )
        .child(
            scroll().flex_1().w_full().child(
                view()
                    .pl_safe_area_plus(px(16.))
                    .pr_safe_area_plus(px(16.))
                    .pt_4()
                    .pb_safe_area_plus(px(16.))
                    .gap_3()
                    .child(each(
                        move || self.workspaces.get(),
                        |workspace: &probe::app::Workspace| workspace.id,
                        move |workspace, _| {
                            let id = workspace.get_untracked().id;
                            let active = move || self.active_workspace.get() == id;
                            button()
                                .test_id(&format!("workspace-{id}"))
                                .w_full()
                                .min_h_12()
                                .p_4()
                                .flex_row()
                                .items_center()
                                .gap_3()
                                .rounded_2xl()
                                .bg(PANEL)
                                .selected(active)
                                .disabled(move || self.pending.get())
                                .active(|s| s.opacity(0.7))
                                .focus_visible(|s| s.bg(BLUE.opacity(0.12)))
                                .on_press(move || self.select_workspace(id))
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_1()
                                        .child(
                                            text(move || workspace.get().name)
                                                .truncate()
                                                .text_base()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(INK),
                                        )
                                        .child(
                                            text(move || {
                                                if active() {
                                                    tr("Current workspace", "当前工作区")
                                                } else {
                                                    tr("Switch to this workspace", "切换到此工作区")
                                                }
                                            })
                                            .text_sm()
                                            .text_color(MUTED),
                                        ),
                                )
                                .child(when(active, move || icon(ICON_CHECK, 18.0, BLUE)))
                        },
                    ))
                    .child(when(
                        move || self.has_devices(),
                        move || self.devices_button(),
                    ))
                    .child(when(
                        move || self.pending.get() && self.workspaces.with(Vec::is_empty),
                        move || {
                            text(|| tr("Loading workspaces…", "正在加载工作区…"))
                                .px_4()
                                .py_3()
                                .text_sm()
                                .text_color(MUTED)
                        },
                    ))
                    .child(self.error_view()),
            ),
        )
    }

    pub(super) fn home_page(self, routes: Signal<Vec<Route>>) -> NavPage {
        let online = move || self.phase.get() == Phase::Online;
        let title = move || {
            if online() {
                tr("Sessions", "会话")
            } else {
                tr("Connect desktop", "连接桌面")
            }
        };
        let searching = computed(move || self.query.with(Option::is_some));
        nav_page()
            .title(title)
            .header_back_title(title)
            .header_style_with(move |s| {
                s.bg(if online() { PANEL } else { PAPER })
                    .text_color(INK)
                    .tint_color(BLUE)
            })
            .header_title(when(
                move || online() && searching.get(),
                move || self.session_search(),
            ))
            .header_right_items(move || self.session_header_items(searching.get()))
            .header_right(when(online, move || self.session_actions(searching)))
            .child(
                view()
                    .flex_1()
                    .w_full()
                    .items_center()
                    .pl_safe_area()
                    .pr_safe_area()
                    .bg(move || if online() { PANEL } else { PAPER })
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
                                        .child(self.pairing(routes))
                                },
                            )),
                    ),
            )
    }

    pub(super) fn conversation_page(self) -> NavPage {
        let title = move || self.current.get().map(|s| s.title).unwrap_or_default();
        let status = move || {
            self.current
                .get()
                .map(|s| format!("{} · {}", s.agent, status_label(s.status)))
                .unwrap_or_default()
        };
        header_style(
            nav_page()
                .title(title)
                .header_title(
                    view()
                        .items_center()
                        .min_w(px(0.))
                        .gap(px(1.))
                        .child(
                            text(title)
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(16.))
                                .text_color(INK),
                        )
                        .child(
                            text(status)
                                .test_id("chat-status")
                                .truncate()
                                .text_size(px(12.))
                                .text_color(move || {
                                    self.current.get().map(|s| tint(s.status)).unwrap_or(MUTED)
                                }),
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
                .on_dismiss(move || self.leave_conversation()),
        )
        .child(
            view()
                .flex_1()
                .w_full()
                .items_center()
                .pl_safe_area()
                .pr_safe_area()
                .pb_keyboard()
                .child(
                    view()
                        .w_full()
                        .flex_1()
                        .max_w(px(620.))
                        .pb_safe_area_plus(px(10.))
                        .child(self.conversation()),
                ),
        )
    }
}

const BLUE_BUTTON: AdaptiveColor = AdaptiveColor::rgb(0x3455d9, 0x435fd5);
const AMBER: AdaptiveColor = AdaptiveColor::rgb(0x9a5b00, 0xf2c14e);

fn tint(status: Status) -> AdaptiveColor {
    match status {
        Status::Idle => MUTED,
        Status::Running => GREEN,
        Status::Loading => BLUE,
        Status::Approval => RED,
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
        .active(|s| s.opacity(0.78))
        .on_press(press)
        .child(
            text(move || name().into())
                .text_size(px(16.))
                .text_color(WHITE)
                .font_weight(FontWeight::SEMIBOLD),
        )
}
fn link(
    id: &'static str,
    name: impl Fn() -> &'static str + 'static,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(id)
        .h(px(44.))
        .items_center()
        .justify_center()
        .active(|s| s.opacity(0.65))
        .on_press(press)
        .child(
            text(name)
                .text_size(px(15.))
                .text_color(BLUE)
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
const ICON_STOP: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="7" y="7" width="10" height="10" rx="2.5" fill="currentColor"/></svg>"#;
const ICON_SLIDERS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 7h9"/><path d="M17 7h3"/><circle cx="15" cy="7" r="2"/><path d="M4 17h3"/><path d="M11 17h9"/><circle cx="9" cy="17" r="2"/></svg>"#;
const ICON_CHEVRON_DOWN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;
const ICON_CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m5 12 4.5 4.5L19 7"/></svg>"#;
const ICON_MORE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><circle cx="5" cy="12" r="1.9"/><circle cx="12" cy="12" r="1.9"/><circle cx="19" cy="12" r="1.9"/></svg>"#;
const ICON_IMAGE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="3"/><circle cx="8.5" cy="8.5" r="1.5"/><path d="m21 15-5-5L5 21"/></svg>"#;
const ICON_FILE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><path d="M14 2v6h6M8 13h8M8 17h8"/></svg>"#;
