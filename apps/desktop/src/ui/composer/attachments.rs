//! Composer attachment chips, picker triggers and popup panels.

use super::*;

fn tooltip_bubble(label: impl Fn() -> String + 'static) -> impl IntoElement {
    view()
        .px(px(9.0))
        .py(px(6.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            text(label)
                .text_size(px(11.0))
                .text_color(move || theme().foreground),
        )
}

pub(super) fn attach_button(
    store: Store,
    session: SessionModel,
    notice: Signal<Option<String>>,
) -> impl IntoElement {
    let draft_sig = session.draft;
    button()
        .test_id("composer-attach")
        .accessibility_label(move || Some(SharedString::from(tr("Attach files", "添加文件"))))
        .flex_none()
        .w(px(26.0))
        .h(px(26.0))
        .rounded(px(7.0))
        .items_center()
        .justify_center()
        .cursor_pointer()
        .active(|s| s.opacity(0.65))
        .tooltip(tooltip().child(tooltip_bubble(move || tr("Attach files", "添加文件"))))
        .on_press(move || {
            spawn(async move {
                let dialog = OpenDialog::files()
                    .multiple(true)
                    .title(tr("Attach Files", "添加文件"));
                match pick_paths(dialog).await {
                    Ok(Some(paths)) => {
                        let workspace = active_workspace_path(store);
                        let mut errors = Vec::new();
                        draft_sig.update(|draft| {
                            for path in paths {
                                if let Err(error) =
                                    draft_model::add_path(draft, &workspace, &path)
                                {
                                    errors.push(error);
                                }
                            }
                        });
                        if !errors.is_empty() {
                            notice.set(Some(errors.join(" ")));
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        notice.set(Some(if chinese() {
                            format!("无法打开文件选择器：{error}")
                        } else {
                            format!("Couldn't open the file picker: {error}")
                        }));
                    }
                }
            });
        })
        .child(
            view()
                .text_color(move || theme().muted_foreground)
                .child(icon(PAPERCLIP_ICON)),
        )
}

pub(super) fn trigger_menu(
    store: Store,
    session: SessionModel,
    draft_sig: Signal<ComposerDraft>,
    highlight: Signal<usize>,
    dismissed: Signal<bool>,
    input_ref: ElementRef,
) -> impl IntoElement {
    dynamic(move || {
        if dismissed.get() {
            return view().into_element();
        }
        let draft = draft_sig.get();
        let Some(trigger) = draft_model::detect_trigger(&draft.text, draft.caret) else {
            return view().into_element();
        };
        let items = suggestion_items(store, session, &trigger);
        if items.is_empty() {
            return view().into_element();
        }
        let provider = session.meta.with(|meta| meta.provider);
        let selected = highlight.get().min(items.len() - 1);
        let mut list = view().w_full().flex_col().gap(px(2.0));
        let mut last_group: Option<bool> = None;
        for (index, item) in items.into_iter().enumerate() {
            let is_selected = index == selected;
            let is_skill = matches!(item, Suggestion::Skill { .. });
            if trigger.kind != TriggerKind::Mention && last_group != Some(is_skill) {
                let heading = if is_skill {
                    tr("Skills", "技能")
                } else {
                    tr("Commands", "命令")
                };
                list = list.child(
                    text(heading)
                        .px(px(8.0))
                        .pt(px(6.0))
                        .pb(px(4.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().muted_foreground),
                );
                last_group = Some(is_skill);
            }
            let (label, detail) = match &item {
                Suggestion::Mention(path) => (
                    draft_model::format_mention(path),
                    String::new(),
                ),
                Suggestion::Command {
                    name,
                    description,
                    local,
                } => (
                    format!("/{name}"),
                    if *local {
                        format!("{description} · {}", tr("local", "本地"))
                    } else {
                        description.clone()
                    },
                ),
                Suggestion::Skill {
                    name,
                    description,
                } => (
                    skills::skill_token(provider, name),
                    description.clone(),
                ),
            };
            let replacement = item.replacement(provider);
            let trigger_for_press = trigger.clone();
            let item_for_press = item.clone();
            let option_label = if detail.is_empty() {
                label.clone()
            } else {
                format!("{label} — {detail}")
            };
            list = list.child(
                button()
                    .test_id(&format!("trigger-option-{index}"))
                    .selected(is_selected)
                    .accessibility_label(move || Some(SharedString::from(option_label.clone())))
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(move || {
                        if is_selected {
                            theme().accent
                        } else {
                            AdaptiveColor::TRANSPARENT
                        }
                    })
                    .active(|s| s.opacity(0.7))
                    .cursor_pointer()
                    .on_press(move || {
                        let text = draft_sig.with(|draft| draft.text.clone());
                        let picked =
                            picked_skill_token(&item_for_press, provider, &text, &trigger_for_press);
                        apply_suggestion(
                            draft_sig,
                            &trigger_for_press,
                            &replacement,
                            picked.as_deref(),
                            input_ref,
                        );
                        dismissed.set(false);
                    })
                    .child(
                        text(label)
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || theme().foreground)
                            .truncate(),
                    )
                    .child(
                        text(detail)
                            .flex_1()
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground)
                            .truncate(),
                    ),
            );
        }
        view()
            .test_id("composer-trigger-menu")
            .w_full()
            .px(px(16.0))
            .pt(px(8.0))
            .child(menu_panel(list))
            .into_element()
    })
}

pub(super) fn attachment_strip(store: Store, draft_sig: Signal<ComposerDraft>) -> impl IntoElement {
    dynamic(move || {
        let draft = draft_sig.get();
        if draft.attachments.is_empty() {
            return view().into_element();
        }
        let mut row = view()
            .test_id("composer-attachments")
            .w_full()
            .px(px(16.0))
            .pt(px(8.0))
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(6.0));
        for attachment in draft.attachments {
            row = row.child(attachment_chip(store, draft_sig, attachment));
        }
        row.into_element()
    })
}

fn attachment_chip(
    store: Store,
    draft_sig: Signal<ComposerDraft>,
    attachment: Attachment,
) -> impl IntoElement {
    let id = attachment.id;
    let thumb: AnyElement = if attachment.kind == AttachmentKind::Image {
        if let Some(uri) = attachment.preview_uri() {
            let src = uri.clone();
            let alt = attachment.name.clone();
            let alt_for_press = alt.clone();
            let accessibility = format!("{} {}", tr("Preview image", "预览图片"), attachment.name);
            button()
                .test_id(&format!("attachment-preview-{id}"))
                .accessibility_label(move || Some(SharedString::from(accessibility.clone())))
                .flex_none()
                .w(px(44.0))
                .h(px(44.0))
                .rounded(px(6.0))
                .overflow_hidden()
                .cursor_pointer()
                .active(|s| s.opacity(0.75))
                .on_press(move || store.open_image_preview(src.clone(), alt_for_press.clone()))
                .child(
                    image(uri)
                        .w_full()
                        .h_full()
                        .object_fit(ResizeMode::Cover)
                        .accessible(true)
                        .label(alt),
                )
                .into_element()
        } else {
            view()
                .flex_none()
                .w(px(44.0))
                .h(px(44.0))
                .rounded(px(6.0))
                .bg(move || theme().muted)
                .items_center()
                .justify_center()
                .child(icon(FILE_ICON))
                .into_element()
        }
    } else {
        view()
            .flex_none()
            .w(px(44.0))
            .h(px(44.0))
            .rounded(px(6.0))
            .bg(move || theme().muted)
            .items_center()
            .justify_center()
            .child(icon(FILE_ICON))
            .into_element()
    };
    let name = attachment.name;
    let name_for_label = name.clone();
    let size = draft_model::format_size(attachment.size);
    view()
        .test_id(&format!("attachment-chip-{id}"))
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().background)
        .p(px(4.0))
        .pr(px(6.0))
        .child(thumb)
        .child(
            view()
                .flex_col()
                .child(
                    text(name)
                        .max_w(px(120.0))
                        .text_size(px(11.0))
                        .text_color(move || theme().foreground)
                        .truncate(),
                )
                .child(
                    text(size)
                        .text_size(px(10.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            button()
                .test_id(&format!("attachment-remove-{id}"))
                .accessibility_label({
                    let name = name_for_label;
                    move || {
                        Some(SharedString::from(format!(
                            "{} {name}",
                            tr("Remove attachment", "移除附件")
                        )))
                    }
                })
                .px(px(4.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .active(|s| s.opacity(0.6))
                .on_press(move || {
                    draft_sig.update(|draft| draft.remove_attachment(id));
                })
                .child(
                    text("×")
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
}

fn menu_panel(content: impl IntoElement) -> impl IntoElement {
    view()
        .role(AccessibilityRole::Listbox)
        .w_full()
        .rounded(px(10.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().background)
        .px(px(5.0))
        .py(px(4.0))
        .child(content)
}
