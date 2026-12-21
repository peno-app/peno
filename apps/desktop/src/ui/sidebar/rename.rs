//! Inline workspace and session rename editors.

use super::*;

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
                .text_color(move || theme().foreground)
                .bg(move || theme().background)
                .flex_1()
                .min_w(px(0.0))
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(8.0))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(move || theme().primary)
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
            "✓",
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
            "×",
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
                .text_color(move || theme().foreground)
                .bg(move || theme().background)
                .flex_1()
                .min_w(px(0.0))
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .border_1()
                .border_color(move || theme().primary)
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
            "✓",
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
            "×",
            false,
            move || renaming.set(false),
        ))
}

fn session_rename_button(
    test_id: String,
    label_en: &'static str,
    label_zh: &'static str,
    glyph: &'static str,
    primary: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(&test_id)
        .accessibility_label(move || Some(SharedString::from(tr(label_en, label_zh))))
        .w(px(20.0))
        .h(px(20.0))
        .rounded(px(5.0))
        .items_center()
        .justify_center()
        .bg(move || {
            if primary {
                theme().primary
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.opacity(0.85))
        .transition_colors()
        .active(|s| s.opacity(0.6))
        .cursor_pointer()
        .on_press(move || on_press())
        .child(
            text(glyph)
                .text_size(px(12.0))
                .text_color(move || {
                    if primary {
                        theme().primary_foreground
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
}
