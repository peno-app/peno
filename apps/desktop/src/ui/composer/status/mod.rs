//! Composer status strip: workspace, Git branch, token speed and context usage.

mod branch_picker;
mod context;
mod git;
mod speed;
mod tooltip;

use super::*;
use context::context_chip;
use git::git_chip;
use speed::speed_chip;

/// Color feedback for interactive status-strip chips: active or pressed turns
/// primary, hover brightens to foreground, rest stays muted.
pub(super) fn status_chip_color(active: bool, hovered: bool, pressed: bool) -> AdaptiveColor {
    if active || pressed {
        theme().primary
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
        .px(px(16.0))
        .py(px(9.0))
        .border_t_1()
        .border_t_color(move || theme().border.opacity(0.25))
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
                    move || workspace.is_some(),
                    move || workspace_chip(workspace.expect("checked by when")),
                ))
                .child(git_chip(store, workspace, git)),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(speed_chip(session))
                .child(context_chip(session)),
        )
}

/// Bottom-left workspace chip showing which workspace the session belongs to.
fn workspace_chip(workspace: WorkspaceModel) -> impl IntoElement {
    view()
        .test_id("composer-workspace")
        .accessible(true)
        .role(AccessibilityRole::Status)
        .label(move || {
            format!(
                "{}: {}",
                tr("Workspace", "工作区"),
                workspace_display_name(&workspace)
            )
        })
        .min_w(px(0.0))
        .max_w(px(200.0))
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .child(
            view()
                .flex_none()
                .text_color(move || theme().muted_foreground)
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
                .text_size(px(11.0))
                .text_color(move || theme().muted_foreground)
                .truncate(),
        )
}
