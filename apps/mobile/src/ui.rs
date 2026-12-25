//! Shared mobile controls and icons.
pub(crate) mod folders;
pub(crate) mod loading;
pub(crate) mod process;
pub(crate) mod sessions;
pub(crate) mod usage;
use super::*;
use nsh_base::{CommandEntry, CommandGroup, CommandItem, command};

pub(crate) const ICON_CHEVRON_RIGHT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6 6 6-6 6"/></svg>"#;
pub(crate) const ICON_QR_CODE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><path d="M14 14h3v3h-3zM21 14v.01M14 21v.01M18 18h3v3h-3z"/></svg>"#;
pub(crate) const ICON_CLIPBOARD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="8" y="2" width="8" height="4" rx="1"/><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/><path d="M9 12h6M9 16h4"/></svg>"#;
pub(crate) const ICON_CLOSE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="m6 6 12 12M18 6 6 18"/></svg>"#;
pub(crate) const ICON_MONITOR: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8m-4-4v4"/></svg>"#;
pub(crate) const ICON_SHIELD_CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9 12 2 2 4-4"/></svg>"#;
pub(crate) const ICON_LOCK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="11" width="18" height="11" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/></svg>"#;
pub(crate) const ICON_CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"#;
pub(crate) const ICON_SPARK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3l2.4 6.6L21 12l-6.6 2.4L12 21l-2.4-6.6L3 12l6.6-2.4z"/></svg>"#;
pub(crate) const ICON_WARNING: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 9v4m0 4h.01M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z"/></svg>"#;
pub(crate) const ICON_IMAGE_PICK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="8.5" cy="8.5" r="1.5"/><path d="m21 15-5-5L5 21"/></svg>"#;
pub(crate) const ICON_FOLDER: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4 20a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2z"/></svg>"#;
pub(crate) const ICON_FOLDER_OPEN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M2 17V6a2 2 0 0 1 2-2h5l2 3h8a2 2 0 0 1 2 2v2"/><path d="M2 17.5 5 11h17l-3 7a3 3 0 0 1-2.8 2H4a2 2 0 0 1-2-2.5Z"/></svg>"#;

/// Pairing hero graphic composed from views and SVG icons (token colors only).
pub(crate) fn pair_hero_illustration() -> impl IntoElement {
    view()
        .w_full()
        .h(px(112.))
        .rounded(px(22.))
        .bg(BLUE.opacity(0.06))
        .border_1()
        .border_color(BLUE.opacity(0.12))
        .items_center()
        .justify_center()
        .accessibility_elements_hidden(true)
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(18.))
                // Laptop
                .child(
                    view()
                        .w(px(70.))
                        .h(px(48.))
                        .rounded(px(9.))
                        .bg(PANEL)
                        .border(px(1.5))
                        .border_color(BLUE)
                        .p(px(9.))
                        .gap(px(6.))
                        .child(view().w(px(26.)).h(px(5.)).rounded_full().bg(BLUE.opacity(0.8)))
                        .child(view().w(px(44.)).h(px(4.)).rounded_full().bg(MUTED.opacity(0.35)))
                        .child(view().w(px(34.)).h(px(4.)).rounded_full().bg(MUTED.opacity(0.35))),
                )
                // End-to-end encrypted link badge
                .child(
                    view()
                        .size(px(42.))
                        .rounded_full()
                        .bg(BLUE)
                        .items_center()
                        .justify_center()
                        .child(icon(ICON_SHIELD_CHECK, 24., WHITE)),
                )
                // Phone with QR card
                .child(
                    view()
                        .w(px(46.))
                        .h(px(78.))
                        .rounded(px(11.))
                        .bg(PANEL)
                        .border(px(1.5))
                        .border_color(BLUE)
                        .items_center()
                        .justify_center()
                        .child(icon(ICON_QR_CODE, 24., BLUE)),
                ),
        )
}

/// Bottom trust line with lock icon.
pub(crate) fn trust_note(label: &'static str) -> impl IntoElement {
    view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .py(px(2.))
        .child(icon(ICON_LOCK, 13., MUTED))
        .child(text(label).text_xs().text_center().text_color(MUTED))
}
const ICON_SKILL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 21.73a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73z"/><path d="M12 22V12m-8.7-5 8.7 5 8.7-5M7.5 4.27l9 5.15"/></svg>"#;
const ICON_COMMAND: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><path d="m8 9-3 3 3 3M16 9l3 3-3 3M14 5l-4 14"/></svg>"#;
const ICON_AGENT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><rect x="5" y="5" width="14" height="14" rx="3"/><path d="M9 9h.01M15 9h.01M8 14c1.3 1 2.7 1 4 0s2.7 0 4 0"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3"/></svg>"#;

pub(crate) fn icon(
    markup: &'static str,
    size: f32,
    color: impl IntoReactive<AdaptiveColor> + 'static,
) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .w(px(size))
        .h(px(size))
        .text_color(color)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldAction {
    Scan,
    Paste,
}

/// Quiet 44×44pt touch target holding a small circular clear badge at the
/// trailing edge of the invitation input. Shown only when the field has text.
pub(crate) fn field_clear_button(
    id: &'static str,
    label_text: &'static str,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(id)
        .accessibility_label(label_text)
        .w(px(44.))
        .h(px(44.))
        .flex_none()
        .items_center()
        .justify_center()
        .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE).rounded_xl())
        .on_press(press)
        .child(
            view()
                .w(px(22.))
                .h(px(22.))
                .rounded_full()
                .items_center()
                .justify_center()
                .bg(MUTED.opacity(0.14))
                .transition_colors()
                .duration(120.)
                .ease_out()
                .hover(|s| s.bg(MUTED.opacity(0.22)))
                .active(|s| s.bg(MUTED.opacity(0.30)))
                .child(icon(ICON_CLOSE, 14., MUTED)),
        )
}

/// Labeled secondary action (Paste / Scan) placed below the invitation input.
pub(crate) fn field_action_button(
    variant: FieldAction,
    id: &'static str,
    label_text: &'static str,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(id)
        .accessibility_label(label_text)
        .h(px(44.))
        .flex_1()
        .min_w(px(0.))
        .rounded_xl()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .transition_colors()
        .duration(120.)
        .ease_out()
        .bg(BLUE.opacity(0.08))
        .hover(|s| s.bg(BLUE.opacity(0.14)))
        .active(|s| s.bg(BLUE.opacity(0.20)))
        .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
        .on_press(press)
        .child(icon(
            match variant {
                FieldAction::Scan => ICON_QR_CODE,
                FieldAction::Paste => ICON_CLIPBOARD,
            },
            16.,
            BLUE,
        ))
        .child(
            text(label_text)
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(BLUE),
        )
}

/// Borderless 44×44pt close icon target for modal headers: paired with
/// `header_left_system_item(HeaderSystemItem::Close)` so iOS renders UIKit's own
/// bar button (`×`) and forwards presses here.
pub(crate) fn close_icon_button(
    id: &'static str,
    label_text: &'static str,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(id)
        .accessibility_label(label_text)
        .w(px(44.))
        .h(px(44.))
        .rounded_full()
        .items_center()
        .justify_center()
        .transition_colors()
        .duration(120.)
        .ease_out()
        .hover(|s| s.bg(MUTED.opacity(0.10)))
        .active(|s| s.bg(MUTED.opacity(0.18)))
        .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
        .on_press(press)
        .child(icon(ICON_CLOSE, 20., MUTED))
}

const CHEVRON_MS: f32 = 140.;
const INSTANT_MS: f32 = 120.;
const FAST_MS: f32 = 180.;

fn skill_row(entry: &CommandEntry) -> impl IntoElement + use<> {
    let detail = entry.keywords.first().cloned().unwrap_or_default();
    let icon_markup = match entry.group.as_deref() {
        Some(group) if group == crate::i18n::tr("Local", "本地") => ICON_COMMAND,
        Some(group) if group == crate::i18n::tr("Agent", "智能体") => ICON_AGENT,
        _ => ICON_SKILL,
    };
    view()
        .w_full()
        .min_h_12()
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .child(icon(icon_markup, 18., MUTED))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .child(
                    text(entry.id.clone())
                        .font_family("monospace")
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(INK)
                        .truncate(),
                )
                .child(
                    (!detail.is_empty())
                        .then(|| text(detail).text_sm().text_color(MUTED).truncate()),
                ),
        )
}

pub(crate) fn skill_menu(
    items: Memo<Vec<CommandItem>>,
    query: impl Fn() -> Option<SharedString> + 'static,
    status: impl Fn() -> &'static str + 'static,
    menu: ComponentRef<nsh_base::Command>,
    highlighted: Signal<Option<SharedString>>,
    select: impl Fn(&SharedString) + 'static,
    dismiss: impl Fn() + Copy + 'static,
) -> impl IntoElement {
    let enter = motion().entering(
        MotionSpec::new(KeyframeTiming::new(FAST_MS).easing(Easing::EaseOut))
            .values(MotionChannel::Opacity, [0., 1.])
            .values(MotionChannel::TranslateY, [4., 0.]),
    );
    let feedback = if reduce_motion() { 0. } else { INSTANT_MS };
    view()
        .test_id("chat-skills")
        .bind_motion(&enter)
        .w_full()
        .rounded_2xl()
        .overflow_hidden()
        .border_1()
        .border_color(MUTED.opacity(0.18))
        .bg(PANEL)
        .px_1()
        .pb_1()
        .child(
            view()
                .flex_row()
                .items_center()
                .pl_3()
                .child(
                    text(i18n::slash_title)
                        .flex_1()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(MUTED),
                )
                .child(
                    button()
                        .test_id("chat-skills-close")
                        .w_12()
                        .h_12()
                        .items_center()
                        .justify_center()
                        .accessibility_label(i18n::dismiss_skills())
                        .rounded_full()
                        .transition_colors()
                        .duration(feedback)
                        .ease_out()
                        .hover(|s| s.bg(MUTED.opacity(0.06)))
                        .active(|s| s.bg(MUTED.opacity(0.16)))
                        .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
                        .on_press(dismiss)
                        .child(icon(ICON_CLOSE, 18., MUTED)),
                ),
        )
        .child(
            command()
                .component_ref(&menu)
                .accessibility_label(i18n::slash_title())
                .searchable(false)
                .query(query)
                .items(move || items.get())
                .list_style(|s| {
                    s.max_h(move || {
                        px(((window().height.0 - keyboard_height().0) * 0.38).clamp(56., 224.))
                    })
                })
                .item_class("rounded-xl hover:bg-accent/60 focus:bg-accent active:bg-primary/20")
                .item_style(move |s| s.transition_colors().duration(feedback).ease_out())
                .render_item(skill_row)
                .empty(
                    text(status)
                        .px_3()
                        .pt_1()
                        .pb_3()
                        .text_sm()
                        .text_color(MUTED),
                )
                .on_highlight_change(move |id: &Option<SharedString>| highlighted.set(id.clone()))
                .render_group(|group: &CommandGroup| {
                    text(group.heading.clone())
                        .px_3()
                        .py_1()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(MUTED)
                })
                .on_select(select)
                .on_cancel(dismiss),
        )
}
