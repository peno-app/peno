//! UI: custom title bar + sidebar + main pane (message list / composer / approval bar).

mod automations;
mod chat;
mod composer;
mod labels;
mod menu;
mod settings;
mod sidebar;
mod workspace_settings;

use nsh_base::theme;
use nsh_base::button;
use nsh_core::desktop::{
    Backdrop, TitleBarOptions, TitleBarStyle, WindowAttributes, WindowPosition,
};
use nsh_core::element::desktop::current_window;
use nsh_core::prelude::*;
use nsh_core::{GlassEffect, LiveRegion};

use crate::i18n::tr;
use crate::state::{SessionMeta, SessionModel, SessionStatus, Store};

/// Root layout. Called from `app_window().content(..)` where `current_window()` is the main window.
pub fn shell(store: Store) -> impl IntoElement {
    menu::install(store);
    let share = settings::Share::new();
    share.auto_resume(store);
    current_window().on_focus_change(move |focused| store.on_window_focus(focused));

    view()
        .flex_1()
        .w_full()
        .h_full()
        .flex_col()
        .bg(AdaptiveColor::TRANSPARENT)
        .text_color(move || theme().foreground)
        .child(
            view()
                .flex_1()
                .w_full()
                .flex_row()
                .overflow_hidden()
                .child(sidebar::sidebar(store))
                .child(main_pane(store)),
        )
        .child(
            nsh_core::element::desktop::window()
                .id("settings")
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
        .child(
            nsh_core::element::desktop::window()
                .id("workspace-settings")
                .parent("main")
                .default_position(WindowPosition::ParentCenter)
                .default_size(Size {
                    width: px(620.0),
                    height: px(580.0),
                })
                .title(move || tr("Workspace Settings", "工作区设置"))
                .open(move || store.workspace_settings_signal().get().is_some())
                .on_open_change(move |event| {
                    if !event.open {
                        store.close_workspace_settings();
                    }
                })
                .content(move || {
                    if let Some(id) = store.workspace_settings_signal().get()
                        && let Some(workspace) = store.workspace_by_id(id) {
                            return workspace_settings::workspace_settings(store, workspace)
                                .into_element();
                        }
                    view().into_element()
                }),
        )
        .child(share.indicator())
        .child(image_viewer(store))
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
                            let next = (zoom.get_untracked() * (-delta * 0.01).exp())
                                .clamp(0.25, 8.0);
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
                            && event.pressed_button.is_some() {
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
                view()
                    .relative()
                    .mt(px(10.0))
                    .max_w(relative(0.86))
                    .child(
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
                                viewer_tool_button(
                                    "image-viewer-zoom-out",
                                    tr("Zoom out", "缩小"),
                                    "−",
                                    move || set_zoom(zoom.get_untracked() / 1.2),
                                ),
                            )
                            .child(
                                button()
                                    .test_id("image-viewer-zoom-reset")
                                    .accessibility_label(move || {
                                        Some(SharedString::from(tr(
                                            "Reset zoom",
                                            "重置缩放",
                                        )))
                                    })
                                    .min_w(px(52.0))
                                    .px(px(6.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| {
                                        s.bg(AdaptiveColor::rgb(0xffffff, 0xffffff)
                                            .opacity(0.12))
                                    })
                                    .active(|s| s.opacity(0.7))
                                    .on_press(reset)
                                    .child(
                                        text(move || format!("{:.0}%", zoom.get() * 100.0))
                                            .text_size(px(12.0))
                                            .text_color(AdaptiveColor::rgb(
                                                0xffffff, 0xffffff,
                                            )),
                                    ),
                            )
                            .child(
                                viewer_tool_button(
                                    "image-viewer-zoom-in",
                                    tr("Zoom in", "放大"),
                                    "+",
                                    move || set_zoom(zoom.get_untracked() * 1.2),
                                ),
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
                    .w(px(30.0))
                    .h(px(30.0))
                    .rounded_full()
                    .items_center()
                    .justify_center()
                    .bg(AdaptiveColor::rgb(0xf5f5f5, 0xf5f5f5).opacity(0.16))
                    .hover(|s| s.bg(AdaptiveColor::rgb(0xf5f5f5, 0xf5f5f5).opacity(0.28)))
                    .cursor_pointer()
                    .active(|s| s.opacity(0.7))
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

fn viewer_tool_button(
    test_id: &'static str,
    label: String,
    glyph: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(test_id)
        .accessibility_label(move || Some(SharedString::from(label.clone())))
        .w(px(28.0))
        .h(px(26.0))
        .rounded(px(6.0))
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(AdaptiveColor::rgb(0xffffff, 0xffffff).opacity(0.12)))
        .active(|s| s.opacity(0.7))
        .on_press(on_press)
        .child(
            text(glyph)
                .text_size(px(15.0))
                .text_color(AdaptiveColor::rgb(0xffffff, 0xffffff)),
        )
}

fn main_pane(store: Store) -> impl IntoElement {
    view()
        .flex_1()
        .h_full()
        .min_w(px(0.0))
        .flex_col()
        .bg(move || theme().background)
        .child(when(
            move || store.automations_open_signal().get(),
            move || automations::automations_window(store),
        ))
        .child(when(
            move || !store.automations_open_signal().get(),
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
        .child(primary_button_with_label(
            "Open Folder",
            "打开文件夹",
            "Open Folder to Start",
            "打开文件夹以开始",
            move || {
                store.open_folder_dialog();
            },
        ))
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
        .child(when(move || waiting.get() > 0, move || {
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
        }))
        .child(
            text(move || session.meta.with(|meta| meta.provider.display_name().to_owned()))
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

/// Primary-accent button with press feedback.
pub(crate) fn primary_button(
    label_en: &'static str,
    label_zh: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    primary_button_with_label(label_en, label_zh, label_en, label_zh, on_press)
}

pub(crate) fn primary_button_with_label(
    label_en: &'static str,
    label_zh: &'static str,
    accessibility_en: &'static str,
    accessibility_zh: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .px(px(18.0))
        .h(px(36.0))
        .rounded_full()
        .border_curve(BorderCurve::Circular)
        .backdrop_blur(px(20.0))
        .backdrop_saturate(1.4)
        .glass_effect(GlassEffect::Regular.interactive())
        .glass_tint_color(move || Some(theme().primary.opacity(0.78)))
        .bg(AdaptiveColor::TRANSPARENT)
        .items_center()
        .justify_center()
        .active(|s| s.opacity(0.8))
        .cursor_pointer()
        .accessibility_label(move || Some(SharedString::from(tr(accessibility_en, accessibility_zh))))
        .on_press(on_press)
        .child(
            text(move || tr(label_en, label_zh))
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().primary_foreground),
        )
}

/// Secondary button (outlined, no fill).
pub(crate) fn ghost_button(
    label_en: &'static str,
    label_zh: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .px(px(18.0))
        .h(px(36.0))
        .rounded_full()
        .border_curve(BorderCurve::Circular)
        .backdrop_blur(px(20.0))
        .backdrop_saturate(1.4)
        .glass_effect(GlassEffect::Regular.interactive())
        .glass_tint_color(move || Some(theme().foreground.opacity(0.06)))
        .bg(AdaptiveColor::TRANSPARENT)
        .items_center()
        .justify_center()
        .active(|s| s.opacity(0.75))
        .cursor_pointer()
        .accessibility_label(move || Some(SharedString::from(tr(label_en, label_zh))))
        .on_press(on_press)
        .child(
            text(move || tr(label_en, label_zh))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().foreground),
        )
}
