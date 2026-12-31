//! Workspace identity and icon settings.

use nsh_base::{radio, radio_group, theme};
use nsh_core::LiveRegion;
use nsh_core::element::{ImageSrc, input, svg};
use nsh_core::file_dialog::FileFilter;
use nsh_core::prelude::*;

use super::controls::{Button, ButtonTone, ControlSize, modal_dialog, modal_header};
use super::sidebar::{
    builtin_icon_info, icon_sized, workspace_display_name, workspace_folder_name,
};
use super::theme as ui_theme;
use crate::i18n::tr;
use crate::state::{BUILTIN_WORKSPACE_ICONS, Store, WorkspaceIcon, WorkspaceModel};

pub fn workspace_settings(store: Store, workspace: WorkspaceModel) -> impl IntoElement {
    let notice = signal(None::<String>);
    let busy = signal(false);
    let name_draft = signal(workspace_display_name(&workspace));
    let has_icon = move || {
        workspace
            .icon
            .with(|icon| !matches!(icon, WorkspaceIcon::None))
    };
    let name = move || workspace_display_name(&workspace);
    let path = move || workspace.path.get().to_string();
    let card = view().test_id("workspace-settings-card")
        .w(px(704.0)).max_w(relative(0.94)).h(px(732.0)).max_h(relative(0.94))
        .rounded(px(22.0)).border_curve(BorderCurve::Continuous).border_1()
        .border_color(move || theme().border).bg(move || theme().card).text_color(move || theme().foreground)
        .shadow_lg().flex_col().overflow_hidden()
        .child(modal_header(move || tr("Workspace Settings", "工作区设置"), "workspace-settings-dismiss",
            move || store.close_workspace_settings()))
        .child(scroll().test_id("workspace-settings-body").flex_1().w_full().min_h(px(0.0))
            .child(view().w_full().max_w(px(600.0)).self_center().px_6().py_6().gap_5()
                .child(view().w_full().flex_row().items_center().gap_4()
                    .child(view().w(px(52.0)).h(px(52.0)).flex_none().rounded_xl().border_curve(BorderCurve::Continuous)
                        .border_1().border_color(move || theme().border).bg(move || theme().sidebar)
                        .items_center().justify_center().text_color(move || theme().foreground)
                        .child(dynamic(move || match workspace.icon.get() {
                            WorkspaceIcon::BuiltIn(id) => icon_sized(builtin_icon_info(&id).2, 26.0).into_element(),
                            WorkspaceIcon::Image(path) => view().w(px(30.0)).h(px(30.0)).rounded_md().overflow_hidden()
                                .child(image(path).w(px(30.0)).h(px(30.0))).into_element(),
                            WorkspaceIcon::None => icon_sized(builtin_icon_info("folder").2, 26.0).into_element(),
                        })))
                    .child(view().flex_1().min_w(px(0.0)).gap_1()
                        .child(text(name).text_size(px(18.0)).font_weight(FontWeight::SEMIBOLD).truncate())
                        .child(text(path).text_size(px(13.0)).text_color(move || theme().muted_foreground).truncate())))
                .child(workspace_section_card(
                    tr("Workspace name", "工作区名称"),
                    tr("Shown in the sidebar. Leave blank to use the folder name.", "显示在侧边栏中。留空则使用文件夹名称。"),
                    input().test_id("workspace-settings-name").accessible(true)
                        .role(AccessibilityRole::Textbox).label(move || tr("Workspace name", "工作区名称"))
                        .value(move || name_draft.get()).placeholder(move || workspace_folder_name(&workspace))
                        .placeholder_color(move || nsh_core::element::color(theme().muted_foreground))
                        .auto_capitalize(AutoCapitalize::None).auto_correct(false).max_length(80u32)
                        .text_size(px(13.0)).text_color(move || theme().foreground).bg(move || theme().card)
                        .w_full().min_w(px(0.0)).min_h(px(38.0)).px_3().rounded(px(9.0)).border_1().border_color(move || theme().input)
                        .focus(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                        .on_change(move |text: &str| name_draft.set(text.to_owned()))
                        .on_submit(move |text: &str| apply_workspace_name(store, workspace, text, name_draft)),
                ))
                .child(workspace_section_card(
                    tr("Remembered selection", "已记住的选择"),
                    tr(
                        "New sessions in this workspace reuse this agent and model. Turn off \"Reuse last selection\" in Settings → Agents to always use the defaults instead.",
                        "此工作区的新会话会沿用这里的智能体和模型。可在设置 → 智能体中关闭“沿用上次选择”，改用默认配置。",
                    ),
                    view().w_full().flex_row().items_center().gap_3()
                        .child(text(move || workspace.last_selection.with(|selection| match selection {
                            Some(selection) => match &selection.model {
                                Some(model) => format!("{} · {}", selection.provider, model.name),
                                None => selection.provider.clone(),
                            },
                            None => tr("No selection remembered yet.", "尚未记住选择。").to_owned(),
                        })).flex_1().min_w(px(0.0)).text_size(px(13.0)).text_color(move || theme().muted_foreground))
                        .child(when(move || workspace.last_selection.with(|selection| selection.is_some()), move || {
                            Button::tr("Forget", "忘记").size(ControlSize::Md)
                                .test_id("workspace-forget-selection")
                                .on_press(move || store.clear_workspace_selection(workspace.id))
                                .into_element()
                        })),
                ))
                .child(workspace_section_card(
                    tr("Workspace icon", "工作区图标"),
                    tr("Pick a built-in icon, upload an image, or fetch from GitHub.", "选择内置图标、上传图片，或从 GitHub 获取。"),
                    view().w_full().gap_4()
                        .child(radio_group().accessibility_label(move || Some(tr("Workspace icon", "工作区图标").into()))
                            .flex_row().flex_wrap().items_center().gap_3()
                            .children(BUILTIN_WORKSPACE_ICONS.iter().copied().map(|id| builtin_icon_option(store, workspace, id))))
                        .child(view().w_full().flex_row().flex_wrap().items_center().gap_3()
                            .child(Button::tr("Upload…", "上传…").size(ControlSize::Md)
                                .test_id("workspace-icon-upload").on_press(move || {
                                    spawn(async move {
                                        let picked = file_dialog().filter(FileFilter::new("Images", ["png", "jpg", "jpeg", "webp", "gif"]))
                                            .title(tr("Choose Workspace Icon", "选择工作区图标")).open_file().await;
                                        match picked {
                                            Ok(Some(path)) => match store.set_workspace_icon_from_file(workspace.id, &path).await {
                                                Ok(()) => notice.set(None), Err(error) => notice.set(Some(error)),
                                            },
                                            Ok(None) => {},
                                            Err(error) => notice.set(Some(if crate::i18n::chinese() {
                                                format!("无法打开图片选择器：{error}")
                                            } else { format!("Couldn't open the image picker: {error}") })),
                                        }
                                    });
                                }).into_element())
                            .child(Button::new(move || if busy.get() { tr("Fetching…", "获取中…") } else { tr("From Git", "从仓库获取") })
                                .size(ControlSize::Md).test_id("workspace-icon-discover").disabled(move || busy.get())
                                .accessibility_label(move || if busy.get() { tr("Fetching repository icon…", "正在获取仓库头像…") } else { tr("Use repository icon", "使用仓库头像") })
                                .on_press(move || {
                                    busy.set(true); notice.set(None);
                                    spawn(async move {
                                        let result = store.refresh_workspace_icon_from_github(workspace.id).await;
                                        busy.set(false);
                                        match result {
                                            Ok(true) => notice.set(None),
                                            Ok(false) => notice.set(Some(tr("No GitHub remote found for this workspace.", "未找到此工作区的 GitHub 远程仓库。"))),
                                            Err(error) => notice.set(Some(error)),
                                        }
                                    });
                                }).into_element())
                            .child(when(has_icon, move || Button::tr("Clear", "清除").size(ControlSize::Md)
                                .test_id("workspace-icon-reset").on_press(move || { store.clear_workspace_icon(workspace.id); notice.set(None); }).into_element())))
                        .child(when(move || notice.get().is_some(), move || text(move || notice.get().unwrap_or_default())
                            .w_full().role(AccessibilityRole::Alert).accessibility_live_region(|| LiveRegion::Assertive)
                            .text_size(px(13.0)).text_color(move || theme().destructive))),
                ))))
        .child(view().w_full().flex_none().px_6().py_4().flex_row().flex_wrap().items_center().justify_between().gap_3()
            .border_t_1().border_t_color(move || theme().border)
            .child(when(has_icon, move || Button::tr("Clear icon", "清除图标").tone(ButtonTone::Ghost)
                .test_id("workspace-icon-clear").on_press(move || { store.clear_workspace_icon(workspace.id); notice.set(None); }).into_element()))
            .child(view().flex_1().min_w(px(0.0)))
            .child(Button::tr("Done", "完成").size(ControlSize::Lg).tone(ButtonTone::Primary)
                .test_id("workspace-settings-close").on_press(move || {
                    apply_workspace_name(store, workspace, &name_draft.get_untracked(), name_draft);
                    store.close_workspace_settings();
                }).into_element()))
        ;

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

fn workspace_section_card(
    title: String,
    description: String,
    content: impl IntoElement,
) -> impl IntoElement {
    view()
        .w_full()
        .min_w(px(0.0))
        .rounded_2xl()
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().sidebar)
        .p_5()
        .gap_4()
        .child(
            view()
                .w_full()
                .gap_1()
                .child(
                    text(move || title.clone())
                        .role(AccessibilityRole::Header)
                        .accessibility_level(2)
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(
                    text(move || description.clone())
                        .text_sm()
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(content)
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
            Some(format!("{} {}", tr("Use icon", "使用图标"), tr(label_en, label_zh)).into())
        })
        .on_change(move |checked: &bool| {
            if *checked {
                store.set_workspace_icon_builtin(workspace.id, id);
            }
        })
        .w(px(44.0))
        .h(px(44.0))
        .items_center()
        .justify_center()
        .rounded_xl()
        .border_curve(BorderCurve::Continuous)
        .border_2()
        .border_color(move || {
            if selected() {
                theme().ring
            } else {
                theme().border
            }
        })
        .bg(move || {
            if selected() {
                ui_theme::surface_subtle()
            } else {
                theme().card
            }
        })
        .items_center()
        .justify_center()
        .text_color(move || theme().foreground)
        .hover(|s| s.bg(move || theme().muted))
        .active(|s| s.opacity(0.7))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .transition_colors()
        .duration(super::controls::feedback_ms)
        .child(svg(ImageSrc::svg_markup(markup)).w(px(20.0)).h(px(20.0)))
}
