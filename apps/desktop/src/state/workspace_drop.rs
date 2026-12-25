use std::fs;
use std::path::{Path, PathBuf};

use crate::i18n::tr;
use nsh_core::prelude::untracked;

use super::Store;
use super::composer::{add_directory_mention, file_uri_to_path};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FolderDropPreviewStyle {
    SidebarWorkspaces,
    PaneWorkspace,
    MessageBox,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FolderDropPreview {
    pub kind: FolderDropKind,
    pub style: FolderDropPreviewStyle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FolderDropKind {
    Workspace(PathBuf),
    Files,
    MultipleDirs,
    Mixed,
    Unsupported,
}

pub(crate) fn classify_folder_drop(
    uris: &[String],
    links: &[String],
    has_files: bool,
) -> FolderDropKind {
    let mut paths = Vec::with_capacity(uris.len());
    for uri in uris {
        let Some(path) = file_uri_to_path(uri) else {
            return FolderDropKind::Unsupported;
        };
        paths.push(path);
    }

    let mut dirs = Vec::new();
    let mut file_count = 0usize;
    for path in paths {
        if path.is_dir() {
            dirs.push(path);
        } else if path.is_file() {
            file_count += 1;
        } else {
            return if dirs.is_empty() {
                FolderDropKind::Unsupported
            } else {
                FolderDropKind::Mixed
            };
        }
    }

    if dirs.is_empty() {
        if file_count > 0 || has_files {
            FolderDropKind::Files
        } else {
            FolderDropKind::Unsupported
        }
    } else if file_count > 0 || has_files || !links.is_empty() {
        FolderDropKind::Mixed
    } else if dirs.len() >= 2 {
        FolderDropKind::MultipleDirs
    } else {
        let path = dirs.pop().unwrap();
        let path = fs::canonicalize(&path).unwrap_or(path);
        FolderDropKind::Workspace(path)
    }
}

pub(crate) fn folder_drop_preview_for(
    kind: FolderDropKind,
    style: FolderDropPreviewStyle,
) -> Option<FolderDropPreview> {
    match kind {
        FolderDropKind::Workspace(_) | FolderDropKind::MultipleDirs | FolderDropKind::Mixed => {
            Some(FolderDropPreview { kind, style })
        }
        FolderDropKind::Files | FolderDropKind::Unsupported => None,
    }
}

pub(crate) fn right_side_preview_style(store: Store) -> FolderDropPreviewStyle {
    if drop_targets_message_box(store) {
        FolderDropPreviewStyle::MessageBox
    } else {
        FolderDropPreviewStyle::PaneWorkspace
    }
}

pub(crate) fn workspace_drop_card_label(preview: &FolderDropPreview) -> String {
    match &preview.kind {
        FolderDropKind::Workspace(_) => tr("Drop folder to add workspace", "松开以添加工作区"),
        FolderDropKind::MultipleDirs => tr("Drop one folder at a time", "每次请只拖入一个文件夹"),
        FolderDropKind::Mixed => tr(
            "Drop folders and files separately",
            "请分开拖入文件夹和文件",
        ),
        _ => String::new(),
    }
}

pub(crate) fn message_box_drop_label(kind: &FolderDropKind) -> String {
    match kind {
        FolderDropKind::Workspace(_) => tr(
            "Drop folder to add to message box",
            "松开以添加目录到输入框",
        ),
        FolderDropKind::MultipleDirs => tr("Drop one folder at a time", "每次请只拖入一个文件夹"),
        FolderDropKind::Mixed => tr(
            "Drop folders and files separately",
            "请分开拖入文件夹和文件",
        ),
        _ => String::new(),
    }
}

pub(crate) fn right_side_drop_enabled(store: Store) -> bool {
    !store.usage_open_signal().get_untracked() && !store.automations_open_signal().get_untracked()
}

pub(crate) fn drop_targets_message_box(store: Store) -> bool {
    right_side_drop_enabled(store) && untracked(|| store.active_session().is_some())
}

pub(crate) fn handle_main_pane_drop(store: Store, kind: FolderDropKind) {
    if !right_side_drop_enabled(store) {
        store.clear_folder_drop_preview();
        return;
    }
    if drop_targets_message_box(store) {
        handle_message_box_drop(store, kind);
    } else {
        handle_folder_drop(store, kind);
    }
}

pub(crate) fn handle_message_box_drop(store: Store, kind: FolderDropKind) {
    store.clear_folder_drop_preview();
    if store.folder_drop_blocked() {
        return;
    }
    if let FolderDropKind::Workspace(path) = &kind
        && drop_targets_message_box(store)
        && let Some(session) = store.active_session()
    {
        let workspace = store
            .active_workspace()
            .map(|workspace| PathBuf::from(workspace.path.get_untracked().as_ref()))
            .unwrap_or_default();
        session
            .draft
            .update(|draft| add_directory_mention(draft, &workspace, path));
        let caret = session.draft.get_untracked().caret;
        store.request_composer_focus(caret);
        store.dismiss_workspace_drop_notice();
        return;
    }
    handle_folder_drop(store, kind);
}

pub(crate) fn handle_folder_drop(store: Store, kind: FolderDropKind) {
    store.clear_folder_drop_preview();
    if store.folder_drop_blocked() {
        return;
    }
    match kind {
        FolderDropKind::Workspace(path) => {
            let target = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            let already_open = store.workspaces_signal().with_untracked(|list| {
                list.iter()
                    .filter(|workspace| workspace.bot_owner.is_none())
                    .any(|workspace| {
                        workspace.path.with_untracked(|value| {
                            let value_str: &str = value.as_ref();
                            let stored = Path::new(value_str);
                            fs::canonicalize(stored)
                                .map(|resolved| resolved == target)
                                .unwrap_or(stored == target)
                        })
                    })
            });
            store.open_dropped_workspace(target, move |result| match result {
                Ok(true) => {
                    if already_open {
                        store.show_workspace_drop_notice(tr(
                            "Workspace already open. Switched to it.",
                            "工作区已打开，已切换到该工作区。",
                        ));
                    } else {
                        store.dismiss_workspace_drop_notice();
                    }
                }
                Ok(false) => store
                    .show_workspace_drop_notice(tr("Could not open folder.", "无法打开文件夹。")),
                Err(error) => store.show_workspace_drop_notice(format!(
                    "{} {error}",
                    tr("Could not open folder.", "无法打开文件夹。")
                )),
            });
        }
        FolderDropKind::MultipleDirs => store.show_workspace_drop_notice(tr(
            "Drop one folder at a time.",
            "每次请只拖入一个文件夹。",
        )),
        FolderDropKind::Mixed => store.show_workspace_drop_notice(tr(
            "Drop folders and files separately.",
            "请分开拖入文件夹和文件。",
        )),
        FolderDropKind::Files => store.show_workspace_drop_notice(tr(
            "To attach files, drop them on the message box.",
            "要附加文件，请拖到输入框。",
        )),
        FolderDropKind::Unsupported => {}
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "peno-workspace-drop-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn uri_of(path: &PathBuf) -> String {
        url::Url::from_file_path(path).unwrap().to_string()
    }

    #[test]
    fn classifies_single_folder_with_spaces_and_non_ascii_as_workspace() {
        let base = temp_dir("single");
        let folder = base.join("peno drop 中文");
        fs::create_dir_all(&folder).unwrap();
        let canonical = fs::canonicalize(&folder).unwrap();

        assert_eq!(
            classify_folder_drop(&[uri_of(&folder)], &[], false),
            FolderDropKind::Workspace(canonical.clone())
        );
        let encoded = format!(
            "FILE://localhost{}",
            uri_of(&folder).trim_start_matches("file://")
        );
        assert_eq!(
            classify_folder_drop(&[encoded], &[], false),
            FolderDropKind::Workspace(canonical)
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn classifies_multiple_directories_and_mixed_payloads_without_workspace() {
        let base = temp_dir("mixed");
        let dir_a = base.join("a");
        let dir_b = base.join("b");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();
        let file = base.join("notes.txt");
        fs::write(&file, b"hi").unwrap();

        assert_eq!(
            classify_folder_drop(&[uri_of(&dir_a), uri_of(&dir_b)], &[], false),
            FolderDropKind::MultipleDirs
        );
        assert_eq!(
            classify_folder_drop(&[uri_of(&dir_a), uri_of(&file)], &[], false),
            FolderDropKind::Mixed
        );
        assert_eq!(
            classify_folder_drop(
                &[uri_of(&dir_a)],
                &["https://example.com".to_owned()],
                false
            ),
            FolderDropKind::Mixed
        );
        assert_eq!(
            classify_folder_drop(&[uri_of(&dir_a)], &[], true),
            FolderDropKind::Mixed
        );
        assert_eq!(
            classify_folder_drop(&[uri_of(&dir_a), uri_of(&dir_b), uri_of(&file)], &[], false),
            FolderDropKind::Mixed
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn classifies_files_promised_files_and_unsupported_drops() {
        let base = temp_dir("unsupported");
        let folder = base.join("folder");
        fs::create_dir_all(&folder).unwrap();
        let file_a = base.join("a.txt");
        let file_b = base.join("b.txt");
        fs::write(&file_a, b"a").unwrap();
        fs::write(&file_b, b"b").unwrap();

        assert_eq!(
            classify_folder_drop(&[uri_of(&file_a)], &[], false),
            FolderDropKind::Files
        );
        assert_eq!(
            classify_folder_drop(&[uri_of(&file_a), uri_of(&file_b)], &[], false),
            FolderDropKind::Files
        );
        assert_eq!(classify_folder_drop(&[], &[], true), FolderDropKind::Files);
        assert_eq!(
            classify_folder_drop(&[], &["https://example.com".to_owned()], false),
            FolderDropKind::Unsupported
        );
        assert_eq!(
            classify_folder_drop(&["https://example.com/x".to_owned()], &[], false),
            FolderDropKind::Unsupported
        );
        assert_eq!(
            classify_folder_drop(
                &[uri_of(&folder), "file://remotehost/tmp/a".to_owned()],
                &[],
                false
            ),
            FolderDropKind::Unsupported
        );
        assert_eq!(
            classify_folder_drop(&[uri_of(&base.join("missing"))], &[], false),
            FolderDropKind::Unsupported
        );
        assert_eq!(
            classify_folder_drop(&[], &[], false),
            FolderDropKind::Unsupported
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn maps_preview_styles_and_labels_by_drop_region() {
        let kind = FolderDropKind::Workspace(PathBuf::from("/tmp/proj"));
        for style in [
            FolderDropPreviewStyle::SidebarWorkspaces,
            FolderDropPreviewStyle::PaneWorkspace,
            FolderDropPreviewStyle::MessageBox,
        ] {
            let preview = folder_drop_preview_for(kind.clone(), style).unwrap();
            assert_eq!(preview.style, style);
        }
        assert!(
            folder_drop_preview_for(FolderDropKind::Files, FolderDropPreviewStyle::MessageBox)
                .is_none()
        );

        let window_label = workspace_drop_card_label(
            &folder_drop_preview_for(kind.clone(), FolderDropPreviewStyle::PaneWorkspace).unwrap(),
        );
        let message_label = message_box_drop_label(&kind);
        assert!(!window_label.is_empty() && !message_label.is_empty());
        assert_ne!(window_label, message_label);
        assert_ne!(
            message_box_drop_label(&FolderDropKind::MultipleDirs),
            message_label
        );
        assert_ne!(
            message_box_drop_label(&FolderDropKind::Mixed),
            message_box_drop_label(&FolderDropKind::MultipleDirs)
        );
    }
}
