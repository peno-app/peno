//! Bridges for the conversation sheets still rendered as TSX overlays.

use super::*;
use crate::chat::controls::{
    effort_display_name, effort_hint_for, permission_description, permission_label,
};

/// One action row in the add-attachment sheet.
#[derive(Clone, PartialEq, JsObject)]
pub struct AttachmentSheetRow {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub icon: String,
    pub chevron: bool,
    pub disabled: bool,
    pub action: String,
}

/// The add-attachment sheet's live state.
#[derive(Clone, PartialEq, JsObject)]
pub struct AttachmentSheetState {
    pub open: bool,
    pub disabled: bool,
    pub title: String,
    pub close_label: String,
    pub accessibility_label: String,
    pub rows: Vec<AttachmentSheetRow>,
}

/// The add-attachment sheet's state and commands.
#[module]
pub struct AttachmentSheet;

#[module]
impl AttachmentSheet {
    /// The live sheet state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<AttachmentSheetState> {
        let chat = chat();
        computed(move || {
            let disabled = chat.pending.get() || chat.picking.get();
            AttachmentSheetState {
                open: chat.attach_sheet_open.get(),
                disabled,
                title: tr("Add to message", "添加到消息").to_owned(),
                close_label: tr("Close", "关闭").to_owned(),
                accessibility_label: tr("Add an attachment", "添加附件").to_owned(),
                rows: vec![
                    AttachmentSheetRow {
                        id: "chat-pick-photos".to_owned(),
                        title: tr("Choose photos", "选择照片").to_owned(),
                        detail: tr("Select from your library", "从照片图库中选择").to_owned(),
                        icon: "image".to_owned(),
                        chevron: true,
                        disabled,
                        action: "photos".to_owned(),
                    },
                    AttachmentSheetRow {
                        id: "chat-pick-files".to_owned(),
                        title: tr("Choose files", "选择文件").to_owned(),
                        detail: tr("Browse documents", "浏览文稿和文件").to_owned(),
                        icon: "file".to_owned(),
                        chevron: true,
                        disabled,
                        action: "files".to_owned(),
                    },
                    AttachmentSheetRow {
                        id: "chat-voice-sheet".to_owned(),
                        title: tr("Voice input", "语音输入").to_owned(),
                        detail: tr("Dictate into your draft", "将语音转为草稿文字").to_owned(),
                        icon: "mic".to_owned(),
                        chevron: false,
                        disabled,
                        action: "voice".to_owned(),
                    },
                ],
            }
        })
    }

    /// The open state changed natively (backdrop, swipe or Escape).
    pub fn set_open(open: bool, _cx: &mut ModuleCx) {
        chat().attach_sheet_open.set(open);
    }

    /// The sheet finished closing; start the deferred system picker.
    pub fn closed(_cx: &mut ModuleCx) {
        let chat = chat();
        chat.attach_sheet_open.set(false);
        chat.open_pending_picker();
    }

    /// Choose photos or files, or start voice dictation.
    pub fn choose(action: String, _cx: &mut ModuleCx) {
        let chat = chat();
        match action.as_str() {
            "photos" => chat.choose(true),
            "files" => chat.choose(false),
            "voice" => {
                chat.attach_sheet_open.set(false);
                chat.start_voice();
            }
            _ => {}
        }
    }
}

/// One row in the chat options sheet.
#[derive(Clone, PartialEq, JsObject)]
pub struct OptionsRow {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub value: String,
    pub icon: String,
    pub icon_markup: String,
    pub monogram: String,
    pub selected: bool,
    pub disabled: bool,
    pub kind: String,
    pub action: String,
}

/// The chat options sheet's live state.
#[derive(Clone, PartialEq, JsObject)]
pub struct OptionsSheetState {
    pub open: bool,
    pub page: String,
    pub container_id: String,
    pub title: String,
    pub back_label: String,
    pub done_label: String,
    pub close_label: String,
    pub accessibility_label: String,
    pub search_visible: bool,
    pub search_value: String,
    pub search_label: String,
    pub empty_label: String,
    pub refresh_label: String,
    pub rows: Vec<OptionsRow>,
}

#[derive(Clone, Copy)]
struct OptionsUi {
    query: Signal<String>,
}

pub(super) fn init_options_ui() {
    let slot = global::<Option<OptionsUi>>();
    if slot.get_untracked().is_some() {
        return;
    }
    slot.set(Some(OptionsUi {
        query: signal(String::new()),
    }));
}

fn options_ui() -> OptionsUi {
    global::<Option<OptionsUi>>()
        .get_untracked()
        .expect("options UI initialized with the client")
}

fn options_page_name(page: OptionsPage) -> &'static str {
    match page {
        OptionsPage::Home => "home",
        OptionsPage::Workspace => "workspace",
        OptionsPage::Agent => "agent",
        OptionsPage::Model => "model",
        OptionsPage::Effort => "effort",
        OptionsPage::Permission => "permission",
    }
}

fn options_container_id(page: OptionsPage) -> &'static str {
    match page {
        OptionsPage::Home => "chat-options-home",
        OptionsPage::Workspace => "chat-options-workspaces",
        OptionsPage::Agent => "chat-options-agents",
        OptionsPage::Model => "chat-options-models",
        OptionsPage::Effort => "chat-options-efforts",
        OptionsPage::Permission => "chat-options-permissions",
    }
}

fn options_title(page: OptionsPage) -> String {
    match page {
        OptionsPage::Home => tr("Chat options", "聊天选项").to_owned(),
        OptionsPage::Workspace => i18n::workspace().to_owned(),
        OptionsPage::Agent => i18n::agent().to_owned(),
        OptionsPage::Model => tr("Model", "模型").to_owned(),
        OptionsPage::Effort => tr("Reasoning effort", "思考强度").to_owned(),
        OptionsPage::Permission => tr("Permissions", "权限").to_owned(),
    }
}

fn options_state(chat: Chat) -> OptionsSheetState {
    let page = chat.options_page.get();
    let disabled = chat.pending.get() || chat.phase.get() != Phase::Online;
    let mut rows = Vec::new();
    let mut search_visible = false;
    let mut search_value = String::new();
    let mut empty_label = String::new();
    match page {
        OptionsPage::Home => {
            let draft = chat.current.with(|s| s.as_ref().is_some_and(|s| s.draft));
            if draft {
                rows.push(OptionsRow {
                    id: "chat-options-workspace".to_owned(),
                    title: i18n::workspace().to_owned(),
                    detail: String::new(),
                    value: chat.workspace.get(),
                    icon: "folder".to_owned(),
                    icon_markup: String::new(),
                    monogram: String::new(),
                    selected: false,
                    disabled,
                    kind: "summary".to_owned(),
                    action: "page:workspace".to_owned(),
                });
                rows.push(OptionsRow {
                    id: "chat-options-agent".to_owned(),
                    title: i18n::agent().to_owned(),
                    detail: String::new(),
                    value: chat
                        .current
                        .with(|s| s.as_ref().map(|s| s.agent.clone()).unwrap_or_default()),
                    icon: "spark".to_owned(),
                    icon_markup: String::new(),
                    monogram: String::new(),
                    selected: false,
                    disabled,
                    kind: "summary".to_owned(),
                    action: "page:agent".to_owned(),
                });
            }
            if chat.controls.with(|c| !c.models.is_empty()) {
                rows.push(OptionsRow {
                    id: "chat-options-model".to_owned(),
                    title: tr("Model", "模型").to_owned(),
                    detail: String::new(),
                    value: chat.model_summary(),
                    icon: "spark".to_owned(),
                    icon_markup: String::new(),
                    monogram: String::new(),
                    selected: false,
                    disabled,
                    kind: "summary".to_owned(),
                    action: "page:model".to_owned(),
                });
            }
            if chat
                .controls
                .with(|c| c.allow_default_effort || !c.effort_options.is_empty())
            {
                rows.push(OptionsRow {
                    id: "chat-options-effort".to_owned(),
                    title: tr("Reasoning effort", "思考强度").to_owned(),
                    detail: String::new(),
                    value: chat.effort_summary(),
                    icon: "clock".to_owned(),
                    icon_markup: String::new(),
                    monogram: String::new(),
                    selected: false,
                    disabled,
                    kind: "summary".to_owned(),
                    action: "page:effort".to_owned(),
                });
            }
            if chat.controls.with(|c| !c.permission_modes.is_empty()) {
                rows.push(OptionsRow {
                    id: "chat-options-permission".to_owned(),
                    title: tr("Permissions", "权限").to_owned(),
                    detail: String::new(),
                    value: chat.permission_summary(),
                    icon: "shield".to_owned(),
                    icon_markup: String::new(),
                    monogram: String::new(),
                    selected: false,
                    disabled,
                    kind: "summary".to_owned(),
                    action: "page:permission".to_owned(),
                });
            }
        }
        OptionsPage::Workspace => {
            let query = options_ui().query.get();
            search_value = query.clone();
            search_visible = chat.workspaces.with(|list| list.len() > 5);
            empty_label = i18n::no_matching_workspaces().to_owned();
            let needle = query.trim().to_lowercase();
            let active = chat.active_workspace.get();
            let mut list: Vec<probe::app::Workspace> = chat.workspaces.with(|items| {
                items
                    .iter()
                    .filter(|w| needle.is_empty() || w.name.to_lowercase().contains(&needle))
                    .cloned()
                    .collect()
            });
            if let Some(at) = list.iter().position(|w| w.id == active) {
                let selected = list.remove(at);
                list.insert(0, selected);
            }
            for workspace in list {
                rows.push(OptionsRow {
                    id: format!("chat-draft-workspace-{}", workspace.id),
                    title: workspace.name,
                    detail: String::new(),
                    value: String::new(),
                    icon: "folder".to_owned(),
                    icon_markup: String::new(),
                    monogram: String::new(),
                    selected: active == workspace.id,
                    disabled,
                    kind: "radio".to_owned(),
                    action: format!("workspace:{}", workspace.id),
                });
            }
        }
        OptionsPage::Agent => {
            let current = chat
                .current
                .with(|s| s.as_ref().map(|s| (s.agent_id.clone(), s.agent.clone())));
            let mut agents = chat.agents.get();
            if let Some((id, name)) = current
                && let Some(at) = agents.iter().position(|a| {
                    id.as_deref() == Some(a.id.as_str())
                        || a.name == name
                        || id.as_deref() == Some(name.as_str())
                })
            {
                let selected = agents.remove(at);
                agents.insert(0, selected);
            }
            for entry in agents {
                let selected = chat.current.with(|s| {
                    s.as_ref().is_some_and(|s| {
                        s.agent_id.as_deref() == Some(entry.id.as_str()) || s.agent == entry.id
                    })
                });
                rows.push(OptionsRow {
                    id: format!("chat-draft-agent-{}", entry.id),
                    title: entry.name.clone(),
                    detail: String::new(),
                    value: String::new(),
                    icon: String::new(),
                    icon_markup: peno_provider_icons::svg(&entry.id)
                        .unwrap_or_default()
                        .to_owned(),
                    monogram: entry
                        .name
                        .trim()
                        .chars()
                        .next()
                        .map(|c| c.to_uppercase().collect())
                        .unwrap_or_else(|| "?".to_owned()),
                    selected,
                    disabled,
                    kind: "radio".to_owned(),
                    action: format!("agent:{}", entry.id),
                });
            }
        }
        OptionsPage::Model => {
            let models = chat.controls.with(|c| c.models.clone());
            for model in models {
                let title = match &model.credit_multiplier {
                    Some(multiplier) => format!("{} · {multiplier}", model.name),
                    None => model.name.clone(),
                };
                let detail = if model.id == "default" {
                    tr("Use the agent’s default", "使用智能体默认模型").to_owned()
                } else {
                    model.provider.clone().unwrap_or_default()
                };
                let selected = chat.controls.with(|c| {
                    c.model.as_ref().is_some_and(|chosen| {
                        chosen.id == model.id && chosen.provider == model.provider
                    })
                });
                let provider = model.provider.clone().unwrap_or_default();
                rows.push(OptionsRow {
                    id: format!("chat-model-{}", model.id),
                    title,
                    detail,
                    value: String::new(),
                    icon: "spark".to_owned(),
                    icon_markup: String::new(),
                    monogram: String::new(),
                    selected,
                    disabled,
                    kind: "radio".to_owned(),
                    action: format!("model:{provider}\u{1f}{}", model.id),
                });
            }
            rows.push(OptionsRow {
                id: "chat-model-refresh".to_owned(),
                title: tr("Refresh models", "刷新模型").to_owned(),
                detail: String::new(),
                value: String::new(),
                icon: "update".to_owned(),
                icon_markup: String::new(),
                monogram: String::new(),
                selected: false,
                disabled,
                kind: "action".to_owned(),
                action: "refresh-models".to_owned(),
            });
        }
        OptionsPage::Effort => {
            if chat.controls.with(|c| c.allow_default_effort) {
                rows.push(OptionsRow {
                    id: "chat-effort-default".to_owned(),
                    title: tr("Default", "默认").to_owned(),
                    detail: tr("Use the model’s default", "使用模型默认的思考深度").to_owned(),
                    value: String::new(),
                    icon: String::new(),
                    icon_markup: String::new(),
                    monogram: String::new(),
                    selected: chat.controls.with(|c| c.effort.is_none()),
                    disabled,
                    kind: "radio".to_owned(),
                    action: "effort:".to_owned(),
                });
            }
            for option in chat.controls.with(|c| c.effort_options.clone()) {
                rows.push(OptionsRow {
                    id: format!("chat-effort-{}", option.id),
                    title: effort_display_name(&option.id, &option.name),
                    detail: effort_hint_for(&option.id)
                        .map(|hint| hint.to_owned())
                        .unwrap_or_default(),
                    value: String::new(),
                    icon: String::new(),
                    icon_markup: String::new(),
                    monogram: String::new(),
                    selected: chat
                        .controls
                        .with(|c| c.effort.as_ref() == Some(&option.id)),
                    disabled,
                    kind: "radio".to_owned(),
                    action: format!("effort:{}", option.id),
                });
            }
        }
        OptionsPage::Permission => {
            for mode in chat.controls.with(|c| c.permission_modes.clone()) {
                let icon = match mode.as_str() {
                    "accept-edits" => "edit",
                    "auto" => "spark",
                    "full-access" => "warning",
                    _ => "shield",
                };
                rows.push(OptionsRow {
                    id: format!("chat-permission-{mode}"),
                    title: permission_label(&mode),
                    detail: permission_description(&mode)
                        .map(|hint| hint.to_owned())
                        .unwrap_or_default(),
                    value: String::new(),
                    icon: icon.to_owned(),
                    icon_markup: String::new(),
                    monogram: String::new(),
                    selected: chat.controls.with(|c| c.permission_mode == mode),
                    disabled,
                    kind: "radio".to_owned(),
                    action: format!("permission:{mode}"),
                });
            }
        }
    }
    OptionsSheetState {
        open: chat.sheet_open.get(),
        page: options_page_name(page).to_owned(),
        container_id: options_container_id(page).to_owned(),
        title: options_title(page),
        back_label: tr("Back", "返回").to_owned(),
        done_label: tr("Done", "完成").to_owned(),
        close_label: tr("Close", "关闭").to_owned(),
        accessibility_label: tr("Chat options", "聊天选项").to_owned(),
        search_visible,
        search_value,
        search_label: i18n::search_workspaces().to_owned(),
        empty_label,
        refresh_label: tr("Refresh models", "刷新模型").to_owned(),
        rows,
    }
}

/// The chat options sheet's state and commands.
#[module]
pub struct OptionsSheet;

#[module]
impl OptionsSheet {
    /// The live options sheet state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<OptionsSheetState> {
        let chat = chat();
        computed(move || options_state(chat))
    }

    /// The open state changed natively.
    pub fn set_open(open: bool, _cx: &mut ModuleCx) {
        let chat = chat();
        chat.sheet_open.set(open);
        if !open {
            chat.options_page.set(OptionsPage::Home);
            options_ui().query.set(String::new());
        }
    }

    /// Go back to the options home page.
    pub fn back(_cx: &mut ModuleCx) {
        chat().show_options_page(OptionsPage::Home);
    }

    /// Close the sheet and return to the options home page.
    pub fn done(_cx: &mut ModuleCx) {
        chat().close_options();
        options_ui().query.set(String::new());
    }

    /// Filter the workspace list.
    pub fn set_query(query: String, _cx: &mut ModuleCx) {
        options_ui().query.set(query);
    }

    /// Apply a row's selection or navigate to a subpage.
    pub fn select(action: String, _cx: &mut ModuleCx) {
        let chat = chat();
        if let Some(page) = action.strip_prefix("page:") {
            let page = match page {
                "workspace" => OptionsPage::Workspace,
                "agent" => OptionsPage::Agent,
                "model" => OptionsPage::Model,
                "effort" => OptionsPage::Effort,
                "permission" => OptionsPage::Permission,
                _ => OptionsPage::Home,
            };
            chat.show_options_page(page);
            return;
        }
        if action == "refresh-models"
            && let Some(session) = chat.current.get_untracked()
        {
            chat.request(Command::RefreshModels {
                session: session.id,
                force: true,
            });
        }
        if let Some(id) = action.strip_prefix("workspace:") {
            if let Ok(id) = id.parse::<u64>() {
                chat.close_options();
                chat.switch_draft_workspace(id);
            }
        } else if let Some(id) = action.strip_prefix("agent:") {
            chat.close_options();
            chat.switch_draft_agent(id.to_owned());
        } else if let Some(value) = action.strip_prefix("model:") {
            if let Some((provider, id)) = value.split_once('\u{1f}') {
                chat.set_model(ModelOption {
                    id: id.to_owned(),
                    name: String::new(),
                    provider: (!provider.is_empty()).then(|| provider.to_owned()),
                    credit_multiplier: None,
                });
                chat.show_options_page(OptionsPage::Home);
            }
        } else if let Some(id) = action.strip_prefix("effort:") {
            chat.set_effort((!id.is_empty()).then(|| id.to_owned()));
            chat.show_options_page(OptionsPage::Home);
        } else if let Some(mode) = action.strip_prefix("permission:") {
            chat.set_permission_mode(mode.to_owned());
            chat.show_options_page(OptionsPage::Home);
        }
    }
}

/// The attachment preview overlay's live state.
#[derive(Clone, PartialEq, JsObject)]
pub struct PreviewState {
    pub open: bool,
    pub kind: String,
    pub name: String,
    pub mime: String,
    pub size: String,
    pub metadata: String,
    pub image: String,
    pub label: String,
    pub close_label: String,
    pub done_label: String,
    pub copy_label: String,
    pub unavailable_label: String,
    pub failed_label: String,
}

/// The attachment preview overlay's state and commands.
#[module]
pub struct Preview;

#[module]
impl Preview {
    /// The selected attachment, if any.
    pub fn state(_cx: &mut ModuleCx) -> Memo<PreviewState> {
        let chat = chat();
        computed(move || {
            let Some(file) = chat.previews.selected.get() else {
                return PreviewState {
                    open: false,
                    kind: String::new(),
                    name: String::new(),
                    mime: String::new(),
                    size: String::new(),
                    metadata: String::new(),
                    image: String::new(),
                    label: String::new(),
                    close_label: String::new(),
                    done_label: String::new(),
                    copy_label: String::new(),
                    unavailable_label: String::new(),
                    failed_label: String::new(),
                };
            };
            let is_image = file.image.is_some();
            let format = file.mime.trim_start_matches("image/").to_ascii_uppercase();
            let metadata = if file.size.is_empty() {
                format.clone()
            } else {
                format!("{}  ·  {format}", file.size)
            };
            PreviewState {
                open: true,
                kind: if is_image { "image" } else { "file" }.to_owned(),
                name: file.name.clone(),
                mime: file.mime.clone(),
                size: file.size.clone(),
                metadata,
                image: file.image.map(|src| src.to_string()).unwrap_or_default(),
                label: if is_image {
                    tr("Image preview", "图片预览").to_owned()
                } else {
                    tr("File details", "文件详情").to_owned()
                },
                close_label: tr("Close", "关闭").to_owned(),
                done_label: tr("Done", "完成").to_owned(),
                copy_label: tr("Copy filename", "复制文件名").to_owned(),
                unavailable_label: tr(
                    "Preview unavailable on this device.",
                    "此设备暂不支持预览该文件。",
                )
                .to_owned(),
                failed_label: tr("Unable to display this image.", "无法显示这张图片。").to_owned(),
            }
        })
    }

    /// Dismiss the preview overlay.
    pub fn close(_cx: &mut ModuleCx) {
        chat().previews.close();
    }

    /// Copy the filename and dismiss the file details sheet.
    pub fn copy_name(_cx: &mut ModuleCx) {
        let chat = chat();
        if let Some(file) = chat.previews.selected.get_untracked() {
            drop(set_clipboard_text(file.name));
        }
        chat.previews.close();
    }
}

pub(crate) fn register(registry: &mut Registry) {
    registry
        .module::<AttachmentSheet>()
        .module::<OptionsSheet>()
        .module::<Preview>();
}
