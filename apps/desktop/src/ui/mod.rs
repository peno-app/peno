//! UI: custom title bar + sidebar + main pane (message list / composer / approval bar).

mod bot_avatars;
pub(crate) mod chat;
pub(crate) mod composer;
mod controls;
mod format;
mod menu;
pub(crate) mod sidebar;
pub(crate) mod theme;
pub use theme::brand_tokens;

use nsh_base::theme;
use nsh_core::element::desktop::current_window;
use nsh_core::element::{create_root, global};
use nsh_core::prelude::*;

use crate::agent::provider::ProviderKind;
use crate::state::workspace_drop::{
    classify_folder_drop, folder_drop_preview_for, handle_main_pane_drop, right_side_drop_enabled,
    right_side_preview_style,
};
use crate::state::{MainPane, Store};
pub(crate) use bot_avatars::avatar_markup;
pub(crate) use chat::welcome::folder_artwork;
use sidebar::Navigation;
pub(crate) use sidebar::{
    Directory, builtin_icon_info, format_relative_time, workspace_display_name,
    workspace_folder_name,
};

#[allow(dead_code)]
const FOLDER_PLUS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="36" height="36" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/><path d="M12 10v6"/><path d="M9 13h6"/></svg>"#;

/// State the sidebar and the panes share. It lives in its own root, like the
/// store, so no single component owns it.
#[derive(Clone, Copy)]
struct Chrome {
    navigation: Navigation,
    /// The directory pane beside the rail is hidden.
    folded: Signal<bool>,
    share: crate::remote::Share,
}

/// The automation picked in the sidebar; `None` shows all.
pub(crate) fn automation_filter(
    store: Store,
) -> nsh_core::element::LinkedSignal<Option<crate::state::AutomationId>> {
    chrome(store).navigation.automation
}

/// The phone pairing state, shared with the Remote page.
pub(crate) fn remote_share(store: Store) -> crate::remote::Share {
    chrome(store).share
}

/// Which page the navigation rail highlights; `None` is the Remote page.
pub(crate) fn rail_directory(store: Store) -> nsh_core::element::Memo<Option<Directory>> {
    chrome(store).navigation.directory
}

/// Whether the directory pane is hidden.
pub(crate) fn directory_folded(store: Store) -> Signal<bool> {
    chrome(store).folded
}

/// The usage provider picked in the sidebar; `None` shows all.
pub(crate) fn provider_filter(
    store: Store,
) -> nsh_core::element::LinkedSignal<Option<ProviderKind>> {
    chrome(store).navigation.provider
}

fn chrome(store: Store) -> Chrome {
    let slot = global::<Option<Chrome>>();
    if let Some(chrome) = slot.get_untracked() {
        return chrome;
    }
    let (_, chrome) = create_root(|| {
        let share = crate::remote::Share::new(store);
        share.auto_resume(store);
        Chrome {
            navigation: Navigation::new(store),
            folded: signal(false),
            share,
        }
    });
    slot.set(Some(chrome));
    chrome
}

fn install_window_hooks(store: Store) {
    menu::install(store, chrome(store).navigation.directory);
    #[cfg(target_os = "macos")]
    {
        let settings_open = store.settings_open_signal();
        let owner = Owner::current();
        effect(move || {
            let open = settings_open.get();
            owner.run(|| {
                spawn(async move {
                    let _ = run_on_main_thread(move || {
                        if open {
                            crate::macos_window_drag::install_for_settings_window();
                        } else {
                            crate::macos_window_drag::cleanup();
                        }
                    })
                    .await;
                });
            });
        });
    }
    current_window().on_focus_change(move |focused| {
        if !focused {
            store.clear_folder_drop_preview();
        }
        store.on_window_focus(focused);
    });
    effect(move || {
        let blocked = store.image_preview_signal().get().is_some()
            || store.rename_target().get().is_some()
            || store.workspace_settings_signal().get().is_some()
            || store.bot_settings_signal().get().is_some()
            || store.main_pane_signal().get() != MainPane::Chat;
        if blocked {
            drop(set_timeout(std::time::Duration::ZERO, move || {
                store.clear_folder_drop_preview();
            }));
        }
    });
}

/// The window root: installs the window's hooks and takes dropped folders.
#[component]
pub fn WorkspaceDropZone(props: WorkspaceDropZoneProps) -> impl IntoElement {
    let store = crate::bridge::store();
    install_window_hooks(store);
    view()
        .test_id("workspace-drop-root")
        .flex_1()
        .w_full()
        .h_full()
        .flex_col()
        .bg(AdaptiveColor::TRANSPARENT)
        .text_color(move || theme().foreground)
        .on_file_drag_enter(move |event: &FileDragEvent| {
            if store.folder_drop_blocked() || !right_side_drop_enabled(store) {
                store.clear_folder_drop_preview();
                return;
            }
            let kind = classify_folder_drop(&event.uris, &event.links, false);
            store.set_folder_drop_preview(folder_drop_preview_for(
                kind,
                right_side_preview_style(store),
            ));
        })
        .on_file_drag_leave(move || store.schedule_folder_drop_leave())
        .on_file_drop(move |event: &FileDropEvent| {
            store.clear_folder_drop_preview();
            let kind = classify_folder_drop(&event.uris, &event.links, !event.files.is_empty());
            handle_main_pane_drop(store, kind);
        })
        .child(props.children)
}

/// The props of [`WorkspaceDropZone`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct WorkspaceDropZoneProps {
    /// The window's content.
    pub children: Prop<Children>,
}

fn with_active_session(
    render: impl Fn(crate::state::Store, crate::state::SessionModel) -> AnyElement + 'static,
) -> impl IntoElement {
    let store = crate::bridge::store();
    view().child(dynamic(move || {
        let Some(session) = store.active_session() else {
            return view().into_element();
        };
        untracked(|| render(store, session))
    }))
}

/// Permission approval bar mounted by the TSX composer.
#[component]
pub fn ComposerPermissionBar() -> impl IntoElement {
    with_active_session(|_store, _session| composer::composer_permission_bar().into_element())
}

/// Queue panel and voice notice mounted by the TSX composer.
#[component]
pub fn ComposerQueueAndVoice() -> impl IntoElement {
    with_active_session(|_store, _session| composer::composer_queue_and_voice().into_element())
}

/// Read-only card mounted by the TSX composer.
#[component]
pub fn ComposerReadOnlyCard() -> impl IntoElement {
    with_active_session(|_store, _session| composer::composer_read_only_card().into_element())
}

/// Controlled composer input area mounted by the TSX composer.
#[component]
pub fn ComposerInputArea(props: ComposerInputAreaProps) -> impl IntoElement {
    let store = crate::bridge::store();
    view().child(dynamic(move || {
        let Some(session) = store.active_session() else {
            return view().into_element();
        };
        untracked(|| {
            composer::composer_input_area(store, session, props.children.into()).into_element()
        })
    }))
}

/// The props of [`ComposerInputArea`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct ComposerInputAreaProps {
    /// The composer controls row inside the card, below the input.
    pub children: Prop<Children>,
}

/// Add-menu mounted by the TSX composer.
#[component]
pub fn ComposerAddMenu() -> impl IntoElement {
    with_active_session(|store, session| composer::composer_add_menu(store, session).into_element())
}

/// Voice controls mounted by the TSX composer.
#[component]
pub fn ComposerVoiceControls() -> impl IntoElement {
    with_active_session(|store, session| {
        composer::composer_voice_controls(store, session).into_element()
    })
}

/// Workspace/branch/context status strip mounted by the TSX composer.
#[component]
pub fn ComposerStatusStrip() -> impl IntoElement {
    with_active_session(|_store, _session| composer::composer_status_strip().into_element())
}

/// A zero-height reactive anchor, so daemon snapshot arrivals produce a commit
/// even when only non-visual session state changed.
#[component]
pub fn SnapshotAnchor() -> impl IntoElement {
    let store = crate::bridge::store();
    view().h(px(0.0)).w(move || {
        px(if store.revision_signal().get().is_multiple_of(2) {
            0.0
        } else {
            0.01
        })
    })
}

/// Icons shared with the composer.
pub(crate) const EYE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M2 12Q12-4 22 12 12 28 2 12ZM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0"/></svg>"#;
