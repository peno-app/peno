//! UI: custom title bar + sidebar + main pane (message list / composer / approval bar).

mod automations;
mod bot_avatars;
mod bots;
mod chat;
pub(crate) mod composer;
mod controls;
mod format;
mod labels;
mod menu;
mod pickers;
mod settings;
pub(crate) mod sidebar;
pub(crate) mod theme;
pub use automations::AutomationEditor;
pub(crate) use automations::{confirm_delete_automation, describe_cron, format_local_ms};
pub use settings::DefaultConfigPicker;
pub use theme::brand_tokens;

use nsh_base::theme;
use nsh_core::LiveRegion;
use nsh_core::element::desktop::{current_window, title_bar};
use nsh_core::element::{create_root, global};
use nsh_core::prelude::*;

use crate::agent::provider::ProviderKind;
use crate::i18n::tr;
use crate::state::workspace_drop::{
    classify_folder_drop, folder_drop_preview_for, handle_main_pane_drop, right_side_drop_enabled,
    right_side_preview_style,
};
use crate::state::{MainPane, SessionMeta, SessionModel, SessionStatus, Store};
pub(crate) use bot_avatars::avatar_markup;
pub(crate) use chat::welcome::folder_artwork;
use sidebar::Navigation;
pub(crate) use sidebar::{
    Directory, builtin_icon_info, format_relative_time, workspace_display_name,
    workspace_folder_name,
};

const FOLDER_PLUS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="36" height="36" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/><path d="M12 10v6"/><path d="M9 13h6"/></svg>"#;
const BOT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M5 7h14q2 0 2 2v9q0 2-2 2H5q-2 0-2-2V9q0-2 2-2ZM12 7V3H9M8 12v3m8-3v3M1 12v4m22-4v4"/></svg>"#;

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

/// The conversation page (not yet ported to TSX).
#[component]
pub fn ChatPane() -> impl IntoElement {
    chat_content(crate::bridge::store())
}

/// The bot settings dialog (not yet ported to TSX).
#[component]
pub fn BotSettingsHost() -> impl IntoElement {
    let store = crate::bridge::store();
    dynamic(move || {
        let Some(target) = store.bot_settings_signal().get() else {
            return view().into_element();
        };
        untracked(|| bots::bot_settings(store, target)).into_element()
    })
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

fn chat_content(store: Store) -> impl IntoElement {
    let session = computed(move || store.active_session());
    view()
        .flex_1()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .flex_col()
        .child(dynamic(move || match session.get() {
            // Only a session switch owns a new editor. A snapshot updating the
            // draft title, availability or timeline must not replace the input.
            Some(session) => untracked(|| session_pane(store, session)).into_element(),
            None => untracked(|| chat::welcome::empty_state(store)).into_element(),
        }))
}

const CHAT_WIDTH: f32 = 792.0;

pub(crate) fn chat_column() -> View {
    view()
        .w(relative(0.92))
        .max_w(px(CHAT_WIDTH))
        .min_w(px(0.0))
        .self_center()
}

fn session_pane(store: Store, session: SessionModel) -> impl IntoElement {
    let restoring = computed(move || {
        session.history_loading.get()
            && session.items.with(Vec::is_empty)
            && session.meta.with(|m| m.status == SessionStatus::Idle)
    });
    let empty = computed(move || {
        !restoring.get()
            && session
                .meta
                .with(|m| !m.started && m.status == SessionStatus::Idle && m.bot_id.is_none())
            && session.items.with(Vec::is_empty)
    });
    // A draft can still switch agents. A started session is locked to its
    // provider; keep the transcript readable when that agent is disabled.
    let read_only = computed(move || {
        let (locked, provider) = session
            .meta
            .with(|m| (m.started && m.status == SessionStatus::Idle, m.provider));
        locked
            && store.agents_signal().with(|agents| {
                agents
                    .iter()
                    .find(|agent| agent.kind == provider)
                    .is_some_and(|agent| !store.is_status_selectable(agent))
            })
    });
    view()
        .key(format!("session-pane-{}", session.id))
        .flex_1()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .child(session_header(store, session, read_only))
        .child(
            view()
                .flex_1()
                .w_full()
                .min_h(px(0.0))
                .justify_center()
                .child(
                    when(restoring, chat::welcome::restoring_history).otherwise(move || {
                        when(empty, move || chat::welcome::draft_intro(store))
                            .otherwise(move || chat::messages(store, session))
                    }),
                )
                // Keep the same native text input and focus through the first send.
                .child(
                    chat_column()
                        .flex_none()
                        .child(composer::composer(store, session, read_only)),
                )
                .child(when(empty, move || {
                    text(move || {
                        tr(
                            "Type / for commands or @ to include a file.",
                            "输入 / 查看命令，输入 @ 引用文件。",
                        )
                    })
                    .test_id("new-session-hint")
                    .text_center()
                    .text_sm()
                    .text_color(move || theme().muted_foreground)
                    .mt_4()
                    .mb_12()
                    .style_when(move || window().height.0 < 600.0, |s| s.hidden())
                })),
        )
}

fn session_header(store: Store, session: SessionModel, read_only: Memo<bool>) -> impl IntoElement {
    let bot = computed(move || session.meta.with(|meta| meta.bot_id));
    let interrupted = computed(move || {
        session.items.with(|items| {
            items.last().is_some_and(|slot| {
                slot.data.with_untracked(|data| {
                    matches!(data, crate::state::ItemData::TurnResult(result) if result.is_error)
                        || matches!(
                            data,
                            crate::state::ItemData::Notice {
                                tone: crate::agent::reducer::NoticeTone::Error,
                                ..
                            }
                        )
                })
            })
        })
    });
    let menu_open = signal(false);
    let status = computed(move || session.meta.with(|m| m.status));
    view()
        .test_id("session-header")
        .w_full()
        .min_h(px(66.0))
        .flex_none()
        .pl_6()
        .pr(|| px(20.0) + title_bar().right)
        .flex_row()
        .items_center()
        .gap_3()
        .border_b_1()
        .border_b_color(move || theme().border)
        .window_drag(true)
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    view()
                        .flex_none()
                        .text_color(move || theme().muted_foreground)
                        .child(dynamic(move || {
                            controls::control_icon(
                                if bot.get().is_some() {
                                    BOT_ICON
                                } else {
                                    FOLDER_HEADER_ICON
                                },
                                18.0,
                            )
                        })),
                )
                .child(
                    text(move || {
                        if bot.get().is_some() {
                            return tr("Bots", "Bot");
                        }
                        store
                            .active_workspace()
                            .map(|ws| sidebar::workspace_display_name(&ws))
                            .unwrap_or_default()
                    })
                    .max_w(relative(0.35))
                    .flex_shrink(1.0)
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || theme().muted_foreground)
                    .truncate(),
                )
                .child(
                    view()
                        .flex_none()
                        .text_color(move || theme().muted_foreground)
                        .child(controls::control_icon(CHEVRON_RIGHT_HEADER_ICON, 14.0)),
                )
                .child(
                    text(move || {
                        if let Some(id) = bot.get()
                            && session.meta.with(|m| m.bot_home)
                            && let Some(name) = store.bots_signal().with(|bots| {
                                bots.iter().find(|b| b.id == id).map(|b| b.name.clone())
                            })
                        {
                            return name;
                        }
                        session.meta.with(|meta| meta.title.clone())
                    })
                    .test_id("session-header-title")
                    .role(AccessibilityRole::Header)
                    .accessibility_level(1)
                    .flex_shrink(1.0)
                    .min_w(px(0.0))
                    .text_size(px(15.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || theme().foreground)
                    .truncate(),
                ),
        )
        .child(
            view()
                .test_id("session-status")
                .flex_none()
                .flex_row()
                .items_center()
                .gap_2()
                .text_color(move || match status.get() {
                    SessionStatus::Running | SessionStatus::WaitingPermission => {
                        theme::accent_ink()
                    }
                    SessionStatus::Idle if interrupted.get() => theme().destructive,
                    SessionStatus::Idle => theme().muted_foreground,
                })
                .child(dynamic(move || {
                    controls::control_icon(
                        match status.get() {
                            SessionStatus::Running => theme::signal_icon(),
                            SessionStatus::WaitingPermission => ALERT_ICON,
                            SessionStatus::Idle if read_only.get() => EYE_ICON,
                            SessionStatus::Idle if interrupted.get() => ALERT_ICON,
                            SessionStatus::Idle => composer::CHECK_ICON,
                        },
                        16.0,
                    )
                }))
                .child(
                    text(move || match status.get() {
                        SessionStatus::Idle if read_only.get() => tr("Read only", "只读"),
                        SessionStatus::Idle if interrupted.get() => tr("Interrupted", "已中断"),
                        SessionStatus::Idle if session.meta.with(|m| m.draft) => {
                            tr("Ready", "就绪")
                        }
                        _ => session.meta.with(status_label),
                    })
                    .role(AccessibilityRole::Status)
                    .accessibility_live_region(|| LiveRegion::Polite)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            view()
                .w(px(1.0))
                .h(px(18.0))
                .mx(px(4.0))
                .bg(move || theme().border),
        )
        .child(
            view()
                .window_drag(false)
                .child(header_session_menu(store, session, menu_open)),
        )
}

const FOLDER_HEADER_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>"#;
const MORE_HEADER_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><circle cx="5" cy="12" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="19" cy="12" r="1.8"/></svg>"#;
const CHEVRON_RIGHT_HEADER_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;

fn header_session_menu(
    store: Store,
    session: SessionModel,
    open: Signal<bool>,
) -> impl IntoElement {
    use nsh_base::{MenuEvent, menu, menu_item};
    menu()
        .open(move || open.get())
        .on_open_change(move |event: &MenuEvent| {
            if let MenuEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .placement(Placement::Bottom)
        .align(Align::End)
        .offset(Points(6.0))
        .popup_style(|s| {
            s.w(px(246.0))
                .p_2()
                .rounded_2xl()
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(theme().border.opacity(0.6))
                .bg(theme().card)
                .shadow_md()
                .flex_col()
                .gap(px(2.0))
        })
        .flex_none()
        .trigger(
            IconButton::new(
                "header-session-more",
                move || tr("Session actions", "会话操作").to_owned(),
                controls::control_icon(MORE_HEADER_ICON, 18.0),
            )
            .size(ControlSize::Md)
            .tone(IconButtonTone::Default)
            .selected(move || open.get())
            .into_element(),
        )
        .child(
            menu_item()
                .test_id("header-session-rename")
                .w_full()
                .px_3()
                .min_h(px(38.0))
                .flex_row()
                .items_center()
                .gap_3()
                .rounded_lg()
                .text_sm()
                .text_color(move || theme().foreground)
                .focus_visible(|s| s.bg(move || theme().accent))
                .hover(|s| s.bg(move || theme().accent))
                .active(|s| s.opacity(0.75))
                .on_select(move || {
                    open.set(false);
                    store.request_rename_active_session();
                })
                .child(controls::control_icon(PEN_ICON, 17.0))
                .child(text(move || tr("Rename session…", "重命名会话…"))),
        )
        .child(
            menu_item()
                .test_id("header-session-copy-id")
                .w_full()
                .px_3()
                .min_h(px(38.0))
                .flex_row()
                .items_center()
                .gap_3()
                .rounded_lg()
                .text_sm()
                .text_color(move || theme().foreground)
                .focus_visible(|s| s.bg(move || theme().accent))
                .hover(|s| s.bg(move || theme().accent))
                .active(|s| s.opacity(0.75))
                .on_select(move || {
                    open.set(false);
                    if let Some(id) = session.meta.with_untracked(|m| m.session_id.clone()) {
                        drop(set_clipboard_text(id));
                    }
                })
                .disabled(move || session.meta.with(|m| m.session_id.is_none()))
                .disabled_style(|s| s.opacity(0.5))
                .child(controls::control_icon(composer::COPY_ICON, 17.0))
                .child(text(move || tr("Copy session ID", "复制会话 ID"))),
        )
}

fn status_label(meta: &SessionMeta) -> String {
    let cost = meta
        .cost_usd
        .map(|cost| format!(" · ${cost:.3}"))
        .unwrap_or_default();
    match meta.status {
        SessionStatus::Idle => format!("{}{cost}", tr("Idle", "空闲")),
        SessionStatus::Running => tr("Working…", "运行中…"),
        SessionStatus::WaitingPermission => tr("Waiting for approval", "等待审批"),
    }
}

const EYE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M2 12Q12-4 22 12 12 28 2 12ZM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0"/></svg>"#;
const ALERT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10.4 4a1.8 1.8 0 0 1 3.2 0l8 14a2 2 0 0 1-1.6 3H4a2 2 0 0 1-1.6-3ZM12 9v5m0 3v.2"/></svg>"#;
const PEN_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m4 16-1 5 5-1L21 7l-4-4ZM14 6l4 4"/></svg>"#;

use controls::{ControlSize, IconButton, IconButtonTone};
