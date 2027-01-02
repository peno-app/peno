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

use nsh_icon_lucide::Lucide;

pub(crate) const ICON_CHEVRON_RIGHT: &str = Lucide::ChevronRight.data_uri();
#[cfg(test)]
pub(crate) const ICON_QR_CODE: &str = Lucide::QrCode.data_uri();
#[cfg(test)]
pub(crate) const ICON_LINK: &str = Lucide::Link.data_uri();
pub(crate) const ICON_BOOK: &str = Lucide::BookOpen.data_uri();
#[cfg(test)]
pub(crate) const ICON_RETRY: &str = Lucide::RotateCcw.data_uri();
#[cfg(test)]
pub(crate) const ICON_COPY_LOG: &str = Lucide::Copy.data_uri();
#[cfg(test)]
pub(crate) const ICON_UNPAIR: &str = Lucide::Unplug.data_uri();
#[cfg(test)]
pub(crate) const ICON_SETTINGS: &str = Lucide::Settings.data_uri();
#[cfg(test)]
pub(crate) const ICON_EXTERNAL: &str = Lucide::ExternalLink.data_uri();
pub(crate) const ICON_FLASH: &str = Lucide::Zap.data_uri();
pub(crate) const ICON_CAMERA: &str = Lucide::Camera.data_uri();
#[cfg(test)]
pub(crate) const ICON_CLIPBOARD: &str = Lucide::ClipboardList.data_uri();
pub(crate) const ICON_CLOSE: &str = Lucide::X.data_uri();
#[cfg(test)]
pub(crate) const ICON_MONITOR: &str = Lucide::Monitor.data_uri();
#[cfg(test)]
pub(crate) const ICON_PHONE: &str = Lucide::Smartphone.data_uri();
pub(crate) const ICON_SHIELD_CHECK: &str = Lucide::ShieldCheck.data_uri();
#[cfg(test)]
pub(crate) const ICON_LOCK: &str = Lucide::Lock.data_uri();
#[cfg(test)]
pub(crate) const ICON_CHECK: &str = Lucide::Check.data_uri();
pub(crate) const ICON_SPARK: &str = Lucide::Sparkle.data_uri();
pub(crate) const ICON_WARNING: &str = Lucide::TriangleAlert.data_uri();
#[cfg(test)]
pub(crate) const ICON_IMAGE_PICK: &str = Lucide::Image.data_uri();
#[cfg(test)]
pub(crate) const ICON_EDIT: &str = Lucide::SquarePen.data_uri();
#[cfg(test)]
pub(crate) const ICON_PIN: &str = Lucide::Pin.data_uri();
#[cfg(test)]
pub(crate) const ICON_ARCHIVE: &str = Lucide::Archive.data_uri();
#[cfg(test)]
pub(crate) const ICON_TRASH: &str = Lucide::Trash.data_uri();
pub(crate) const ICON_FOLDER: &str = Lucide::Folder.data_uri();
#[cfg(test)]
pub(crate) const ICON_FOLDER_OPEN: &str = Lucide::FolderOpen.data_uri();

const ICON_SKILL: &str = Lucide::Sparkles.data_uri();
const ICON_COMMAND: &str = Lucide::Terminal.data_uri();
const ICON_AGENT: &str = Lucide::Bot.data_uri();

/// Draws a Lucide data URI or custom artwork markup as a decorative icon in the surrounding text color.
pub(crate) fn icon(
    src: &'static str,
    size: f32,
    color: impl IntoReactive<AdaptiveColor> + 'static,
) -> impl IntoElement {
    let image = if src.starts_with("data:") {
        ImageSrc::from(src)
    } else {
        ImageSrc::svg_markup(src)
    };
    svg(image)
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .accessibility_elements_hidden(true)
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

/// The V2 mark's open ring and orange dot as an SVG data URI (artwork, not a UI icon).
#[cfg(test)]
const LINK_PROGRESS_MARK: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'%3E%3Cpath d='M14.5 3.65A8.6 8.6 0 1 0 20.4 11' stroke='currentColor' stroke-linecap='round' stroke-width='2.3' fill='none'/%3E%3Ccircle cx='18.6' cy='6.24' r='2.42' fill='%23ff8001'/%3E%3C/svg%3E";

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
    view()
        .self_center()
        .size(px(size))
        .accessibility_elements_hidden(true)
        .bind_motion(&spin)
        .child(
            svg(ImageSrc::from(LINK_PROGRESS_MARK))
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
