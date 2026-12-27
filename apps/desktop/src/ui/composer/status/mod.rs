//! Composer status strip: workspace, Git branch, token speed and context usage.

mod branch_picker;
mod context;
mod git;
mod speed;
mod tooltip;

use super::*;
use crate::i18n::reveal_label_en_zh;
use context::context_chip;
use git::git_chip;
use speed::speed_chip;

/// Color feedback for interactive status-strip chips: active or pressed turns
/// primary, hover brightens to foreground, rest stays muted.
pub(super) fn status_chip_color(active: bool, hovered: bool, pressed: bool) -> AdaptiveColor {
    if active || pressed {
        crate::ui::theme::accent_ink()
    } else if hovered {
        theme().foreground
    } else {
        theme().muted_foreground
    }
}

pub(super) fn status_strip(
    store: Store,
    session: SessionModel,
    workspace: Option<WorkspaceModel>,
    git: Option<Signal<Option<GitCheckout>>>,
) -> impl IntoElement {
    view()
        .test_id("composer-status-strip")
        .w_full()
        .min_h(px(30.0))
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(when(
                    move || workspace.is_some() && !session.meta.with(|m| m.draft),
                    move || workspace_chip(workspace.expect("checked by when")),
                ))
                .child(git_chip(store, workspace, git)),
        )
        .child(when(
            move || !session.meta.with(|m| m.draft),
            move || {
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(speed_chip(session))
                    .child(when(
                        move || {
                            session.stats.with(|stats| {
                                stats.live_speed_tps.is_some() || stats.last_speed_tps.is_some()
                            })
                        },
                        status_divider,
                    ))
                    .child(context_chip(session))
            },
        ))
}

/// A metric can be inspected by resting the pointer or activating its
/// keyboard-focusable trigger. Native HoverCard owns placement and dismissal.
fn metric_popover(
    open: Signal<bool>,
    trigger: impl IntoElement,
    content: impl Fn() -> AnyElement + 'static,
) -> impl IntoElement {
    nsh_base::hover_card()
        .open(move || Some(open.get()))
        .on_open_change(move |event: &nsh_base::HoverCardEvent| {
            if let nsh_base::HoverCardEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .open_delay(180.0)
        .close_delay(120.0)
        .placement(Placement::Top)
        .align(Align::End)
        .offset(Points(8.0))
        .margin(Points(8.0))
        .trigger(trigger)
        .child(dynamic(content))
}

fn status_divider() -> impl IntoElement {
    view()
        .w(px(1.0))
        .h(px(12.0))
        .bg(move || theme().input.opacity(0.85))
}

/// Bottom-left workspace chip showing which workspace the session belongs to;
/// clicking reveals it in the system file manager.
fn workspace_chip(workspace: WorkspaceModel) -> impl IntoElement {
    let hovered = signal(false);
    let pressed = signal(false);
    let chip_color = move || status_chip_color(false, hovered.get(), pressed.get());
    let (reveal_en, reveal_zh) = reveal_label_en_zh(try_os());
    button()
        .test_id("composer-workspace")
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{}: {} — {}",
                tr("Workspace", "工作区"),
                workspace_display_name(&workspace),
                tr(reveal_en, reveal_zh)
            )))
        })
        .min_w(px(0.0))
        .max_w(px(200.0))
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .min_h(px(28.0))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
        .on_mouse_leave(move |_: &MouseEvent| {
            hovered.set(false);
            pressed.set(false);
        })
        .on_press_down(move || pressed.set(true))
        .on_press_up(move || pressed.set(false))
        .on_press(move || {
            let path = workspace.path.get_untracked().to_string();
            spawn(async move {
                let _ = reveal_path(path).await;
            });
        })
        .child(
            view()
                .flex_none()
                .text_color(chip_color)
                .transition_colors()
                .child(
                    svg(ImageSrc::svg_markup(FOLDER_ICON))
                        .flex_none()
                        .w(px(14.0))
                        .h(px(14.0)),
                ),
        )
        .child(
            text(move || workspace_display_name(&workspace))
                .min_w(px(0.0))
                .text_size(px(13.0))
                .text_color(chip_color)
                .transition_colors()
                .truncate(),
        )
}
