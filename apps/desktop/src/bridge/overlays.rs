//! Window overlays: the folder drop preview and notice, and the image preview.

use nsh_core::element::computed;
use nsh_core::prelude::*;

use super::store;
use crate::i18n::chinese;
use crate::state::workspace_drop::{
    FolderDropKind, FolderDropPreview, FolderDropPreviewStyle, classify_folder_drop,
    folder_drop_preview_for, handle_main_pane_drop, right_side_drop_enabled,
    right_side_preview_style, workspace_drop_card_label,
};
use crate::ui::folder_artwork;

/// The drop target card shown over one zone.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct DropCard {
    /// `pane`, `sidebar`, or empty while nothing is dragged.
    pub zone: String,
    /// What dropping does.
    pub title: String,
    /// The drop adds a workspace.
    pub adds: bool,
    /// The card's illustration as SVG.
    pub artwork: String,
}

/// The image shown full-window.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct Preview {
    /// Image source.
    pub src: String,
    /// Description.
    pub alt: String,
}

/// What the overlays show.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct OverlayState {
    /// The drop preview.
    pub card: DropCard,
    /// Why the last drop did nothing, or what it did.
    pub notice: Option<String>,
    /// The previewed image.
    pub image: Option<Preview>,
}

fn title(preview: &FolderDropPreview) -> String {
    match &preview.kind {
        FolderDropKind::Workspace(path) => {
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy();
            if chinese() {
                format!("打开 {name}")
            } else {
                format!("Open {name}")
            }
        }
        _ => workspace_drop_card_label(preview),
    }
}

fn card(preview: Option<FolderDropPreview>) -> DropCard {
    let zone = preview.as_ref().map_or("", |preview| match preview.style {
        FolderDropPreviewStyle::PaneWorkspace => "pane",
        FolderDropPreviewStyle::SidebarWorkspaces => "sidebar",
        FolderDropPreviewStyle::MessageBox => "",
    });
    DropCard {
        zone: zone.to_owned(),
        title: preview.as_ref().map_or_else(String::new, title),
        adds: preview
            .as_ref()
            .is_some_and(|preview| matches!(preview.kind, FolderDropKind::Workspace(_))),
        artwork: if zone.is_empty() {
            String::new()
        } else {
            folder_artwork()
        },
    }
}

/// Overlay state and commands.
#[module]
pub struct Overlays;

#[module]
impl Overlays {
    /// The overlays' live state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<OverlayState> {
        let store = store();
        computed(move || OverlayState {
            card: card(store.folder_drop_preview_signal().get()),
            notice: store.workspace_drop_notice_signal().get(),
            image: store.image_preview_signal().get().map(|image| Preview {
                src: image.src,
                alt: image.alt,
            }),
        })
    }

    /// Hides the drop notice.
    pub fn dismiss_notice(_cx: &mut ModuleCx) {
        store().dismiss_workspace_drop_notice();
    }

    /// Opens an image in the full-window viewer.
    pub fn open_image(src: String, alt: String, _cx: &mut ModuleCx) {
        store().open_image_preview(src, alt);
    }

    /// Closes the image preview.
    pub fn close_image(_cx: &mut ModuleCx) {
        store().close_image_preview();
    }

    /// Handles files dragged over the main window.
    pub fn drag_enter(uris: Vec<String>, links: Vec<String>, _cx: &mut ModuleCx) {
        let store = store();
        if store.folder_drop_blocked() || !right_side_drop_enabled(store) {
            store.clear_folder_drop_preview();
            return;
        }
        let kind = classify_folder_drop(&uris, &links, false);
        store.set_folder_drop_preview(folder_drop_preview_for(
            kind,
            right_side_preview_style(store),
        ));
    }

    /// Handles the drag leaving the main window.
    pub fn drag_leave(_cx: &mut ModuleCx) {
        store().schedule_folder_drop_leave();
    }

    /// Handles files dropped on the main window.
    pub fn drop(uris: Vec<String>, links: Vec<String>, has_files: bool, _cx: &mut ModuleCx) {
        let store = store();
        store.clear_folder_drop_preview();
        let kind = classify_folder_drop(&uris, &links, has_files);
        handle_main_pane_drop(store, kind);
    }
}
