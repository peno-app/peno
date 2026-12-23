//! Composer attachment chips, picker triggers and popup panels.

use super::*;

use nsh_core::keymap::When;

const TRIGGER_MENU_WIDTH: f32 = 400.0;
const TRIGGER_MENU_MAX_HEIGHT: f32 = 240.0;
const TRIGGER_LIST_PADDING: f32 = 4.0;
const TRIGGER_LIST_GAP: f32 = 1.0;
const TRIGGER_ROW_HEIGHT: f32 = 32.0;

pub(super) fn trigger_menu(
    store: Store,
    session: SessionModel,
    draft_sig: Signal<ComposerDraft>,
    highlight: Signal<usize>,
    dismissed: Signal<bool>,
    input_ref: ElementRef,
    anchor_ref: ElementRef,
) -> impl IntoElement {
    let scroll_ref = element_ref();
    let scroll_offset = signal(0.0f32);
    let hover_pos = signal(Option::<(f32, f32)>::None);
    effect(move || {
        let draft = draft_sig.get();
        let closed = dismissed.get();
        let selected = highlight.get();
        if closed {
            return;
        }
        let Some(trigger) = draft_model::detect_trigger(&draft.text, draft.caret) else {
            return;
        };
        let provider = session.meta.with(|meta| meta.provider);
        let count = suggestion_items(store, session, &trigger).len();
        let menu_visible = count > 0
            || match trigger.kind {
                TriggerKind::Slash => !trigger.query.is_empty(),
                TriggerKind::Skill => provider == ProviderKind::Codex && !trigger.query.is_empty(),
                TriggerKind::Mention => false,
            };
        if !menu_visible {
            return;
        }
        let options = |repeat: bool| KeyOptions {
            when: When::Always,
            repeat,
            for_focus: true,
            ..Default::default()
        };
        if count > 0 {
            let tab = options(false);
            on_key_with("tab", tab, move |_| {
                let draft = draft_sig.get();
                let Some(trigger) = draft_model::detect_trigger(&draft.text, draft.caret) else {
                    return;
                };
                let provider = session.meta.with(|meta| meta.provider);
                let items = suggestion_items(store, session, &trigger);
                if items.is_empty() {
                    return;
                }
                let index = highlight.get_untracked().min(items.len() - 1);
                apply_selected_suggestion(draft_sig, provider, &items[index], &trigger, input_ref);
                dismissed.set(false);
            });
            on_key_with("down", options(true), move |_| {
                highlight.update(|index| {
                    let current = (*index).min(count - 1);
                    *index = (current + 1) % count;
                });
            });
            on_key_with("up", options(true), move |_| {
                highlight.update(|index| {
                    let current = (*index).min(count - 1);
                    *index = if current == 0 { count - 1 } else { current - 1 };
                });
            });
        }
        on_key_with("escape", options(false), move |_| dismissed.set(true));

        if count == 0 {
            return;
        }
        let items = suggestion_items(store, session, &trigger);
        let (rows, content_height) = trigger_layout(&items, trigger.kind);
        let viewport = content_height.min(TRIGGER_MENU_MAX_HEIGHT);
        let index = selected.min(rows.len() - 1);
        let (top, bottom) = rows[index];
        let offset = scroll_offset.get_untracked();
        let mut target = offset;
        if top < offset {
            target = top;
        } else if bottom > offset + viewport {
            target = bottom - viewport;
        }
        let max_offset = (content_height - viewport).max(0.0);
        let target = target.clamp(0.0, max_offset);
        if (target - offset).abs() > 0.5 {
            scroll_offset.set(target);
            scroll_ref.scroll_to_offset(px(target), false);
        }
    });
    dynamic(move || {
        if dismissed.get() {
            return view().into_element();
        }
        let draft = draft_sig.get();
        let Some(trigger) = draft_model::detect_trigger(&draft.text, draft.caret) else {
            return view().into_element();
        };
        let provider = session.meta.with(|meta| meta.provider);
        let items = suggestion_items(store, session, &trigger);
        if items.is_empty() {
            let show_empty = match trigger.kind {
                TriggerKind::Slash => !trigger.query.is_empty(),
                TriggerKind::Skill => provider == ProviderKind::Codex && !trigger.query.is_empty(),
                TriggerKind::Mention => false,
            };
            if !show_empty {
                return view().into_element();
            }
            let message = if trigger.kind == TriggerKind::Skill {
                tr("No matching skills", "没有匹配的技能")
            } else {
                tr("No matching commands", "没有匹配的命令")
            };
            return trigger_overlay(
                &anchor_ref,
                dismissed,
                view()
                    .role(AccessibilityRole::Listbox)
                    .w_full()
                    .px(px(10.0))
                    .py(px(8.0))
                    .child(
                        text(message)
                            .text_size(px(11.5))
                            .text_color(move || theme().muted_foreground),
                    ),
            )
            .into_element();
        }
        let selected = highlight.get().min(items.len() - 1);
        let mut list = view()
            .role(AccessibilityRole::Listbox)
            .w_full()
            .flex_col()
            .gap(px(TRIGGER_LIST_GAP))
            .p(px(TRIGGER_LIST_PADDING));
        let mut last_group: Option<SuggestionGroup> = None;
        for (index, item) in items.into_iter().enumerate() {
            let is_selected = index == selected;
            let is_skill = matches!(item, Suggestion::Skill { .. });
            if trigger.kind != TriggerKind::Mention
                && let Some(group) = item.group()
                && last_group != Some(group)
            {
                list = list.child(suggestion_group_heading(group, "trigger"));
                last_group = Some(group);
            }
            let (label, detail) = match &item {
                Suggestion::Mention(path) => (draft_model::format_mention(path), String::new()),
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
                Suggestion::Skill { name, description } => {
                    (skills::skill_token(provider, name), description.clone())
                }
            };
            let trigger_for_press = trigger.clone();
            let item_for_press = item.clone();
            let option_label = if detail.is_empty() {
                label.clone()
            } else {
                format!("{label} — {detail}")
            };
            let row = button()
                .test_id(&format!("trigger-option-{index}"))
                .selected(is_selected)
                .accessibility_label(move || Some(SharedString::from(option_label.clone())))
                .w_full()
                .h(px(TRIGGER_ROW_HEIGHT))
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .px(px(8.0))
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
                .on_mouse_move(move |event: &MouseEvent| {
                    let pos = (event.page_position.x.0, event.page_position.y.0);
                    if hover_pos.get_untracked() != Some(pos) {
                        hover_pos.set(Some(pos));
                        if highlight.get_untracked() != index {
                            highlight.set(index);
                        }
                    }
                })
                .on_press(move || {
                    apply_selected_suggestion(
                        draft_sig,
                        provider,
                        &item_for_press,
                        &trigger_for_press,
                        input_ref,
                    );
                    dismissed.set(false);
                });
            list = list.child(
                row.child(when(is_skill, move || {
                    view()
                        .flex_none()
                        .text_color(move || theme().muted_foreground)
                        .child(
                            svg(ImageSrc::svg_markup(SKILL_ICON))
                                .flex_none()
                                .w(px(13.0))
                                .h(px(13.0)),
                        )
                }))
                .child(
                    text(label)
                        .flex_none()
                        .font_family("monospace")
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().foreground)
                        .truncate(),
                )
                .child(
                    text(detail)
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground)
                        .truncate(),
                ),
            );
        }
        trigger_overlay(
            &anchor_ref,
            dismissed,
            scroll()
                .element_ref(&scroll_ref)
                .w_full()
                .max_h(px(TRIGGER_MENU_MAX_HEIGHT))
                .on_scroll(move |event: &ScrollEvent| {
                    scroll_offset.set(event.offset.y.0);
                })
                .child(list),
        )
        .into_element()
    })
}

fn trigger_layout(items: &[Suggestion], trigger_kind: TriggerKind) -> (Vec<(f32, f32)>, f32) {
    let mut rows = vec![(0.0, 0.0); items.len()];
    let mut y = TRIGGER_LIST_PADDING;
    let mut placed = false;
    let mut last_group: Option<SuggestionGroup> = None;
    for (index, item) in items.iter().enumerate() {
        if trigger_kind != TriggerKind::Mention
            && let Some(group) = item.group()
            && last_group != Some(group)
        {
            if placed {
                y += TRIGGER_LIST_GAP;
            }
            y += SUGGESTION_GROUP_HEIGHT;
            placed = true;
            last_group = Some(group);
        }
        if placed {
            y += TRIGGER_LIST_GAP;
        }
        let top = y;
        y += TRIGGER_ROW_HEIGHT;
        rows[index] = (top, y);
        placed = true;
    }
    (rows, y + TRIGGER_LIST_PADDING)
}

fn trigger_overlay(
    anchor_ref: &ElementRef,
    dismissed: Signal<bool>,
    content: impl IntoElement,
) -> impl IntoElement {
    overlay()
        .test_id("composer-trigger-menu")
        .anchor(anchor_ref)
        .placement(Placement::Top)
        .align(Align::Start)
        .offset(Points(8.0))
        .margin(Points(8.0))
        .w(px(TRIGGER_MENU_WIDTH))
        .flex_col()
        .rounded(px(12.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.55))
        .bg(move || theme().card)
        .shadow_md()
        .on_cancel(move || dismissed.set(true))
        .on_press_outside(move |_point: &Point<Points>| dismissed.set(true))
        .child(content)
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
