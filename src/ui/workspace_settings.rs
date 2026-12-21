//! Standalone workspace settings window: workspace identity and icon.

use nsh_base::theme;
use nsh_base::button;
use nsh_base::{radio, radio_group};
use nsh_core::element::{ImageSrc, svg};
use nsh_core::file_dialog::{FileFilter, OpenDialog};
use nsh_core::prelude::*;
use nsh_core::LiveRegion;

use super::sidebar::{builtin_icon_info, icon_sized, workspace_display_name};
use crate::i18n::tr;
use crate::state::{BUILTIN_WORKSPACE_ICONS, Store, WorkspaceIcon, WorkspaceModel};

pub fn workspace_settings(store: Store, workspace: WorkspaceModel) -> impl IntoElement {
    let notice = signal(Option::<String>::None);
    let busy = signal(false);
    let has_icon = move || workspace.icon.with(|icon| !matches!(icon, WorkspaceIcon::None));
    let name = move || workspace_display_name(&workspace);
    let path = move || workspace.path.get().to_string();
    view()
        .flex_1()
        .w_full()
        .h_full()
        .flex_col()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(
            scroll().flex_1().w_full().child(
                view()
                    .w_full()
                    .max_w(px(640.0))
                    .px(px(28.0))
                    .py(px(24.0))
                    .flex_col()
                    .gap(px(22.0))
                    .child(
                        view()
                            .w_full()
                            .flex_row()
                            .items_center()
                            .gap(px(14.0))
                            .child(
                                view()
                                    .flex_none()
                                    .w(px(52.0))
                                    .h(px(52.0))
                                    .rounded(px(14.0))
                                    .border_curve(BorderCurve::Continuous)
                                    .border_1()
                                    .border_color(move || theme().border.opacity(0.45))
                                    .bg(move || theme().card)
                                    .items_center()
                                    .justify_center()
                                    .text_color(move || theme().foreground)
                                    .child(dynamic(move || match workspace.icon.get() {
                                        WorkspaceIcon::BuiltIn(id) => {
                                            icon_sized(builtin_icon_info(&id).2, 26.0).into_element()
                                        }
                                        WorkspaceIcon::Image(path) => view()
                                            .w(px(26.0))
                                            .h(px(26.0))
                                            .rounded(px(6.0))
                                            .overflow_hidden()
                                            .child(image(path).w(px(26.0)).h(px(26.0)))
                                            .into_element(),
                                        WorkspaceIcon::None => {
                                            icon_sized(builtin_icon_info("folder").2, 26.0)
                                                .into_element()
                                        }
                                    })),
                            )
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        text(name)
                                            .text_size(px(18.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(move || theme().foreground)
                                            .truncate(),
                                    )
                                    .child(
                                        text(path)
                                            .text_size(px(12.0))
                                            .text_color(move || theme().muted_foreground)
                                            .truncate(),
                                    ),
                            ),
                    )
                    .child(
                        view()
                            .w_full()
                            .flex_col()
                            .gap(px(16.0))
                            .child(
                                view()
                                    .w_full()
                                    .flex_col()
                                    .gap(px(5.0))
                                    .child(
                                        text(move || tr("Workspace icon", "工作区图标"))
                                            .role(AccessibilityRole::Header)
                                            .accessibility_level(2)
                                            .text_size(px(15.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(move || theme().foreground),
                                    )
                                    .child(
                                        text(move || {
                                            tr(
                                                "Pick a built-in icon, upload an image, or fetch the GitHub repository avatar.",
                                                "选择内置图标、上传图片，或获取 GitHub 仓库头像。",
                                            )
                                        })
                                            .text_size(px(12.5))
                                            .text_color(move || theme().muted_foreground),
                                    ),
                            )
                            .child(
                                view()
                                    .w_full()
                                    .rounded(px(18.0))
                                    .border_curve(BorderCurve::Continuous)
                                    .border_1()
                                    .border_color(move || theme().border.opacity(0.45))
                                    .bg(move || theme().card.opacity(0.82))
                                    .p(px(18.0))
                                    .flex_col()
                                    .gap(px(16.0))
                                    .child(
                                        radio_group()
                                            .accessibility_label(move || {
                                                Some(SharedString::from(tr(
                                                    "Workspace icon",
                                                    "工作区图标",
                                                )))
                                            })
                                            .w_full()
                                            .flex_row()
                                            .flex_wrap()
                                            .gap(px(8.0))
                                            .children(BUILTIN_WORKSPACE_ICONS.iter().map(|id| {
                                                builtin_icon_option(store, workspace, id)
                                            })),
                                    )
                                    .child(
                                        view()
                                            .w_full()
                                            .flex_row()
                                            .flex_wrap()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(action_button(
                                                "Upload",
                                                "上传",
                                                "workspace-icon-upload",
                                                move || {
                                                    spawn(async move {
                                                        let dialog = OpenDialog::files()
                                                            .multiple(false)
                                                            .filter(FileFilter::new(
                                                                "Images",
                                                                [
                                                                    "png", "jpg", "jpeg",
                                                                    "webp", "gif",
                                                                ],
                                                            ))
                                                            .title(tr(
                                                                "Choose Workspace Icon",
                                                                "选择工作区图标",
                                                            ));
                                                        match pick_paths(dialog).await {
                                                            Ok(Some(paths)) => {
                                                                if let Some(path) =
                                                                    paths.into_iter().next()
                                                                {
                                                                    match store
                                                                        .set_workspace_icon_from_file(
                                                                            workspace.id,
                                                                            &path,
                                                                        ) {
                                                                        Ok(()) => notice.set(None),
                                                                        Err(error) => {
                                                                            notice.set(Some(error))
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                            Ok(None) => {}
                                                            Err(error) => notice.set(Some(
                                                                if crate::i18n::chinese() {
                                                                    format!(
                                                                        "无法打开图片选择器：{error}"
                                                                    )
                                                                } else {
                                                                    format!(
                                                                        "Couldn't open the image picker: {error}"
                                                                    )
                                                                },
                                                            )),
                                                        }
                                                    });
                                                },
                                            ))
                                            .child(
                                                button()
                                                    .test_id("workspace-icon-discover")
                                                    .disabled(move || busy.get())
                                                    .accessibility_label(move || {
                                                        Some(SharedString::from(if busy.get() {
                                                            tr(
                                                                "Fetching repository icon…",
                                                                "正在获取仓库图标…",
                                                            )
                                                        } else {
                                                            tr(
                                                                "Use repository icon",
                                                                "使用仓库头像",
                                                            )
                                                        }))
                                                    })
                                                    .px(px(14.0))
                                                    .py(px(7.0))
                                                    .rounded(px(10.0))
                                                    .border_curve(BorderCurve::Continuous)
                                                    .border_1()
                                                    .border_color(move || {
                                                        theme().border.opacity(0.6)
                                                    })
                                                    .bg(move || theme().background)
                                                    .opacity(move || {
                                                        if busy.get() {
                                                            0.55_f32
                                                        } else {
                                                            1.0_f32
                                                        }
                                                    })
                                                    .hover(|s| {
                                                        s.bg(move || theme().muted.opacity(0.7))
                                                    })
                                                    .transition_colors()
                                                    .active(|s| s.opacity(0.65))
                                                    .cursor_pointer()
                                                    .on_press(move || {
                                                        busy.set(true);
                                                        notice.set(None);
                                                        spawn(async move {
                                                            let result = store
                                                                .refresh_workspace_icon_from_github(
                                                                    workspace.id,
                                                                )
                                                                .await;
                                                            busy.set(false);
                                                            match result {
                                                                Ok(true) => notice.set(None),
                                                                Ok(false) => notice.set(Some(tr(
                                                                    "No GitHub remote found for this workspace.",
                                                                    "未找到此工作区的 GitHub 远程仓库。",
                                                                ))),
                                                                Err(error) => {
                                                                    notice.set(Some(error))
                                                                }
                                                            }
                                                        });
                                                    })
                                                    .child(
                                                        text(move || {
                                                            if busy.get() {
                                                                tr("Fetching…", "获取中…")
                                                            } else {
                                                                tr("From Git", "从仓库获取")
                                                            }
                                                        })
                                                        .text_size(px(12.5))
                                                        .text_color(move || theme().foreground),
                                                    ),
                                            )
                                            .child(when(has_icon, move || {
                                                action_button(
                                                    "Clear",
                                                    "清除",
                                                    "workspace-icon-reset",
                                                    move || {
                                                        store.clear_workspace_icon(workspace.id);
                                                        notice.set(None);
                                                    },
                                                )
                                            })),
                                    )
                                    .child(when(
                                        move || notice.get().is_some(),
                                        move || {
                                            text(move || notice.get().unwrap_or_default())
                                                .w_full()
                                                .role(AccessibilityRole::Alert)
                                                .accessibility_live_region(|| {
                                                    LiveRegion::Assertive
                                                })
                                                .text_size(px(12.0))
                                                .text_color(move || theme().destructive)
                                        },
                                    )),
                            ),
                    )
                    .child(
                        view()
                            .w_full()
                            .flex_row()
                            .justify_end()
                            .child(
                                button()
                                    .test_id("workspace-settings-close")
                                    .accessibility_label(move || {
                                        Some(SharedString::from(tr("Done", "完成")))
                                    })
                                    .px(px(20.0))
                                    .h(px(36.0))
                                    .rounded_full()
                                    .border_curve(BorderCurve::Circular)
                                    .backdrop_blur(px(20.0))
                                    .backdrop_saturate(1.4)
                                    .glass_effect(nsh_core::GlassEffect::Regular.interactive())
                                    .glass_tint_color(move || Some(theme().primary.opacity(0.78)))
                                    .bg(AdaptiveColor::TRANSPARENT)
                                    .items_center()
                                    .justify_center()
                                    .active(|s| s.opacity(0.8))
                                    .cursor_pointer()
                                    .on_press(move || store.close_workspace_settings())
                                    .child(
                                        text(move || tr("Done", "完成"))
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(move || theme().primary_foreground),
                                    ),
                            ),
                    ),
            ),
        )
}

fn builtin_icon_option(
    store: Store,
    workspace: WorkspaceModel,
    id: &'static str,
) -> impl IntoElement {
    let selected = move || {
        workspace
            .icon
            .with(|icon| matches!(icon, WorkspaceIcon::BuiltIn(current) if current == id))
    };
    let (label_en, label_zh, markup) = builtin_icon_info(id);
    radio()
        .test_id(&format!("workspace-icon-option-{id}"))
        .checked(move || selected())
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{} {}",
                tr("Use icon", "使用图标"),
                tr(label_en, label_zh)
            )))
        })
        .on_change(move |checked: &bool| {
            if *checked {
                store.set_workspace_icon_builtin(workspace.id, id);
            }
        })
        .w(px(44.0))
        .h(px(44.0))
        .rounded(px(11.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || {
            if selected() {
                theme().primary
            } else {
                theme().border.opacity(0.6)
            }
        })
        .bg(move || {
            if selected() {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .items_center()
        .justify_center()
        .hover(|s| s.bg(move || theme().muted.opacity(0.6)))
        .transition_colors()
        .active(|s| s.opacity(0.6))
        .cursor_pointer()
        .child(
            view()
                .text_color(move || {
                    if selected() {
                        theme().primary
                    } else {
                        theme().foreground
                    }
                })
                .child(svg(ImageSrc::svg_markup(markup)).w(px(20.0)).h(px(20.0))),
        )
}

fn action_button(
    label_en: &'static str,
    label_zh: &'static str,
    test_id: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(test_id)
        .accessibility_label(move || Some(SharedString::from(tr(label_en, label_zh))))
        .px(px(14.0))
        .py(px(7.0))
        .rounded(px(10.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.6))
        .bg(move || theme().background)
        .hover(|s| s.bg(move || theme().muted.opacity(0.7)))
        .transition_colors()
        .active(|s| s.opacity(0.65))
        .cursor_pointer()
        .on_press(move || on_press())
        .child(
            text(move || tr(label_en, label_zh))
                .text_size(px(12.5))
                .text_color(move || theme().foreground),
        )
}
