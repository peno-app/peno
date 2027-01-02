//! Bridge for the per-workspace name and icon settings sheet.
//!
//! Rust owns the workspace list, icon cache, image picking, native confirmation
//! dialogs and command dispatch; TSX renders the sheet and its controls.

use super::super::*;
use super::chat;
use crate::ui::workspace_icons;
use probe::app::WorkspaceIcon as WireWorkspaceIcon;

#[derive(Clone, Copy)]
struct SettingsUi {
    /// `(workspace id, draft name)`: keyed by workspace so opening a different
    /// workspace resets the draft without writing a signal inside an effect.
    name_draft: Signal<Option<(u64, String)>>,
}

pub(super) fn init_settings_ui(_chat: Chat) {
    let slot = global::<Option<SettingsUi>>();
    if slot.get_untracked().is_some() {
        return;
    }
    slot.set(Some(SettingsUi {
        name_draft: signal(None),
    }));
}

fn settings_ui() -> SettingsUi {
    global::<Option<SettingsUi>>()
        .get_untracked()
        .expect("workspace settings UI initialized with the client")
}

fn name_draft(chat: Chat) -> String {
    let id = chat.workspace_settings.get().unwrap_or_default();
    match settings_ui().name_draft.get() {
        Some((draft_id, name)) if draft_id == id => name,
        _ => chat
            .workspaces
            .with(|items| items.iter().find(|w| w.id == id).map(|w| w.name.clone()))
            .unwrap_or_default(),
    }
}

/// A selectable built-in workspace icon.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorkspaceIconChoice {
    pub id: String,
    pub label: String,
    pub markup: String,
    pub selected: bool,
}

/// The workspace settings sheet's live presentation.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorkspaceSettingsState {
    pub open: bool,
    pub title: String,
    pub done_label: String,
    pub close_label: String,
    pub name_label: String,
    pub name_placeholder: String,
    pub name_hint: String,
    pub name: String,
    pub disabled: bool,
    pub icon_label: String,
    pub current_icon_label: String,
    pub current_icon_markup: String,
    pub current_icon_image: String,
    pub icons: Vec<WorkspaceIconChoice>,
    pub upload_label: String,
    pub git_label: String,
    pub clear_label: String,
    pub remove_label: String,
    pub remove_hint: String,
    pub remove_disabled: bool,
}

fn settings_state(chat: Chat) -> WorkspaceSettingsState {
    let id = chat.workspace_settings.get().unwrap_or_default();
    let workspace = chat
        .workspaces
        .with(|items| items.iter().find(|w| w.id == id).cloned());
    let current_icon = workspace.as_ref().and_then(|w| w.icon.clone());
    let current_icon_markup = match &current_icon {
        Some(WireWorkspaceIcon::Builtin { id }) => workspace_icons::workspace_icon_markup(id)
            .unwrap_or(crate::ui::ICON_FOLDER)
            .to_owned(),
        Some(WireWorkspaceIcon::Image { .. }) | None => crate::ui::ICON_FOLDER.to_owned(),
    };
    let current_icon_image = match &current_icon {
        Some(WireWorkspaceIcon::Image { hash }) => chat
            .workspace_icon_cache
            .with(|cache| cache.get(hash).map(|src| src.to_string()))
            .unwrap_or_default(),
        _ => String::new(),
    };
    let icons = workspace_icons::BUILTIN_WORKSPACE_ICONS
        .iter()
        .map(|&icon_id| {
            let (en, zh) = workspace_icons::workspace_icon_label(icon_id);
            WorkspaceIconChoice {
                id: icon_id.to_owned(),
                label: tr(en, zh).to_owned(),
                markup: workspace_icons::workspace_icon_markup(icon_id)
                    .unwrap_or(crate::ui::ICON_FOLDER)
                    .to_owned(),
                selected: matches!(&current_icon, Some(WireWorkspaceIcon::Builtin { id }) if id == icon_id),
            }
        })
        .collect();
    WorkspaceSettingsState {
        open: chat.workspace_settings.with(Option::is_some),
        title: tr("Workspace settings", "工作区设置").to_owned(),
        done_label: tr("Done", "完成").to_owned(),
        close_label: tr("Close", "关闭").to_owned(),
        name_label: tr("Workspace name", "工作区名称").to_owned(),
        name_placeholder: tr("Folder name", "文件夹名称").to_owned(),
        name_hint: tr(
            "Shown in the sidebar. Leave blank to use the folder name.",
            "显示在侧边栏中。留空则使用文件夹名称。",
        )
        .to_owned(),
        name: name_draft(chat),
        disabled: chat.pending.get(),
        icon_label: tr("Workspace icon", "工作区图标").to_owned(),
        current_icon_label: tr("Current icon", "当前图标").to_owned(),
        current_icon_markup,
        current_icon_image,
        icons,
        upload_label: tr("Upload image…", "上传图片…").to_owned(),
        git_label: tr("Use repository icon", "从仓库获取图标").to_owned(),
        clear_label: tr("Use default folder icon", "使用默认文件夹图标").to_owned(),
        remove_label: tr("Remove workspace", "移除工作区").to_owned(),
        remove_hint: tr(
            "Removes it from the sidebar. The folder and session history are kept.",
            "仅从侧边栏移除，不会删除磁盘文件夹和会话历史。",
        )
        .to_owned(),
        remove_disabled: chat.pending.get(),
    }
}

fn save_name(chat: Chat) {
    let Some(id) = chat.workspace_settings.get_untracked() else {
        return;
    };
    let trimmed = match settings_ui().name_draft.get_untracked() {
        Some((draft_id, name)) if draft_id == id => name,
        _ => chat
            .workspace_setting(id)
            .map(|workspace| workspace.name)
            .unwrap_or_default(),
    }
    .trim()
    .to_owned();
    let current = chat
        .workspace_setting(id)
        .map(|workspace| workspace.name)
        .unwrap_or_default();
    if trimmed == current || (trimmed.is_empty() && current.is_empty()) {
        return;
    }
    let name = (!trimmed.is_empty()).then_some(trimmed);
    chat.rename_workspace(id, name);
}

/// The workspace settings sheet's state and commands.
#[module]
pub struct WorkspaceSettings;

#[module]
impl WorkspaceSettings {
    /// The live sheet state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<WorkspaceSettingsState> {
        let chat = chat();
        computed(move || settings_state(chat))
    }

    /// The sheet's open state changed natively.
    pub fn set_open(open: bool, _cx: &mut ModuleCx) {
        let chat = chat();
        if !open {
            chat.workspace_settings.set(None);
            chat.open_workspace_icon_picker();
        }
    }

    /// The name field changed.
    pub fn set_name(name: String, _cx: &mut ModuleCx) {
        let id = chat()
            .workspace_settings
            .get_untracked()
            .unwrap_or_default();
        settings_ui().name_draft.set(Some((id, name)));
    }

    /// Save the name and close the sheet.
    pub fn done(_cx: &mut ModuleCx) {
        let chat = chat();
        save_name(chat);
        chat.workspace_settings.set(None);
    }

    /// Select a built-in workspace icon.
    pub fn select_icon(id: String, _cx: &mut ModuleCx) {
        let chat = chat();
        if let Some(workspace_id) = chat.workspace_settings.get_untracked() {
            chat.set_workspace_icon(workspace_id, Some(id));
        }
    }

    /// Pick an uploaded icon image.
    pub fn upload_image(_cx: &mut ModuleCx) {
        let chat = chat();
        if let Some(workspace_id) = chat.workspace_settings.get_untracked() {
            chat.choose_workspace_icon(workspace_id);
        }
    }

    /// Fetch the icon from the workspace's repository.
    pub fn refresh_git_icon(_cx: &mut ModuleCx) {
        let chat = chat();
        if let Some(workspace_id) = chat.workspace_settings.get_untracked() {
            chat.refresh_workspace_icon(workspace_id);
        }
    }

    /// Restore the default folder icon.
    pub fn clear_icon(_cx: &mut ModuleCx) {
        let chat = chat();
        if let Some(workspace_id) = chat.workspace_settings.get_untracked() {
            chat.set_workspace_icon(workspace_id, None);
        }
    }

    /// Confirm removing the workspace from the sidebar.
    pub fn remove(_cx: &mut ModuleCx) {
        let chat = chat();
        if let Some(workspace_id) = chat.workspace_settings.get_untracked() {
            chat.confirm_remove_workspace(workspace_id);
        }
    }
}

pub(crate) fn register(registry: &mut Registry) {
    registry.module::<WorkspaceSettings>();
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;
    use probe::app::{Session, Status, Workspace};

    #[component]
    fn Fixture() -> impl IntoElement {
        let chat = Chat::new(signal(vec![Route::Home]));
        chat.phase.set(Phase::Online);
        chat.workspaces.set(vec![Workspace {
            id: 7,
            name: "Studio".into(),
            icon: Some(WireWorkspaceIcon::Builtin {
                id: "rocket".into(),
            }),
            sessions: vec![],
            truncated: false,
        }]);
        chat.current.set(Some(Session {
            id: 42,
            title: "Cached session".into(),
            agent: "codex".into(),
            agent_id: None,
            last_message: None,
            status: Status::Idle,
            writable: true,
            pinned: false,
            draft: false,
            updated_at_ms: None,
        }));
        chat.workspace_settings.set(Some(7));
        init_settings_ui(chat);
        view()
            .child(text(move || {
                let state = settings_state(chat);
                format!(
                    "{}|{}|{}|{}|{}|{}",
                    state.open,
                    state.name,
                    state.current_icon_markup.contains("M4.5 16.5"),
                    state.icons.len(),
                    state.icons.iter().any(|i| i.id == "rocket" && i.selected),
                    state.remove_label
                )
            }))
            .child(
                button()
                    .test_id("set-draft")
                    .on_press(move || {
                        settings_ui()
                            .name_draft
                            .set(Some((7, "Draft Studio".into())));
                    })
                    .child(text("Set draft")),
            )
            .child(
                button()
                    .test_id("open-other")
                    .on_press(move || {
                        chat.workspaces.update(|items| {
                            items.push(Workspace {
                                id: 8,
                                name: "Other".into(),
                                icon: None,
                                sessions: vec![],
                                truncated: false,
                            })
                        });
                        chat.workspace_settings.set(Some(8));
                    })
                    .child(text("Open other")),
            )
    }

    #[test]
    fn settings_state_projects_workspace_name_and_builtin_icons() {
        let mut app =
            Headless::start(EngineConfig::new(nsh_testing::windowed_root::<Fixture>())).unwrap();
        app.wait_for("true|Studio|true|8|true|Remove workspace")
            .unwrap();
    }

    #[test]
    fn name_draft_follows_the_open_workspace_without_an_effect() {
        let mut app =
            Headless::start(EngineConfig::new(nsh_testing::windowed_root::<Fixture>())).unwrap();
        app.wait_for("true|Studio|true|8|true|Remove workspace")
            .unwrap();
        app.press("id:set-draft").unwrap();
        app.wait_for("true|Draft Studio|true|8|true|Remove workspace")
            .unwrap();
        app.press("id:open-other").unwrap();
        app.wait_for("true|Other|false|8|false|Remove workspace")
            .unwrap();
    }
}
