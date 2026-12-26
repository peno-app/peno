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
use crate::state::{SessionMeta, SessionModel, SessionStatus, Store};

const FOLDER_PLUS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="36" height="36" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/><path d="M12 10v6"/><path d="M9 13h6"/></svg>"#;
const DROP_CLOSE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#;

/// Root layout. Called from `app_window().content(..)` where `current_window()` is the main window.
pub fn shell(store: Store) -> impl IntoElement {
    menu::install(store);
    let share = settings::Share::new(store);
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
            || store.workspace_settings_signal().get().is_some()
            || store.bot_settings_signal().get().is_some()
            || store.usage_open_signal().get()
            || store.automations_open_signal().get();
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
                .child(sidebar::sidebar(store))
                .child(main_pane(store)),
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
                    width: px(1040.0),
                    height: px(720.0),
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
                .content(move || settings::settings_panel(store, share)),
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
        .gap(px(10.0))
        .rounded(px(16.0))
        .border_1()
        .border_color(move || match store.folder_drop_preview_signal().get() {
            Some(preview) if matches!(preview.kind, FolderDropKind::Workspace(_)) => {
                crate::ui::theme::brand_accent().opacity(0.55)
            }
            _ => theme().muted_foreground.opacity(0.4),
        })
        .bg(move || theme().card)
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
        .child(
            view()
                .text_color(move || match store.folder_drop_preview_signal().get() {
                    Some(preview) if matches!(preview.kind, FolderDropKind::Workspace(_)) => {
                        crate::ui::theme::brand_accent()
                    }
                    _ => theme().muted_foreground,
                })
                .child(controls::control_icon(FOLDER_PLUS_ICON, 36.0)),
        )
        .child(
            text(move || match store.folder_drop_preview_signal().get() {
                Some(preview) => workspace_drop_card_label(&preview),
                None => String::new(),
            })
            .text_size(px(18.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(move || theme().foreground),
        )
        .child(
            text(move || match store.folder_drop_preview_signal().get() {
                Some(FolderDropPreview {
                    kind: FolderDropKind::Workspace(path),
                    ..
                }) => path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned()),
                _ => String::new(),
            })
            .text_size(px(13.0))
            .text_color(move || theme().muted_foreground),
        )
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

/// Full-window image viewer: click an image in a message, tool card or
/// composer chip to show it large. Wheel or the toolbar zooms (25%-800%),
/// dragging pans a zoomed image, and backdrop press, Escape, double-click
/// or the close button dismiss it.
fn image_viewer(store: Store) -> impl IntoElement {
    let preview = store.image_preview_signal();
    let zoom = signal(1.0f32);
    let pan_x = signal(0.0f32);
    let pan_y = signal(0.0f32);
    let drag_origin = signal(None::<(Point<Points>, f32, f32)>);
    effect(move || {
        let _ = preview.get();
        zoom.set(1.0);
        pan_x.set(0.0);
        pan_y.set(0.0);
        drag_origin.set(None);
    });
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
                    .bg(AdaptiveColor::rgb(0x000000, 0x000000).opacity(0.86))
                    .on_press(move || store.close_image_preview()),
            )
            .child(
                view()
                    .relative()
                    .w(relative(0.86))
                    .h(relative(0.78))
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .on_wheel(move |event: &WheelEvent| {
                        let delta = event.delta.points(px(16.0)).y.0;
                        if delta != 0.0 {
                            let next =
                                (zoom.get_untracked() * (-delta * 0.01).exp()).clamp(0.25, 8.0);
                            zoom.set(next);
                            if next <= 1.0 {
                                pan_x.set(0.0);
                                pan_y.set(0.0);
                            }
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
                view().relative().mt(px(10.0)).max_w(relative(0.86)).child(
                    text(current.alt.clone())
                        .text_size(px(12.0))
                        .text_color(AdaptiveColor::rgb(0xe5e5e5, 0xf5f5f5))
                        .truncate(),
                ),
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
                            .gap(px(4.0))
                            .px(px(6.0))
                            .py(px(4.0))
                            .rounded(px(10.0))
                            .bg(AdaptiveColor::rgb(0x1c1c1e, 0x1c1c1e).opacity(0.88))
                            .border_1()
                            .border_color(AdaptiveColor::rgb(0xffffff, 0xffffff).opacity(0.14))
                            .child(
                                IconButton::new(
                                    "image-viewer-zoom-out",
                                    move || tr("Zoom out", "缩小").to_owned(),
                                    text("−").text_size(px(15.0)),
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
                                    .hover(|s| {
                                        s.bg(AdaptiveColor::rgb(0xffffff, 0xffffff).opacity(0.12))
                                    })
                                    .active(|s| s.opacity(0.65))
                                    .on_press(reset)
                                    .child(
                                        text(move || format!("{:.0}%", zoom.get() * 100.0))
                                            .text_size(px(12.0))
                                            .text_color(AdaptiveColor::rgb(0xffffff, 0xffffff)),
                                    ),
                            )
                            .child(
                                IconButton::new(
                                    "image-viewer-zoom-in",
                                    move || tr("Zoom in", "放大").to_owned(),
                                    text("+").text_size(px(15.0)),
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
                    .top(px(12.0))
                    .right(px(16.0))
                    .w(px(28.0))
                    .h(px(28.0))
                    .rounded(px(8.0))
                    .items_center()
                    .justify_center()
                    .bg(AdaptiveColor::rgb(0xf5f5f5, 0xf5f5f5).opacity(0.16))
                    .hover(|s| s.bg(AdaptiveColor::rgb(0xf5f5f5, 0xf5f5f5).opacity(0.28)))
                    .cursor_pointer()
                    .active(|s| s.opacity(0.65))
                    .on_press(move || store.close_image_preview())
                    .child(
                        view()
                            .text_color(AdaptiveColor::rgb(0xffffff, 0xffffff))
                            .child(controls::control_icon(DROP_CLOSE_ICON, 14.0)),
                    ),
            )
            .into_element()
    })
}

fn main_pane(store: Store) -> impl IntoElement {
    view()
        .test_id("main-pane")
        .relative()
        .flex_1()
        .h_full()
        .min_w(px(0.0))
        .flex_col()
        .bg(move || theme().background)
        .child(when(
            move || store.usage_open_signal().get(),
            move || usage::usage_window(store),
        ))
        .child(when(
            move || store.automations_open_signal().get() && !store.usage_open_signal().get(),
            move || automations::automations_window(store),
        ))
        .child(when(
            move || !store.automations_open_signal().get() && !store.usage_open_signal().get(),
            move || chat_pane(store),
        ))
        .child(right_pane_drop_preview_layer(store))
}

fn chat_pane(store: Store) -> impl IntoElement {
    view()
        .flex_1()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .flex_col()
        .child(dynamic(move || {
            let Some(workspace) = store.active_workspace() else {
                return empty_state(store).into_element();
            };
            let _ = workspace;
            match store.active_session() {
                Some(session) => session_pane(store, session).into_element(),
                None => empty_state(store).into_element(),
            }
        }))
}

fn empty_state(store: Store) -> impl IntoElement {
    view()
        .flex_1()
        .w_full()
        .h_full()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(16.0))
        .px(px(32.0))
        .child(
            image(asset!("logo.png"))
                .w(px(72.0))
                .h(px(72.0))
                .rounded(px(18.0))
                .flex_none(),
        )
        .child(
            text(move || tr("Code with Claude Code, natively", "原生体验，与 Claude Code 一起编程"))
                .role(AccessibilityRole::Header)
                .accessibility_level(1)
                .text_size(px(28.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(
            text(move || {
                tr(
                    "Open a local project to get started, or drop a project folder here to use any coding agent with streaming replies and inline approvals.",
                    "打开本地项目文件夹即可开始，同一个工作区可以使用不同的编程智能体，实时查看回复并处理权限审批。",
                )
            })
                .max_w(px(520.0))
                .text_size(px(15.0))
                .line_height(px(23.0))
                .text_color(move || theme().muted_foreground)
                .text_center(),
        )
        .child(
            view()
                .pt(px(8.0))
                .flex_row()
                .gap(px(12.0))
                .child(
                    Button::new(move || tr("Open Folder", "打开文件夹").to_owned())
                        .accessibility_label(move || tr("Open Folder to Start", "打开文件夹以开始").to_owned())
                        .size(ControlSize::Lg)
                        .tone(ButtonTone::Primary)
                        .on_press(move || {
                            store.open_folder_dialog();
                        })
                        .into_element(),
                )
                .child(when(
                    move || {
                        store
                            .workspaces_signal()
                            .get()
                            .iter()
                            .any(|w| w.bot_owner.is_none())
                    },
                    move || {
                        Button::tr("New Session", "新建会话")
                            .size(ControlSize::Lg)
                            .tone(ButtonTone::Outline)
                            .on_press(move || store.new_session())
                            .into_element()
                    },
                )),
        )
}

fn session_pane(store: Store, session: SessionModel) -> impl IntoElement {
    view()
        .key(format!("session-pane-{}", session.id))
        .flex_1()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .flex_col()
        .child(session_header(store, session))
        .child(
            view()
                .flex_1()
                .w_full()
                .min_h(px(0.0))
                .flex_col()
                .items_center()
                .child(
                    view()
                        .flex_1()
                        .w(relative(0.9))
                        .max_w(px(940.0))
                        .min_w(px(0.0))
                        .flex_col()
                        .child(chat::messages(store, session))
                        .child(composer::composer(store, session)),
                ),
        )
}

fn session_header(store: Store, session: SessionModel) -> impl IntoElement {
    let waiting = computed(move || {
        let mut count = 0usize;
        for workspace in store.workspaces_signal().get() {
            for entry in workspace.sessions.get() {
                if entry.model.attention.get() {
                    count += 1;
                }
            }
        }
        count
    });
    let menu_open = signal(false);
    view()
        .w_full()
        .h(px(60.0))
        .flex_none()
        .px(px(24.0))
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .bg(move || theme().card)
        .border_b_1()
        .border_b_color(move || theme().border.opacity(0.8))
        .window_drag(true)
        .child(
            view()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    view()
                        .flex_none()
                        .text_color(move || theme().muted_foreground)
                        .child(controls::control_icon(FOLDER_HEADER_ICON, 18.0)),
                )
                .child(
                    text(move || {
                        store
                            .active_workspace()
                            .map(|ws| sidebar::workspace_display_name(&ws))
                            .unwrap_or_default()
                    })
                    .flex_shrink(1.0)
                    .text_size(px(14.0))
                    .text_color(move || theme().muted_foreground)
                    .truncate(),
                )
                .child(
                    view()
                        .flex_none()
                        .text_color(move || theme().muted_foreground.opacity(0.75))
                        .child(controls::control_icon(CHEVRON_RIGHT_HEADER_ICON, 14.0)),
                )
                .child(
                    text(move || session.meta.with(|meta| meta.title.clone()))
                        .flex_shrink(1.0)
                        .min_w(px(0.0))
                        .text_size(px(15.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground)
                        .truncate(),
                ),
        )
        .child(view().flex_1().min_w(px(8.0)))
        .child(when(
            move || waiting.get() > 0,
            move || {
                text(move || {
                    format!(
                        "{} {}",
                        waiting.get(),
                        tr("waiting for you", "个会话等待你处理")
                    )
                })
                .role(AccessibilityRole::Status)
                .accessibility_live_region(|| LiveRegion::Polite)
                .text_size(px(12.0))
                .text_color(move || theme::accent_ink())
            },
        ))
        .child(
            view()
                .flex_none()
                .h(px(26.0))
                .px(px(10.0))
                .rounded(px(7.0))
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .bg(move || status_badge_bg(&session.meta.get()))
                .child(
                    text(move || {
                        let meta = session.meta.get();
                        status_label(&meta)
                    })
                    .role(AccessibilityRole::Status)
                    .accessibility_live_region(|| LiveRegion::Polite)
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || status_color(&session.meta.get())),
                ),
        )
        .child(
            view()
                .w(px(1.0))
                .h(px(18.0))
                .mx(px(4.0))
                .bg(move || theme().border),
        )
        .child(header_session_menu(store, session, menu_open))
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
            s.w(px(216.0))
                .p(px(6.0))
                .rounded(px(14.0))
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
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(8.0))
                .text_size(px(13.0))
                .text_color(move || theme().foreground)
                .hover(|s| s.bg(theme().accent))
                .on_select(move || {
                    open.set(false);
                    store.request_rename_active_session();
                })
                .child(text(move || tr("Rename session", "重命名会话"))),
        )
        .child(
            menu_item()
                .test_id("header-session-copy-id")
                .w_full()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(8.0))
                .text_size(px(13.0))
                .text_color(move || theme().foreground)
                .hover(|s| s.bg(theme().accent))
                .on_select(move || {
                    open.set(false);
                    if let Some(id) = session.meta.with_untracked(|m| m.session_id.clone()) {
                        drop(set_clipboard_text(id));
                    }
                })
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

fn status_color(meta: &SessionMeta) -> AdaptiveColor {
    match meta.status {
        SessionStatus::Idle => theme::success_color(),
        SessionStatus::Running => theme::accent_ink(),
        SessionStatus::WaitingPermission => theme::warning_color(),
    }
}

fn status_badge_bg(meta: &SessionMeta) -> AdaptiveColor {
    match meta.status {
        SessionStatus::Idle => theme::success_bg(),
        SessionStatus::Running => crate::ui::theme::brand_accent().opacity(0.16),
        SessionStatus::WaitingPermission => theme::warning_bg(),
    }
}

pub(crate) use controls::{Button, ButtonTone, ControlSize, IconButton, IconButtonTone};
