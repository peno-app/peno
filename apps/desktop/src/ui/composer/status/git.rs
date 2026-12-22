//! Git branch chip: copies the branch name on click.

use super::super::*;

/// Bottom-left Git branch / detached commit chip. Copies the branch name on
/// click and briefly shows a check mark.
pub(super) fn git_chip(git: Option<Signal<Option<GitCheckout>>>) -> impl IntoElement {
    let copied = signal(false);
    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .child(when(
            move || git.is_some_and(|signal| signal.get().is_some()),
            move || {
                let signal = git.expect("checked by when");
                button()
                    .test_id("composer-git-branch")
                    .accessibility_label(move || {
                        Some(SharedString::from(if copied.get() {
                            tr("Branch copied", "分支已复制")
                        } else {
                            match signal.get() {
                                Some(checkout) => format!(
                                    "{} — {}",
                                    checkout.description(),
                                    tr("copy to clipboard", "复制到剪贴板")
                                ),
                                None => tr("Git branch", "Git 分支"),
                            }
                        }))
                    })
                    .min_w(px(0.0))
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .cursor_pointer()
                    .active(|s| s.opacity(0.65))
                    .tooltip(tooltip().child(
                        view()
                            .px(px(9.0))
                            .py(px(6.0))
                            .rounded(px(7.0))
                            .border_1()
                            .border_color(move || theme().border)
                            .bg(move || theme().card)
                            .child(
                                text(move || match signal.get() {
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
                        if let Some(checkout) = signal.get_untracked() {
                            let _ = set_clipboard_text(checkout.copy_text());
                            copied.set(true);
                            set_timeout(Duration::from_millis(1200), move || copied.set(false));
                        }
                    })
                    .child(
                        view()
                            .flex_none()
                            .text_color(move || {
                                if copied.get() {
                                    theme().primary
                                } else {
                                    theme().muted_foreground
                                }
                            })
                            .child(
                                svg(move || {
                                    let detached = matches!(
                                        signal.get(),
                                        Some(GitCheckout::Detached(_))
                                    );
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
                                signal
                                    .get()
                                    .map(|checkout| checkout.label())
                                    .unwrap_or_default()
                            }
                        })
                        .min_w(px(0.0))
                        .text_size(px(11.0))
                        .text_color(move || {
                            if copied.get() {
                                theme().primary
                            } else {
                                theme().muted_foreground
                            }
                        })
                        .truncate(),
                    )
            },
        ))
}
