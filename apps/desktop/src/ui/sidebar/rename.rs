//! A window-owned dialog: filtering or folding the directory must not strand a rename.
use super::*;
use crate::ui::controls::{
    Button, ButtonTone, FIELD_HEIGHT, FIELD_RADIUS, modal_dialog, modal_header,
};

pub(in crate::ui) fn rename_dialog(store: Store) -> impl IntoElement {
    let target = store.rename_target();
    // Track existence by identity, not title. A late generated title must not reset the field.
    let object = computed(move || {
        let request = target.get()?;
        let workspace_id = match request {
            RenameTarget::Workspace(id) | RenameTarget::Session(id, _) => id,
        };
        let workspace = store.workspaces_signal().with(|list| {
            list.iter()
                .copied()
                .find(|workspace| workspace.id == workspace_id)
        })?;
        let session = match request {
            RenameTarget::Workspace(_) => None,
            RenameTarget::Session(_, id) => Some(
                workspace
                    .sessions
                    .with(|entries| entries.iter().copied().find(|entry| entry.id == id))?,
            ),
        };
        Some((workspace, session))
    });
    effect(move || {
        if object.get().is_none() && target.get_untracked().is_some() {
            target.set(None);
        }
    });
    dynamic(move || {
        let Some((workspace, session)) = object.get() else {
            return view().into_element();
        };
        untracked(|| form(store, workspace, session)).into_element()
    })
}

fn form(
    store: Store,
    workspace: WorkspaceModel,
    session: Option<SessionEntry>,
) -> impl IntoElement {
    let (initial, field_id, save_id, cancel_id) = if let Some(entry) = session {
        (
            entry.model.meta.with_untracked(|meta| meta.title.clone()),
            format!("session-rename-input-{}", entry.id),
            format!("session-rename-save-{}", entry.id),
            format!("session-rename-cancel-{}", entry.id),
        )
    } else {
        (
            workspace_display_name(&workspace),
            "workspace-rename-input".to_owned(),
            "workspace-rename-save".to_owned(),
            "workspace-rename-cancel".to_owned(),
        )
    };
    let title = move || match session {
        Some(_) => tr("Rename session", "重命名会话"),
        None => tr("Rename workspace", "重命名工作区"),
    };
    let label = move || match session {
        Some(_) => tr("Session title", "会话标题"),
        None => tr("Workspace name", "工作区名称"),
    };
    let draft = signal(initial);
    let close = move || store.rename_target().set(None);
    let invalid = move || session.is_some() && draft.with(|name| name.trim().is_empty());
    let save = move || {
        if invalid() {
            return;
        }
        let name = draft.get_untracked();
        match session {
            Some(entry) => store.rename_session(workspace, entry.id, name),
            None => store.rename_workspace(workspace.id, Some(name)),
        }
        close();
    };
    let card = view()
        .test_id("rename-card")
        .w(px(496.0))
        .max_w(relative(0.92))
        .min_h(px(236.0))
        .rounded(px(22.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .text_color(move || theme().foreground)
        .shadow_lg()
        .child(modal_header(title, "rename-dismiss", close))
        .child(
            view()
                .px_7()
                .pt_2()
                .gap_3()
                .child(text(label).text_sm().font_weight(FontWeight::MEDIUM))
                .child(
                    input()
                        .test_id(&field_id)
                        .accessible(true)
                        .role(AccessibilityRole::Textbox)
                        .label(label)
                        .auto_focus(true)
                        .select_text_on_focus(true)
                        .max_length(80u32)
                        .auto_capitalize(AutoCapitalize::None)
                        .auto_correct(false)
                        .w_full()
                        .min_h(px(FIELD_HEIGHT))
                        .px_3()
                        .rounded(px(FIELD_RADIUS))
                        .text_sm()
                        .text_color(move || theme().foreground)
                        .bg(move || theme().card)
                        .border_1()
                        .border_color(move || theme().input)
                        .focus(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                        .value(draft)
                        .on_change(move |value: &str| draft.set(value.to_owned()))
                        .on_submit(move |_: &str| save()),
                ),
        )
        .child(
            view()
                .flex_row()
                .justify_end()
                .gap_3()
                .px_7()
                .pt_8()
                .pb_6()
                .child(
                    Button::tr("Cancel", "取消")
                        .test_id(cancel_id)
                        .size(ControlSize::Lg)
                        .tone(ButtonTone::Outline)
                        .on_press(close)
                        .into_element(),
                )
                .child(
                    Button::tr("Rename", "重命名")
                        .test_id(save_id)
                        .size(ControlSize::Lg)
                        .accessibility_label(move || {
                            if session.is_some() {
                                tr("Save session name", "保存会话名称")
                            } else {
                                tr("Save", "保存")
                            }
                        })
                        .tone(ButtonTone::Primary)
                        .disabled(invalid)
                        .on_press(save)
                        .into_element(),
                ),
        );
    modal_dialog("rename-overlay", title, close, card)
}
