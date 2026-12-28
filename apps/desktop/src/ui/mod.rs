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
mod remote;
mod settings;
mod sidebar;
pub(crate) mod theme;
pub use theme::brand_tokens;
mod usage;
mod workspace_settings;

use nsh_base::button;
use nsh_base::theme;
use nsh_core::LiveRegion;
use nsh_core::desktop::{
    Backdrop, TitleBarOptions, TitleBarStyle, WindowAttributes, WindowKind, WindowPosition,
};
use nsh_core::element::desktop::current_window;
use nsh_core::prelude::*;

use crate::i18n::tr;
use crate::state::workspace_drop::{
    FolderDropKind, FolderDropPreview, FolderDropPreviewStyle, classify_folder_drop,
    folder_drop_preview_for, handle_main_pane_drop, right_side_drop_enabled,
    right_side_preview_style, workspace_drop_card_label,
};
use crate::state::{MainPane, SessionMeta, SessionModel, SessionStatus, Store};
use sidebar::{Directory, Navigation};

const FOLDER_PLUS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="36" height="36" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/><path d="M12 10v6"/><path d="M9 13h6"/></svg>"#;
const DROP_CLOSE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#;

/// Root layout. Called from `app_window().content(..)` where `current_window()` is the main window.
pub fn shell(store: Store) -> impl IntoElement {
    let navigation = Navigation::new(store);
    menu::install(store, navigation.directory);
    let share = remote::Share::new(store);
    share.auto_resume(store);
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
        .child(daemon_error_banner(store))
        .child(
            view()
                .flex_1()
                .w_full()
                .flex_row()
                .overflow_hidden()
                .child(sidebar::sidebar(store, navigation))
                .child(main_pane(store, navigation, share)),
        )
        // Keep a zero-height reactive anchor so daemon snapshot arrivals
        // produce a commit even when only non-visual session state changed.
        .child(view().h(px(0.0)).w(move || {
            px(if store.revision_signal().get().is_multiple_of(2) {
                0.0
            } else {
                0.01
            })
        }))
        .child(
            nsh_core::element::desktop::window()
                .id("settings")
                .kind(WindowKind::Dialog)
                .parent("main")
                .default_position(WindowPosition::ParentCenter)
                .default_size(Size {
                    width: px(896.0),
                    height: px(732.0),
                })
                .title(move || tr("Settings", "设置"))
                .attributes({
                    let mut bar = TitleBarOptions::default();
                    bar.style = TitleBarStyle::Hidden;
                    bar.height = Some(px(48.0));
                    bar.controls_offset = Some(Point {
                        x: Points(17.0),
                        y: Points(17.0),
                    });
                    let mut attributes = WindowAttributes::default();
                    attributes.title_bar = Some(bar);
                    attributes.transparent = Some(true);
                    attributes.backdrop = Some(Backdrop::Sidebar);
                    attributes.min_size = Some(Some(Size {
                        width: px(780.0),
                        height: px(560.0),
                    }));
                    attributes.close_on_escape = Some(true);
                    attributes
                })
                .open(move || store.settings_open_signal().get())
                .on_open_change(move |event| {
                    if !event.open {
                        store.close_settings();
                    }
                })
                .content(move || settings::settings_panel(store)),
        )
        .child(dynamic(move || {
            let Some(id) = store.workspace_settings_signal().get() else {
                return view().into_element();
            };
            let Some(workspace) = store.workspace_by_id(id) else {
                return view().into_element();
            };
            untracked(|| workspace_settings::workspace_settings(store, workspace)).into_element()
        }))
        .child(dynamic(move || {
            let Some(target) = store.bot_settings_signal().get() else {
                return view().into_element();
            };
            untracked(|| bots::bot_settings(store, target)).into_element()
        }))
        .child(sidebar::rename_dialog(store))
        .child(image_viewer(store))
        .child(folder_drop_notice(store))
}

fn daemon_error_banner(store: Store) -> impl IntoElement {
    dynamic(move || {
        let Some(message) = store.daemon_error_signal().get() else {
            return view().into_element();
        };
        view()
            .test_id("daemon-error-banner")
            .w_full()
            .flex_none()
            .role(AccessibilityRole::Alert)
            .flex_row()
            .items_center()
            .gap(px(12.0))
            .px(px(16.0))
            .py(px(8.0))
            .bg(move || theme().card)
            .border_b_1()
            .border_b_color(move || theme().destructive.opacity(0.35))
            .child(
                view().flex_1().min_w(px(0.0)).child(
                    text(move || message.clone())
                        .w_full()
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(move || theme().foreground),
                ),
            )
            .child(
                Button::tr("Restart", "重启")
                    .size(ControlSize::Sm)
                    .tone(ButtonTone::Outline)
                    .test_id("daemon-error-restart")
                    .on_press(move || store.restart_desktop())
                    .into_element(),
            )
            .into_element()
    })
}

fn right_pane_drop_preview_layer(store: Store) -> impl IntoElement {
    view()
        .test_id("right-pane-drop-preview")
        .absolute()
        .inset_0()
        .p(px(12.0))
        .pointer_events(PointerEvents::None)
        .accessible(false)
        .child(workspace_drop_overlay_card(
            store,
            FolderDropPreviewStyle::PaneWorkspace,
        ))
}

fn workspace_drop_overlay_card(store: Store, style: FolderDropPreviewStyle) -> impl IntoElement {
    view()
        .w_full()
        .h_full()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_5()
        .rounded(px(22.0))
        .border_2()
        .border_dashed()
        .border_color(move || match store.folder_drop_preview_signal().get() {
            Some(preview) if matches!(preview.kind, FolderDropKind::Workspace(_)) => theme().ring,
            _ => theme().muted_foreground,
        })
        .bg(move || theme().background)
        .opacity(move || {
            if store
                .folder_drop_preview_signal()
                .get()
                .is_some_and(|preview| preview.style == style)
            {
                1.0_f32
            } else {
                0.0_f32
            }
        })
        .transition_opacity()
        .transition_colors()
        .duration(move || if reduce_motion() { 0.0_f32 } else { 140.0_f32 })
        .child(when(
            move || {
                store
                    .folder_drop_preview_signal()
                    .with(|p| p.as_ref().is_some_and(|p| p.style == style))
            },
            chat::welcome::folder_illustration,
        ))
        .child(
            text(move || match store.folder_drop_preview_signal().get() {
                Some(FolderDropPreview {
                    kind: FolderDropKind::Workspace(path),
                    ..
                }) => {
                    let name = path
                        .file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy();
                    if crate::i18n::chinese() {
                        format!("打开 {name}")
                    } else {
                        format!("Open {name}")
                    }
                }
                Some(preview) => workspace_drop_card_label(&preview),
                None => String::new(),
            })
            .text_size(px(27.0))
            .font_weight(FontWeight::SEMIBOLD)
            .max_w(relative(0.9))
            .truncate()
            .text_color(move || theme().foreground),
        )
        .child(when(
            move || {
                matches!(
                    store.folder_drop_preview_signal().get(),
                    Some(FolderDropPreview {
                        kind: FolderDropKind::Workspace(_),
                        ..
                    })
                )
            },
            move || {
                text(move || {
                    tr(
                        "Drop this folder to add it as a workspace.",
                        "松开鼠标，将此文件夹添加为工作区。",
                    )
                })
                .text_base()
                .text_color(move || theme().muted_foreground)
            },
        ))
}

fn folder_drop_notice(store: Store) -> impl IntoElement {
    view()
        .absolute()
        .bottom(px(20.0))
        .w_full()
        .h(px(48.0))
        .flex_row()
        .items_center()
        .justify_center()
        .px(px(24.0))
        .pointer_events(PointerEvents::BoxNone)
        .child(dynamic(move || {
            if store.workspace_drop_notice_signal().get().is_none() {
                return view().into_element();
            }
            view()
                .test_id("workspace-drop-notice")
                .h(px(40.0))
                .role(AccessibilityRole::Status)
                .accessibility_live_region(|| LiveRegion::Polite)
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(10.0))
                .bg(move || theme().card)
                .border_1()
                .border_color(move || theme().border)
                .pointer_events(PointerEvents::Auto)
                .child(
                    text(move || {
                        store
                            .workspace_drop_notice_signal()
                            .get()
                            .unwrap_or_default()
                    })
                    .text_size(px(12.0))
                    .text_color(move || theme().foreground),
                )
                .child(
                    IconButton::new(
                        "workspace-drop-notice-dismiss",
                        || tr("Dismiss", "关闭"),
                        view()
                            .text_color(move || theme().muted_foreground)
                            .child(controls::control_icon(DROP_CLOSE_ICON, 12.0)),
                    )
                    .size(ControlSize::Sm)
                    .on_press(move || store.dismiss_workspace_drop_notice())
                    .into_element(),
                )
                .into_element()
        }))
}

const MINUS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M5 12h14"/></svg>"#;

/// Full-window image viewer: click an image in a message, tool card or
/// composer chip to show it large. Wheel or the toolbar zooms (25%-800%),
/// dragging pans a zoomed image, and backdrop press, Escape, double-click
/// or the close button dismiss it.
fn image_viewer(store: Store) -> impl IntoElement {
    let preview = store.image_preview_signal();
    // Zoom, pan and the drag anchor belong to the current image, not the window.
    use nsh_core::element::linked_signal;
    let zoom = linked_signal(move || preview.with(|_| 1.0f32));
    let pan_x = linked_signal(move || preview.with(|_| 0.0f32));
    let pan_y = linked_signal(move || preview.with(|_| 0.0f32));
    let drag_origin = linked_signal(move || preview.with(|_| None::<(Point<Points>, f32, f32)>));
    let reset = move || {
        zoom.set(1.0);
        pan_x.set(0.0);
        pan_y.set(0.0);
        drag_origin.set(None);
    };
    let set_zoom = move |next: f32| {
        let next = next.clamp(0.25, 8.0);
        zoom.set(next);
        if next <= 1.0 {
            pan_x.set(0.0);
            pan_y.set(0.0);
        }
    };
    dynamic(move || {
        let Some(current) = preview.get() else {
            return view().into_element();
        };
        overlay()
            .test_id("image-viewer")
            .absolute()
            .inset_0()
            .flex_col()
            .items_center()
            .justify_center()
            .on_cancel(move || store.close_image_preview())
            .child(
                view()
                    .test_id("image-viewer-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(theme::SCRIM.opacity(0.92))
                    .on_press(move || store.close_image_preview()),
            )
            .child(
                view()
                    .relative()
                    .w(relative(0.8))
                    .h(relative(0.72))
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .on_wheel(move |event: &WheelEvent| {
                        let delta = event.delta.points(px(16.0)).y.0;
                        if delta != 0.0 {
                            set_zoom(zoom.get_untracked() * (-delta * 0.01).exp());
                        }
                    })
                    .on_press_down(move |event: &PressEvent| {
                        if zoom.get_untracked() > 1.0 {
                            drag_origin.set(Some((
                                event.page_position,
                                pan_x.get_untracked(),
                                pan_y.get_untracked(),
                            )));
                        }
                    })
                    .on_mouse_move(move |event: &MouseEvent| {
                        if let Some((origin, start_x, start_y)) = drag_origin.get()
                            && event.pressed_button.is_some()
                        {
                            pan_x.set(start_x + event.page_position.x.0 - origin.x.0);
                            pan_y.set(start_y + event.page_position.y.0 - origin.y.0);
                        }
                    })
                    .on_press_up(move |_: &PressEvent| drag_origin.set(None))
                    .on_mouse_up(move |_: &MouseEvent| drag_origin.set(None))
                    .child(
                        image(current.src.clone())
                            .w_full()
                            .h_full()
                            .object_fit(ResizeMode::Contain)
                            .rounded(px(6.0))
                            .scale(move || zoom.get())
                            .translate_x(move || px(pan_x.get()))
                            .translate_y(move || px(pan_y.get()))
                            .accessible(true)
                            .label(current.alt.clone())
                            .on_press(move |event: &PressEvent| {
                                if event.clicks >= 2 {
                                    reset();
                                }
                            }),
                    ),
            )
            .child(
                text(current.alt.clone())
                    .absolute()
                    .top(relative(0.055))
                    .max_w(relative(0.78))
                    .text_base()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::rail_foreground)
                    .truncate(),
            )
            .child(
                view()
                    .test_id("image-viewer-toolbar")
                    .absolute()
                    .bottom(px(18.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .flex_row()
                    .justify_center()
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .px_4()
                            .py_2()
                            .rounded_2xl()
                            .bg(theme::rail_bg)
                            .border_1()
                            .border_color(move || theme::rail_foreground().opacity(0.14))
                            .child(
                                IconButton::new(
                                    "image-viewer-zoom-out",
                                    move || tr("Zoom out", "缩小").to_owned(),
                                    controls::control_icon(MINUS_ICON, 20.0),
                                )
                                .size(ControlSize::Md)
                                .tone(IconButtonTone::OnMedia)
                                .on_press(move || set_zoom(zoom.get_untracked() / 1.2))
                                .into_element(),
                            )
                            .child(
                                button()
                                    .test_id("image-viewer-zoom-reset")
                                    .accessibility_label(move || {
                                        Some(SharedString::from(tr("Reset zoom", "重置缩放")))
                                    })
                                    .min_w(px(52.0))
                                    .px(px(6.0))
                                    .py(px(5.0))
                                    .rounded(px(8.0))
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(move || theme::rail_foreground().opacity(0.12)))
                                    .active(|s| s.opacity(0.65))
                                    .on_press(reset)
                                    .child(
                                        text(move || format!("{:.0}%", zoom.get() * 100.0))
                                            .text_size(px(12.0))
                                            .text_color(theme::rail_foreground),
                                    ),
                            )
                            .child(
                                IconButton::new(
                                    "image-viewer-zoom-in",
                                    move || tr("Zoom in", "放大").to_owned(),
                                    controls::control_icon(composer::PLUS_ICON, 20.0),
                                )
                                .size(ControlSize::Md)
                                .tone(IconButtonTone::OnMedia)
                                .on_press(move || set_zoom(zoom.get_untracked() * 1.2))
                                .into_element(),
                            ),
                    ),
            )
            .child(
                button()
                    .test_id("image-viewer-close")
                    .accessibility_label(move || {
                        Some(SharedString::from(tr("Close image", "关闭图片")))
                    })
                    .absolute()
                    .top_6()
                    .right_6()
                    .size(px(48.0))
                    .rounded_xl()
                    .items_center()
                    .justify_center()
                    .hover(|s| s.bg(move || theme::rail_foreground().opacity(0.12)))
                    .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                    .active(|s| s.opacity(0.65))
                    .on_press(move || store.close_image_preview())
                    .child(
                        view()
                            .text_color(theme::rail_foreground)
                            .child(controls::control_icon(DROP_CLOSE_ICON, 23.0)),
                    ),
            )
            .into_element()
    })
}

fn main_pane(store: Store, navigation: Navigation, share: remote::Share) -> impl IntoElement {
    let pane = store.main_pane_signal();
    view()
        .test_id("main-pane")
        .relative()
        .flex_1()
        .h_full()
        .min_w(px(0.0))
        .flex_col()
        .bg(move || theme().background)
        .child(dynamic(move || {
            let active = pane.get();
            untracked(|| match active {
                MainPane::Chat => chat_pane(store).into_element(),
                MainPane::Usage => usage::usage_window(store, navigation.provider).into_element(),
                MainPane::Schedule => {
                    automations::automations_window(store, navigation.automation).into_element()
                }
                MainPane::Remote => remote::page(store, share).into_element(),
            })
        }))
        .child(right_pane_drop_preview_layer(store))
}

fn chat_pane(store: Store) -> impl IntoElement {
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
            None if store.bots_open() => untracked(|| bots::welcome(store)).into_element(),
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
        .pr(move || px(20.0) + nsh_core::element::desktop::title_bar().right)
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
const BOT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M5 7h14q2 0 2 2v9q0 2-2 2H5q-2 0-2-2V9q0-2 2-2ZM12 7V3H9M8 12v3m8-3v3M1 12v4m22-4v4"/></svg>"#;
const PEN_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m4 16-1 5 5-1L21 7l-4-4ZM14 6l4 4"/></svg>"#;

use controls::{Button, ButtonTone, ControlSize, IconButton, IconButtonTone};
