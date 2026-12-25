//! Workspace settings modal dialog: workspace identity and icon.

use nsh_base::button;
use nsh_base::theme;
use nsh_base::{radio, radio_group};
use nsh_core::LiveRegion;
use nsh_core::element::{ImageSrc, input, svg};
use nsh_core::file_dialog::FileFilter;
use nsh_core::prelude::*;

use super::controls::{
    CompactButtonTone, FIELD_BORDER_OPACITY, FIELD_HEIGHT, FIELD_RADIUS, PillButtonSize,
    PillButtonTone, compact_button, modal_dialog, modal_header, pill_button,
};
use super::sidebar::{
    builtin_icon_info, icon_sized, workspace_display_name, workspace_folder_name,
};
use crate::i18n::tr;
use crate::state::{BUILTIN_WORKSPACE_ICONS, Store, WorkspaceIcon, WorkspaceModel};

pub fn workspace_settings(store: Store, workspace: WorkspaceModel) -> impl IntoElement {
    let notice = signal(Option::<String>::None);
    let busy = signal(false);
    let name_draft = signal(workspace_display_name(&workspace));
    let has_icon = move || {
        workspace
            .icon
            .with(|icon| !matches!(icon, WorkspaceIcon::None))
    };
    let name = move || workspace_display_name(&workspace);
    let path = move || workspace.path.get().to_string();
    let card = view()
        .w(px(600.0))
        .max_w(relative(0.92))
        .h(px(520.0))
        .max_h(relative(0.86))
        .rounded(px(16.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.5))
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .shadow_md()
        .flex_col()
        .overflow_hidden()
        .child(modal_header(
            move || tr("Workspace Settings", "工作区设置"),
            "workspace-settings-dismiss",
            move || store.close_workspace_settings(),
        ))
        .child(
            scroll()
                .test_id("workspace-settings-body")
                .flex_1()
                .w_full()
                .min_h(px(0.0))
                .child(
                view()
                    .w_full()
                    .px(px(24.0))
                    .py(px(20.0))
                    .flex_col()
                    .gap(px(18.0))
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
                                        text(move || tr("Workspace name", "工作区名称"))
                                            .role(AccessibilityRole::Header)
                                            .accessibility_level(2)
                                            .text_size(px(15.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(move || theme().foreground),
                                    )
                                    .child(
                                        text(move || {
                                            tr(
                                                "Shown in the sidebar. Leave blank to use the folder name.",
                                                "显示在侧边栏中。留空则使用文件夹名称。",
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
                                    .child(
                                        input()
                                            .test_id("workspace-settings-name")
                                            .accessible(true)
                                            .role(AccessibilityRole::Textbox)
                                            .label(move || tr("Workspace name", "工作区名称"))
                                            .value(move || name_draft.get())
                                            .placeholder(move || workspace_folder_name(&workspace))
                                            .placeholder_color(move || {
                                                nsh_core::element::color(
                                                    theme().muted_foreground,
                                                )
                                            })
                                            .auto_capitalize(AutoCapitalize::None)
                                            .auto_correct(false)
                                            .max_length(80u32)
                                            .text_size(px(13.0))
                                            .text_color(move || theme().foreground)
                                            .bg(move || theme().background.opacity(0.75))
                                            .w_full()
                                            .h(px(FIELD_HEIGHT))
                                            .px(px(12.0))
                                            .rounded(px(FIELD_RADIUS))
                                            .border_1()
                                            .border_color(move || {
                                                theme().border.opacity(FIELD_BORDER_OPACITY)
                                            })
                                            .on_change(move |text: &str| {
                                                name_draft.set(text.to_owned());
                                            })
                                            .on_submit(move |text: &str| {
                                                apply_workspace_name(
                                                    store, workspace, text, name_draft,
                                                );
                                            }),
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
                                            .child(compact_button(
                                                "workspace-icon-upload",
                                                tr("Upload", "上传"),
                                                CompactButtonTone::Outline,
                                                move || {
                                                    spawn(async move {
                                                        let picked = file_dialog()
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
                                                            ))
                                                            .open_file()
                                                            .await;
                                                        match picked {
                                                            Ok(Some(path)) => match store
                                                                .set_workspace_icon_from_file(
                                                                    workspace.id,
                                                                    &path,
                                                                ) {
                                                                Ok(()) => notice.set(None),
                                                                Err(error) => {
                                                                    notice.set(Some(error))
                                                                }
                                                            },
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
                                                compact_button(
                                                    "workspace-icon-reset",
                                                    tr("Clear", "清除"),
                                                    CompactButtonTone::Outline,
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
                    ),
            ),
        )
        .child(
            view()
                .w_full()
                .flex_none()
                .px(px(24.0))
                .py(px(12.0))
                .flex_row()
                .items_center()
                .justify_end()
                .border_t_1()
                .border_t_color(move || theme().border.opacity(0.35))
                .child(pill_button(
                    Some("workspace-settings-close"),
                    move || tr("Done", "完成"),
                    move || tr("Done", "完成"),
                    PillButtonTone::Primary,
                    PillButtonSize::Regular,
                    move || {
                        apply_workspace_name(
                            store,
                            workspace,
                            &name_draft.get_untracked(),
                            name_draft,
                        );
                        store.close_workspace_settings();
                    },
                )),
        );

    modal_dialog(
        "workspace-settings-dialog",
        move || tr("Workspace Settings", "工作区设置"),
        move || store.close_workspace_settings(),
        card,
    )
}

fn apply_workspace_name(store: Store, workspace: WorkspaceModel, raw: &str, draft: Signal<String>) {
    let trimmed = raw.trim();
    let folder = workspace_folder_name(&workspace);
    let current = workspace
        .name
        .with(|name| name.as_ref().map(|name| name.to_string()));
    if trimmed.is_empty() {
        draft.set(String::new());
        if current.is_some() {
            store.rename_workspace(workspace.id, Some(String::new()));
        }
        return;
    }
    if current.as_deref() == Some(trimmed) || (current.is_none() && trimmed == folder) {
        draft.set(trimmed.to_owned());
        return;
    }
    store.rename_workspace(workspace.id, Some(trimmed.to_owned()));
    draft.set(trimmed.to_owned());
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
        .checked(selected)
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
