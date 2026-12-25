//! UI: custom title bar + sidebar + main pane (message list / composer / approval bar).

mod automations;
mod bot_avatars;
mod bots;
mod chat;
mod composer;
mod controls;
mod labels;
mod menu;
mod settings;
mod sidebar;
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
use crate::state::workspace_drop::{FolderDropKind, classify_folder_drop, handle_folder_drop};
use crate::state::{SessionMeta, SessionModel, SessionStatus, Store};

const FOLDER_PLUS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="36" height="36" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/><path d="M12 10v6"/><path d="M9 13h6"/></svg>"#;
const DROP_CLOSE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#;

/// Root layout. Called from `app_window().content(..)` where `current_window()` is the main window.
pub fn shell(store: Store) -> impl IntoElement {
    menu::install(store);
    let share = settings::Share::new();
    share.auto_resume(store);
    current_window().on_focus_change(move |focused| {
        if !focused {
            store.clear_folder_drop_preview();
        }
        store.on_window_focus(focused);
    });
    effect(move || {
        let blocked = store.image_preview_signal().get().is_some()
            || store.workspace_settings_signal().get().is_some()
            || store.bot_settings_signal().get().is_some();
        if blocked {
            store.clear_folder_drop_preview();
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
            if store.folder_drop_blocked() {
                store.clear_folder_drop_preview();
                return;
            }
            let kind = classify_folder_drop(&event.uris, &event.links, false);
            if matches!(
                kind,
                FolderDropKind::Workspace(_) | FolderDropKind::MultipleDirs | FolderDropKind::Mixed
            ) {
                store.set_folder_drop_preview(Some(kind));
            } else {
                store.clear_folder_drop_preview();
            }
        })
        .on_file_drag_leave(move || {
            store.schedule_folder_drop_leave();
        })
        .on_file_drop(move |event: &FileDropEvent| {
            store.clear_folder_drop_preview();
            let kind = classify_folder_drop(&event.uris, &event.links, !event.files.is_empty());
            handle_folder_drop(store, kind);
        })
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
        .child(folder_drop_preview_layer(store))
        .child(
            nsh_core::element::desktop::window()
                .id("settings")
                .kind(WindowKind::Dialog)
                .parent("main")
                .default_position(WindowPosition::ParentCenter)
                .default_size(Size {
                    width: px(860.0),
                    height: px(620.0),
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
                        width: px(700.0),
                        height: px(480.0),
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
        .child(share.indicator())
        .child(image_viewer(store))
        .child(folder_drop_notice(store))
}

fn folder_drop_preview_layer(store: Store) -> impl IntoElement {
    view()
        .test_id("workspace-drop-preview")
        .absolute()
        .inset_0()
        .p(px(12.0))
        .pointer_events(PointerEvents::None)
        .accessible(false)
        .child(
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
                    Some(FolderDropKind::Workspace(_)) => theme().primary,
                    _ => theme().muted_foreground.opacity(0.6),
                })
                .bg(move || theme().card)
                .opacity(move || {
                    if store.folder_drop_preview_signal().get().is_some() {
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
                            Some(FolderDropKind::Workspace(_)) => theme().primary,
                            _ => theme().muted_foreground,
                        })
                        .child(controls::control_icon(FOLDER_PLUS_ICON, 36.0)),
                )
                .child(
                    text(move || match store.folder_drop_preview_signal().get() {
                        Some(FolderDropKind::Workspace(_)) => {
                            tr("Drop folder to add workspace", "松开以添加工作区")
                        }
                        Some(FolderDropKind::MultipleDirs) => {
                            tr("Drop one folder at a time", "每次请只拖入一个文件夹")
                        }
                        Some(FolderDropKind::Mixed) => tr(
                            "Drop folders and files separately",
                            "请分开拖入文件夹和文件",
                        ),
                        _ => String::new(),
                    })
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground),
                )
                .child(
                    text(move || match store.folder_drop_preview_signal().get() {
                        Some(FolderDropKind::Workspace(path)) => path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.to_string_lossy().into_owned()),
                        _ => String::new(),
                    })
                    .text_size(px(13.0))
                    .text_color(move || theme().muted_foreground),
                ),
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
                        text("✕")
                            .text_size(px(13.0))
                            .text_color(AdaptiveColor::rgb(0xffffff, 0xffffff)),
                    ),
            )
            .into_element()
    })
}

fn main_pane(store: Store) -> impl IntoElement {
    view()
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
        .gap(px(14.0))
        .px(px(32.0))
        .child(
            text(move || tr("Code with Claude Code, natively", "原生体验，与 Claude Code 一起编程"))
                .role(AccessibilityRole::Header)
                .accessibility_level(1)
                .text_size(px(22.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            text(move || {
                tr(
                    "Open a local folder to get started. Sessions run the local claude in the project directory, with streaming replies and permission approvals right here.",
                    "打开本地文件夹即可开始。会话会在项目目录中运行本地 Agent，并在此处实时显示流式回复和权限审批。",
                )
            })
                .text_size(px(14.0))
                .text_color(move || theme().muted_foreground)
                .text_center(),
        )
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
        .child(chat::messages(store, session))
        .child(composer::composer(store, session))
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
    view()
        .w_full()
        .h(px(48.0))
        .flex_none()
        .px(px(24.0))
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .window_drag(true)
        .child(
            text(move || session.meta.with(|meta| meta.title.clone()))
                .flex_1()
                .text_size(px(14.5))
                .font_weight(FontWeight::SEMIBOLD)
                .truncate(),
        )
        .child(when(
            move || waiting.get() > 0,
            move || {
                text(move || {
                    format!(
                        "● {} {}",
                        waiting.get(),
                        tr("waiting for you", "等待你处理")
                    )
                })
                .role(AccessibilityRole::Status)
                .accessibility_live_region(|| LiveRegion::Polite)
                .text_size(px(11.5))
                .text_color(move || theme().primary)
            },
        ))
        .child(
            text(move || {
                session
                    .meta
                    .with(|meta| meta.provider.display_name().to_owned())
            })
            .text_size(px(12.0))
            .text_color(move || theme().muted_foreground),
        )
        .child(
            text(move || {
                let meta = session.meta.get();
                status_label(&meta)
            })
            .role(AccessibilityRole::Status)
            .accessibility_live_region(|| LiveRegion::Polite)
            .text_size(px(12.0))
            .text_color(move || status_color(&session.meta.get())),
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
        SessionStatus::Idle => theme().muted_foreground,
        SessionStatus::Running => theme().primary,
        SessionStatus::WaitingPermission => theme().destructive,
    }
}

/// Compact token count for status text and tooltips (`1.2K`, `3.4M`).
pub(crate) fn format_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{:.1}K", tokens as f64 / 1_000.0)
    } else {
        tokens.to_string()
    }
}

/// Generation speed in output tokens per second.
pub(crate) fn format_speed(tps: f64) -> String {
    if tps >= 100.0 {
        format!("{tps:.0} tok/s")
    } else {
        format!("{tps:.1} tok/s")
    }
}

pub(crate) use controls::{Button, ButtonTone, ControlSize, IconButton, IconButtonTone};
