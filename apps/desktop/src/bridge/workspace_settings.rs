//! Workspace settings dialog state and commands.

use nsh_core::element::computed;
use nsh_core::file_dialog::FileFilter;
use nsh_core::prelude::*;

use super::store;
use crate::state::{BUILTIN_WORKSPACE_ICONS, Store, WorkspaceIcon, WorkspaceModel};
use crate::ui::sidebar::{builtin_icon_info, workspace_display_name, workspace_folder_name};

/// One built-in workspace icon option.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct IconOption {
    /// Stable icon id.
    pub id: String,
    /// Label in the interface language.
    pub label: String,
    /// SVG data URI or markup using `currentColor`.
    pub svg: String,
}

/// What the workspace settings dialog shows.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorkspaceSettingsState {
    /// The dialog is open.
    pub open: bool,
    /// The workspace being edited.
    pub workspace_id: u64,
    /// Display name (custom name or folder name).
    pub display_name: String,
    /// Folder name shown as the field placeholder.
    pub folder_name: String,
    /// Absolute workspace path.
    pub path: String,
    /// `none`, `builtin` or `image`.
    pub icon_kind: String,
    /// Selected built-in icon id, when any.
    pub icon_id: Option<String>,
    /// Local image path, when the icon is an image.
    pub icon_path: Option<String>,
    /// Remembered agent/model selection, when any.
    pub last_selection: Option<String>,
    /// Built-in icon choices.
    pub icons: Vec<IconOption>,
}

fn closed_state(icons: Vec<IconOption>) -> WorkspaceSettingsState {
    WorkspaceSettingsState {
        open: false,
        workspace_id: 0,
        display_name: String::new(),
        folder_name: String::new(),
        path: String::new(),
        icon_kind: "none".to_owned(),
        icon_id: None,
        icon_path: None,
        last_selection: None,
        icons,
    }
}

fn builtin_icons() -> Vec<IconOption> {
    BUILTIN_WORKSPACE_ICONS
        .iter()
        .map(|id| {
            let (label_en, label_zh, svg) = builtin_icon_info(id);
            IconOption {
                id: (*id).to_owned(),
                label: crate::i18n::tr(label_en, label_zh),
                svg: svg.to_owned(),
            }
        })
        .collect()
}

fn selection_label(workspace: &WorkspaceModel) -> Option<String> {
    workspace
        .last_selection
        .get()
        .map(|selection| match &selection.model {
            Some(model) => format!("{} · {}", selection.provider, model.name),
            None => selection.provider.clone(),
        })
}

fn open_state(store: Store, id: u64, icons: Vec<IconOption>) -> WorkspaceSettingsState {
    let Some(workspace) = store.workspace_by_id(id) else {
        return closed_state(icons);
    };
    let (icon_kind, icon_id, icon_path) = match workspace.icon.get() {
        WorkspaceIcon::None => ("none".to_owned(), None, None),
        WorkspaceIcon::BuiltIn(id) => ("builtin".to_owned(), Some(id), None),
        WorkspaceIcon::Image(path) => ("image".to_owned(), None, Some(path)),
    };
    WorkspaceSettingsState {
        open: true,
        workspace_id: workspace.id,
        display_name: workspace_display_name(&workspace),
        folder_name: workspace_folder_name(&workspace),
        path: workspace.path.get().to_string(),
        icon_kind,
        icon_id,
        icon_path,
        last_selection: selection_label(&workspace),
        icons,
    }
}

fn apply_name(store: Store, workspace: &WorkspaceModel, raw: &str) {
    let trimmed = raw.trim();
    let folder = workspace_folder_name(workspace);
    let current = workspace
        .name
        .get_untracked()
        .filter(|name| !name.is_empty())
        .map(|name| name.to_string());
    if trimmed.is_empty() {
        if current.is_some() {
            store.rename_workspace(workspace.id, Some(String::new()));
        }
        return;
    }
    if current.as_deref() == Some(trimmed) || (current.is_none() && trimmed == folder) {
        return;
    }
    store.rename_workspace(workspace.id, Some(trimmed.to_owned()));
}

/// Workspace settings state and commands.
#[module]
pub struct WorkspaceSettings;

#[module]
impl WorkspaceSettings {
    /// The dialog's live state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<WorkspaceSettingsState> {
        let store = store();
        computed(move || {
            let icons = builtin_icons();
            let Some(id) = store.workspace_settings_signal().get() else {
                return closed_state(icons);
            };
            open_state(store, id, icons)
        })
    }

    /// Closes the dialog without applying the name draft.
    pub fn close(_cx: &mut ModuleCx) {
        store().close_workspace_settings();
    }

    /// Applies the name draft. Blank restores the folder name.
    pub fn rename(workspace: u64, name: String, _cx: &mut ModuleCx) {
        let store = store();
        let Some(workspace) = store.workspace_by_id(workspace) else {
            return;
        };
        apply_name(store, &workspace, &name);
    }

    /// Selects a built-in icon.
    pub fn set_builtin_icon(workspace: u64, icon: String, _cx: &mut ModuleCx) {
        store().set_workspace_icon_builtin(workspace, &icon);
    }

    /// Clears the workspace icon.
    pub fn clear_icon(workspace: u64, _cx: &mut ModuleCx) {
        store().clear_workspace_icon(workspace);
    }

    /// Clears the remembered agent/model selection.
    pub fn clear_selection(workspace: u64, _cx: &mut ModuleCx) {
        store().clear_workspace_selection(workspace);
    }

    /// Opens the image picker and saves the chosen file as the icon.
    pub async fn upload_icon(workspace: u64) -> Result<(), String> {
        let store = store();
        let picked = file_dialog()
            .filter(FileFilter::new(
                "Images",
                ["png", "jpg", "jpeg", "webp", "gif"],
            ))
            .title(crate::i18n::tr("Choose Workspace Icon", "选择工作区图标"))
            .open_file()
            .await;
        match picked {
            Ok(Some(path)) => store.set_workspace_icon_from_file(workspace, &path).await,
            Ok(None) => Ok(()),
            Err(error) => Err(if crate::i18n::chinese() {
                format!("无法打开图片选择器：{error}")
            } else {
                format!("Couldn't open the image picker: {error}")
            }),
        }
    }

    /// Fetches the workspace repository avatar from GitHub.
    pub async fn refresh_icon_from_github(workspace: u64) -> Result<bool, String> {
        store().refresh_workspace_icon_from_github(workspace).await
    }
}
