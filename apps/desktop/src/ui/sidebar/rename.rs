//! Inline workspace and session rename editors.

use super::*;

const CHECK_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"#;
const CLOSE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#;

use crate::ui::controls::{ControlSize, IconButton, IconButtonTone};

pub(super) fn workspace_inline_rename_editor(
    store: Store,
    workspace: WorkspaceModel,
    index: usize,
    renaming: Signal<bool>,
    draft: Signal<String>,
) -> impl IntoElement {
    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .child(
            input()
                .test_id("workspace-rename-input")
                .accessible(true)
                .role(AccessibilityRole::Textbox)
                .label(move || tr("Workspace name", "工作区名称"))
                .value(move || draft.get())
                .auto_focus(true)
                .select_text_on_focus(true)
                .max_length(80u32)
                .auto_capitalize(AutoCapitalize::None)
                .auto_correct(false)
                .text_size(px(13.5))
                .text_color(move || crate::ui::theme::rail_foreground())
                .bg(move || crate::ui::theme::token_color("rail-surface", theme().card))
                .flex_1()
                .min_w(px(0.0))
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(8.0))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(move || crate::ui::theme::accent_line())
                .on_change(move |text: &str| draft.set(text.to_owned()))
                .on_submit(move |text: &str| {
                    store.rename_workspace(workspace.id, Some(text.to_owned()));
                    renaming.set(false);
                })
                .on_key_press(move |key: &str| {
                    if key == "Escape" {
                        renaming.set(false);
                    }
                }),
        )
        .child(session_rename_button(
            format!("workspace-rename-save-{index}"),
            "Save",
            "保存",
            CHECK_SVG,
            true,
            move || {
                store.rename_workspace(workspace.id, Some(draft.get_untracked()));
                renaming.set(false);
            },
        ))
        .child(session_rename_button(
            format!("workspace-rename-cancel-{index}"),
            "Cancel",
            "取消",
            CLOSE_SVG,
            false,
            move || renaming.set(false),
        ))
}

pub(super) fn session_rename_editor(
    store: Store,
    workspace: WorkspaceModel,
    entry: SessionEntry,
    renaming: Signal<bool>,
    draft: Signal<String>,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(3.0))
        .flex_1()
        .min_w(px(0.0))
        .child(
            input()
                .test_id(&format!("session-rename-input-{}", entry.id))
                .accessible(true)
                .role(AccessibilityRole::Textbox)
                .label(move || tr("Session name", "会话名称"))
                .value(move || draft.get())
                .auto_focus(true)
                .select_text_on_focus(true)
                .max_length(80u32)
                .auto_capitalize(AutoCapitalize::None)
                .auto_correct(false)
                .text_size(px(12.0))
                .text_color(move || crate::ui::theme::rail_foreground())
                .bg(move || crate::ui::theme::token_color("rail-surface", theme().card))
                .flex_1()
                .min_w(px(0.0))
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .border_1()
                .border_color(move || crate::ui::theme::accent_line())
                .on_change(move |text: &str| draft.set(text.to_owned()))
                .on_submit(move |text: &str| {
                    store.rename_session(workspace, entry.id, text.to_owned());
                    renaming.set(false);
                })
                .on_key_press(move |key: &str| {
                    if key == "Escape" {
                        renaming.set(false);
                    }
                }),
        )
        .child(session_rename_button(
            format!("session-rename-save-{}", entry.id),
            "Save session name",
            "保存会话名称",
            CHECK_SVG,
            true,
            move || {
                store.rename_session(workspace, entry.id, draft.get_untracked());
                renaming.set(false);
            },
        ))
        .child(session_rename_button(
            format!("session-rename-cancel-{}", entry.id),
            "Cancel renaming",
            "取消重命名",
            CLOSE_SVG,
            false,
            move || renaming.set(false),
        ))
}

fn session_rename_button(
    test_id: String,
    label_en: &'static str,
    label_zh: &'static str,
    icon_markup: &'static str,
    primary: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    IconButton::new(
        test_id,
        move || tr(label_en, label_zh).to_owned(),
        super::icons::icon_sized(icon_markup, 13.0),
    )
    .size(ControlSize::Xs)
    .tone(if primary {
        IconButtonTone::Primary
    } else {
        IconButtonTone::Sidebar
    })
    .on_press(on_press)
    .into_element()
}
