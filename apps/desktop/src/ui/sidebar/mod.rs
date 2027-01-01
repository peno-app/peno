//! Navigation state and workspace naming and icons shared with the TSX sidebar.

mod icons;

use nsh_core::element::{LinkedSignal, linked_signal};
use nsh_core::prelude::*;

use crate::agent::provider::ProviderKind;
use crate::state::workspace_drop::FolderDropPreviewStyle;
use crate::state::{AutomationId, MainPane, Store, WorkspaceModel};

pub(crate) use icons::builtin_icon_info;
pub(crate) use relative_time::format_relative_time;

mod relative_time;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Directory {
    Sessions,
    Schedule,
    Bots,
    Usage,
}

#[derive(Clone, Copy)]
pub(super) struct Navigation {
    pub directory: Memo<Option<Directory>>,
    pub automation: LinkedSignal<Option<AutomationId>>,
    pub provider: LinkedSignal<Option<ProviderKind>>,
}

impl Navigation {
    pub fn new(store: Store) -> Self {
        let directory = computed(move || match store.main_pane_signal().get() {
            MainPane::Remote => None,
            MainPane::Usage => Some(Directory::Usage),
            MainPane::Schedule => Some(Directory::Schedule),
            MainPane::Chat if store.bots_open() => Some(Directory::Bots),
            MainPane::Chat => Some(Directory::Sessions),
        });
        // Reset filters on navigation or membership changes, never on a run or quota refresh.
        let tasks = computed(move || {
            store
                .automations_signal()
                .with(|rows| rows.iter().map(|a| a.id).collect::<Vec<_>>())
        });
        let providers = computed(move || {
            store
                .quotas_signal()
                .with(|rows| rows.iter().map(|q| q.provider).collect::<Vec<_>>())
        });
        Self {
            directory,
            automation: linked_signal(move || directory.with(|_| tasks.with(|_| None))),
            provider: linked_signal(move || directory.with(|_| providers.with(|_| None))),
        }
    }
}

pub(crate) fn workspace_folder_name(workspace: &WorkspaceModel) -> String {
    let path = workspace.path.get();
    std::path::Path::new(path.as_ref())
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

pub(crate) fn workspace_display_name(workspace: &WorkspaceModel) -> String {
    workspace
        .name
        .get()
        .filter(|name| !name.is_empty())
        .map(|name| name.to_string())
        .unwrap_or_else(|| workspace_folder_name(workspace))
}

pub(super) fn drop_preview(store: Store) -> impl IntoElement {
    view()
        .test_id("sidebar-workspace-drop-preview")
        .absolute()
        .left(px(6.0))
        .right(px(6.0))
        .top(px(30.0))
        .bottom(px(6.0))
        .min_h(px(260.0))
        .pointer_events(PointerEvents::None)
        .accessible(false)
        .child(super::workspace_drop_overlay_card(
            store,
            FolderDropPreviewStyle::SidebarWorkspaces,
        ))
}
