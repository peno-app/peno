//! Shared mobile controls and icons.
pub(crate) mod folders;
pub(crate) mod loading;
pub(crate) mod process;
pub(crate) mod sessions;
#[cfg(test)]
pub(crate) mod sheet;
pub(crate) mod usage;
pub(crate) mod workspace_icons;
use super::*;
use nsh_base::{CommandEntry, CommandItem, command};

pub(crate) const ICON_CHEVRON_RIGHT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6 6 6-6 6"/></svg>"#;
macro_rules! stroke_icon {
    ($path:literal) => {
        concat!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d=""#, $path, r#""/></svg>"#)
    };
}

#[cfg(test)]
pub(crate) const ICON_QR_CODE: &str = stroke_icon!("M3 8V3h5m8 0h5v5M3 16v5h5m8 0h5v-5M2 12h20");
#[cfg(test)]
pub(crate) const ICON_LINK: &str =
    stroke_icon!("M9 15l6-6M7 11l-3 3a4 4 0 1 0 6 6l3-3M11 7l3-3a4 4 0 1 1 6 6l-3 3");
pub(crate) const ICON_BOOK: &str =
    stroke_icon!("M12 6q-5-3-10-2v15q5-1 10 2 5-3 10-2V4q-5-1-10 2v15");
#[cfg(test)]
pub(crate) const ICON_RETRY: &str =
    stroke_icon!("M21 10a9 9 0 0 0-15-5L3 8m0-5v5h5m-5 6a9 9 0 0 0 15 5l3-3m0 5v-5h-5");
#[cfg(test)]
pub(crate) const ICON_COPY_LOG: &str = stroke_icon!(
    "M10 8h9q2 0 2 2v9q0 2-2 2h-9q-2 0-2-2v-9q0-2 2-2ZM15 4q0-2-2-2H5Q3 2 3 4v10q0 2 2 2"
);
#[cfg(test)]
pub(crate) const ICON_UNPAIR: &str =
    stroke_icon!("M3 3l18 18M6 12l-2 2a4 4 0 1 0 6 6l2-2M12 6l2-2a4 4 0 1 1 6 6l-2 2");
#[cfg(test)]
pub(crate) const ICON_SETTINGS: &str = stroke_icon!(
    "m9.5 3 .7-1h3.6l.7 2 2 .9 2-.7 2.2 2.3-.6 2 1 2 1 .4v3.2l-1.8.7-.9 2 .5 2-2.4 2-2-.7-2 .9-.5 1H10l-.7-1.7-2-.9-2 .5-2.1-2.3.6-2-.9-2-1-.5V10l1.9-.8.9-1.9-.5-2 2.4-2 2 .6Z M15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0"
);
#[cfg(test)]
pub(crate) const ICON_EXTERNAL: &str =
    stroke_icon!("M8 5H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3M14 3h7v7m0-7L10 14");
pub(crate) const ICON_FLASH: &str = stroke_icon!("M14 2 4 14h7l-1 8 10-12h-7Z");
pub(crate) const ICON_CAMERA: &str = stroke_icon!(
    "M4 7h4l2-3h4l2 3h4q2 0 2 2v9q0 2-2 2H4q-2 0-2-2V9q0-2 2-2ZM16 13a4 4 0 1 1-8 0 4 4 0 1 1 8 0Z"
);
#[cfg(test)]
pub(crate) const ICON_CLIPBOARD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="8" y="2" width="8" height="4" rx="1"/><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/><path d="M9 12h6M9 16h4"/></svg>"#;
pub(crate) const ICON_CLOSE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="m6 6 12 12M18 6 6 18"/></svg>"#;
#[cfg(test)]
pub(crate) const ICON_MONITOR: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8m-4-4v4"/></svg>"#;
#[cfg(test)]
pub(crate) const ICON_PHONE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="7" y="2" width="10" height="20" rx="2"/><path d="M11 18h2"/></svg>"#;
pub(crate) const ICON_SHIELD_CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9 12 2 2 4-4"/></svg>"#;
#[cfg(test)]
pub(crate) const ICON_LOCK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="11" width="18" height="11" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/></svg>"#;
#[cfg(test)]
pub(crate) const ICON_CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"#;
pub(crate) const ICON_SPARK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3l2.4 6.6L21 12l-6.6 2.4L12 21l-2.4-6.6L3 12l6.6-2.4z"/></svg>"#;
pub(crate) const ICON_WARNING: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 9v4m0 4h.01M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z"/></svg>"#;
#[cfg(test)]
pub(crate) const ICON_IMAGE_PICK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="8.5" cy="8.5" r="1.5"/><path d="m21 15-5-5L5 21"/></svg>"#;
#[cfg(test)]
pub(crate) const ICON_EDIT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z"/></svg>"#;
#[cfg(test)]
pub(crate) const ICON_PIN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3h12M8 3v7l-4 5h16l-4-5V3M12 15v7"/></svg>"#;
#[cfg(test)]
pub(crate) const ICON_ARCHIVE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3h18v5H3zM5 8v13h14V8M10 12h4"/></svg>"#;
#[cfg(test)]
pub(crate) const ICON_TRASH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7"/></svg>"#;
pub(crate) const ICON_FOLDER: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4 20a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2z"/></svg>"#;
#[cfg(test)]
pub(crate) const ICON_FOLDER_OPEN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M2 17V6a2 2 0 0 1 2-2h5l2 3h8a2 2 0 0 1 2 2v2"/><path d="M2 17.5 5 11h17l-3 7a3 3 0 0 1-2.8 2H4a2 2 0 0 1-2-2.5Z"/></svg>"#;

const ICON_SKILL: &str =
    stroke_icon!("m12 3 2.8 5.8 6.4.9-4.6 4.5 1.1 6.3-5.7-3-5.7 3 1.1-6.3-4.6-4.5 6.4-.9Z");
const ICON_COMMAND: &str = stroke_icon!("m4 5 7 7-7 7m9 0h7");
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

pub(crate) fn feedback_ms() -> f32 {
    if reduce_motion() { 0. } else { INSTANT_MS }
}

/// A settings row or quiet icon target. Keep keyboard focus independent of touch feedback.
pub(crate) fn row_control(id: &str) -> nsh_base::ButtonElement {
    button()
        .test_id(id)
        .min_h_12()
        .flex_row()
        .items_center()
        .transition_colors()
        .duration(feedback_ms)
        .ease_out()
        .hover(|s| s.bg(INK.opacity(0.04)))
        .active(|s| s.bg(INK.opacity(0.09)))
        .focus_visible(|s| s.outline(px(2.)).outline_color(FOCUS))
        .disabled_style(|s| s.opacity(0.5))
}

pub(crate) fn icon_control(id: &str) -> nsh_base::ButtonElement {
    row_control(id)
        .size(px(48.))
        .flex_none()
        .justify_center()
        .rounded_full()
}

/// A navigation bar icon uses opacity feedback, not a second background under the system chrome.
#[cfg(test)]
pub(crate) fn header_icon_control(id: &str) -> nsh_base::ButtonElement {
    button()
        .test_id(id)
        .size(px(48.))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .transition_opacity()
        .duration(feedback_ms)
        .ease_out()
        .hover(|s| s.opacity(0.85))
        .active(|s| s.opacity(0.55))
        .selected_style(|s| s.opacity(0.82))
        .focus_visible(|s| s.outline(px(2.)).outline_color(FOCUS))
}

#[derive(Clone, Copy, PartialEq)]
#[cfg(test)]
pub(crate) enum ActionStyle {
    #[cfg(test)]
    Primary,
    Outline,
    #[cfg(test)]
    Quiet,
    #[cfg(test)]
    Ghost,
    #[cfg(test)]
    Danger,
    Inverse,
    InverseGhost,
}

#[cfg(test)]
impl ActionStyle {
    fn colors(self) -> (AdaptiveColor, AdaptiveColor) {
        match self {
            #[cfg(test)]
            Self::Primary => (BLUE_BUTTON, BUTTON_TEXT),
            Self::Outline => (PANEL, INK),
            #[cfg(test)]
            Self::Quiet => (QUIET, MUTED),
            #[cfg(test)]
            Self::Ghost => (AdaptiveColor::TRANSPARENT, INK),
            #[cfg(test)]
            Self::Danger => (DANGER_BG, RED),
            Self::Inverse => (IVORY, HERO_DARK),
            Self::InverseGhost => (AdaptiveColor::TRANSPARENT, IVORY),
        }
    }
}

/// Full-width mobile commands. A wrapping label can grow past the minimum target height.
#[cfg(test)]
pub(crate) fn action_button(
    id: &str,
    label: impl Fn() -> &'static str + 'static,
    glyph: Option<&'static str>,
    style: impl Fn() -> ActionStyle + Copy + 'static,
) -> nsh_base::ButtonElement {
    let foreground = move || style().colors().1;
    button()
        .test_id(id)
        .w_full()
        .min_h(px(52.))
        .px_4()
        .py_2()
        .flex_row()
        .items_center()
        .justify_center()
        .gap_2()
        .rounded_2xl()
        .bg(move || style().colors().0)
        .border_1()
        .border_color(move || {
            if style() == ActionStyle::Outline {
                OUTLINE
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .transition_colors()
        .duration(feedback_ms)
        .ease_out()
        .hover(|s| s.opacity(0.9))
        .active(|s| s.opacity(0.74))
        .disabled_style(|s| s.opacity(0.5))
        .focus_visible(|s| {
            s.outline(px(2.)).outline_color(move || match style() {
                ActionStyle::Inverse | ActionStyle::InverseGhost => BRAND_ORANGE,
                _ => FOCUS,
            })
        })
        .child(glyph.map(|mark| icon(mark, 20., foreground)))
        .child(
            text(label)
                .flex_shrink(1.)
                .min_w_0()
                .text_base()
                .text_center()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(foreground),
        )
}

#[cfg(test)]
pub(crate) fn trust_note(label: &'static str) -> impl IntoElement {
    view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_center()
        .gap_2()
        .py_1()
        .child(icon(ICON_LOCK, 16., MUTED))
        .child(
            text(label)
                .flex_shrink(1.)
                .min_w_0()
                .text_sm()
                .text_center()
                .text_color(MUTED),
        )
}

#[cfg(test)]
pub(crate) fn field_clear_button(
    id: &'static str,
    label_text: &'static str,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    icon_control(id)
        .accessibility_label(label_text)
        .on_press(press)
        .child(icon(ICON_CLOSE, 20., MUTED))
}

#[cfg(test)]
pub(crate) fn paste_inline_button(
    id: &'static str,
    label_text: &'static str,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    icon_control(id)
        .accessibility_label(label_text)
        .on_press(press)
        .child(icon(ICON_CLIPBOARD, 20., INK))
}

pub(crate) fn disclosure_chevron(open: Signal<bool>) -> impl IntoElement {
    view()
        .flex_none()
        .accessibility_elements_hidden(true)
        .transition_transform()
        .duration(|| if reduce_motion() { 0. } else { CHEVRON_MS })
        .ease_out()
        .rotate(move || deg(if open.get() { 90. } else { 0. }))
        .child(icon(ICON_CHEVRON_RIGHT, 20., MUTED))
}

/// The V2 mark's open ring and orange dot, used only while a link is in progress.
#[cfg(test)]
pub(crate) fn link_progress(size: f32) -> impl IntoElement {
    let spin = motion();
    effect(move || {
        if reduce_motion() {
            spin.stop();
            spin.reset();
        } else {
            spin.play(MotionPreset::Spin);
        }
    });
    let mark = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M14.5 3.65A8.6 8.6 0 1 0 20.4 11" stroke="currentColor" stroke-linecap="round" stroke-width="2.3" fill="none"/><circle cx="18.6" cy="6.24" r="2.42" fill="{}"/></svg>"#,
        BRAND_ORANGE.light.to_hex()
    );
    view()
        .self_center()
        .size(px(size))
        .accessibility_elements_hidden(true)
        .bind_motion(&spin)
        .child(
            svg(ImageSrc::svg_markup(&mark))
                .w_full()
                .h_full()
                .text_color(INK),
        )
}

/// Borderless close target backing UIKit's system close item and non-iOS headers.
pub(crate) fn close_icon_button(
    id: &'static str,
    label_text: &'static str,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    icon_control(id)
        .accessibility_label(label_text)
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
        .min_h(px(66.))
        .rounded(px(13.))
        .group_hover(|s| s.bg(SOFT))
        .group_focus_within(|s| s.bg(ACCENT_TINT))
        .group_active(|s| s.bg(QUIET))
        .transition_colors()
        .duration(feedback_ms)
        .ease_out()
        .flex_row()
        .items_center()
        .gap_4()
        .px_3()
        .py_2()
        .child(icon(icon_markup, 21., INK))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    text(entry.id.clone())
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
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
    view()
        .test_id("chat-skills")
        .when(!reduce_motion(), |v| {
            let enter = motion().entering(
                MotionSpec::new(KeyframeTiming::new(FAST_MS).easing(Easing::EaseOut))
                    .values(MotionChannel::Opacity, [0., 1.])
                    .values(MotionChannel::Scale, [0.97, 1.]),
            );
            v.bind_motion(&enter)
        })
        .w_full()
        .rounded(px(20.))
        .overflow_hidden()
        .border_1()
        .border_color(BORDER)
        .bg(PANEL)
        .px_2()
        .pt_1()
        .pb_2()
        .child(
            view()
                .flex_row()
                .items_center()
                .pl_3()
                .min_h(px(54.))
                .child(
                    text(i18n::slash_title)
                        .flex_1()
                        .min_w_0()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(INK),
                )
                .child(close_icon_button(
                    "chat-skills-close",
                    i18n::dismiss_skills(),
                    dismiss,
                )),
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
                .item_class("group")
                .group_style(|s| s.h(px(0.)).overflow_hidden())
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
                .on_select(select)
                .on_cancel(dismiss),
        )
}
