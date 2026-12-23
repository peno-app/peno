//! Git branch chip: opens the branch picker for branches, copies detached
//! commits on click.

use super::super::*;
use super::branch_picker::{self, BranchPicker};

/// Bottom-left Git branch / detached commit chip.
///
/// Branches open the picker popover; a detached HEAD keeps click-to-copy.
pub(super) fn git_chip(
    store: Store,
    workspace: Option<WorkspaceModel>,
    git: Option<Signal<Option<GitCheckout>>>,
) -> impl IntoElement {
    // Prepare outside the conditional regions below: their children can run
    // under a short-lived owner, which would dispose the picker's key effects.
    let picker: Option<BranchPicker> = workspace
        .zip(git)
        .map(|(workspace, signal)| branch_picker::prepare(store, workspace, signal));
    let checkout = move || git.and_then(|signal| signal.get());
    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .child(when(
            move || matches!(checkout(), Some(GitCheckout::Branch(_))),
            move || {
                picker
                    .expect("branch chip needs a prepared picker")
                    .element()
            },
        ))
        .child(when(
            move || matches!(checkout(), Some(GitCheckout::Detached(_))),
            move || detached_chip(git.expect("detached chip needs a git signal")),
        ))
}

/// Detached commit chip: copies the short commit hash on click and briefly
/// shows a check mark.
fn detached_chip_color(
    copied: Signal<bool>,
    hovered: Signal<bool>,
    pressed: Signal<bool>,
) -> AdaptiveColor {
    if copied.get() || pressed.get() {
        theme().primary
    } else if hovered.get() {
        theme().foreground
    } else {
        theme().muted_foreground
    }
}

fn detached_chip(git: Signal<Option<GitCheckout>>) -> impl IntoElement {
    let copied = signal(false);
    let hovered = signal(false);
    let pressed = signal(false);
    button()
        .test_id("composer-git-branch")
        .accessibility_label(move || {
            Some(SharedString::from(if copied.get() {
                tr("Branch copied", "分支已复制")
            } else {
                match git.get() {
                    Some(checkout) => format!(
                        "{} — {}",
                        checkout.description(),
                        tr("copy to clipboard", "复制到剪贴板")
                    ),
                    None => tr("Detached HEAD", "分离 HEAD"),
                }
            }))
        })
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .cursor_pointer()
        .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
        .on_mouse_leave(move |_: &MouseEvent| {
            hovered.set(false);
            pressed.set(false);
        })
        .on_press_down(move || pressed.set(true))
        .on_press_up(move || pressed.set(false))
        .tooltip(tooltip().child(
            view()
                .px(px(9.0))
                .py(px(6.0))
                .rounded(px(7.0))
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().card)
                .child(
                    text(move || match git.get() {
                        Some(checkout) => {
                            format!(
                                "{} · {}",
                                checkout.description(),
                                tr("Click to copy", "点击复制")
                            )
                        }
                        None => String::new(),
                    })
                    .text_size(px(11.0))
                    .text_color(move || theme().foreground),
                ),
        ))
        .on_press(move || {
            if let Some(checkout) = git.get_untracked() {
                drop(set_clipboard_text(checkout.copy_text()));
                copied.set(true);
                set_timeout(Duration::from_millis(1200), move || copied.set(false));
            }
        })
        .child(
            view()
                .flex_none()
                .text_color(move || detached_chip_color(copied, hovered, pressed))
                .transition_colors()
                .child(
                    svg(move || {
                        let detached = matches!(git.get(), Some(GitCheckout::Detached(_)));
                        ImageSrc::svg_markup(if copied.get() {
                            CHECK_ICON
                        } else if detached {
                            COMMIT_ICON
                        } else {
                            GIT_BRANCH_ICON
                        })
                    })
                    .flex_none()
                    .w(px(14.0))
                    .h(px(14.0)),
                ),
        )
        .child(
            text(move || {
                if copied.get() {
                    tr("Copied", "已复制")
                } else {
                    git.get()
                        .map(|checkout| checkout.label())
                        .unwrap_or_default()
                }
            })
            .min_w(px(0.0))
            .text_size(px(11.0))
            .text_color(move || detached_chip_color(copied, hovered, pressed))
            .transition_colors()
            .truncate(),
        )
}
