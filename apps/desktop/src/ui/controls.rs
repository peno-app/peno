//! Shared interactive controls and option rows.
//!
//! Pages keep their own layout, but selects, switches, segmented controls,
//! buttons and option rows come from here so density variants stay coherent.

use nsh_base::theme;
use nsh_core::element::{ImageSrc, svg};
use nsh_core::prelude::*;

mod button;
mod option_row;
mod row;
mod segmented;
mod select;
mod switch;
mod tokens;

pub(crate) use button::{Button, ButtonTone, ControlSize, IconButton, IconButtonTone};
pub(crate) use option_row::OptionRow;
pub(crate) use row::{RowButton, RowTone};
pub(crate) use segmented::{SegmentedOption, segmented_control};
pub(crate) use select::{SelectSize, SelectTriggerTone, app_select, select_trigger};
pub(crate) use switch::switch_control;
pub(crate) use tokens::*;

use crate::agent::provider::ProviderKind;
use crate::i18n::tr;

/// A named in-window modal dialog with a dimmed backdrop and a centered card.
/// Escape, the back button and the platform's close action call `on_close`.
pub(crate) fn modal_dialog<F, L, E>(
    test_id: &'static str,
    label: L,
    on_close: F,
    card: E,
) -> impl IntoElement
where
    F: Fn() + Clone + 'static,
    L: IntoReactive<SharedString> + 'static,
    E: IntoElement,
{
    nsh_base::dialog()
        .test_id(test_id)
        .label(label)
        .animation(if reduce_motion() {
            nsh_core::ModalAnimation::None
        } else {
            nsh_core::ModalAnimation::Fade
        })
        .close_on_escape(true)
        .on_cancel(on_close.clone())
        .on_close(on_close)
        .child(
            view()
                .flex_1()
                .w_full()
                .h_full()
                .relative()
                .flex_col()
                .items_center()
                .justify_center()
                .child(
                    view()
                        .absolute()
                        .inset_0()
                        .bg(move || super::theme::SCRIM.opacity(if dark() { 0.56 } else { 0.31 })),
                )
                .child(card),
        )
}

/// The top bar shared by form dialogs: title and a close button.
pub(crate) fn modal_header<T, F>(
    title: T,
    close_test_id: &'static str,
    on_close: F,
) -> impl IntoElement
where
    T: IntoReactive<SharedString> + 'static,
    F: Fn() + 'static,
{
    view()
        .w_full()
        .h(px(64.0))
        .flex_none()
        .px(px(24.0))
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .child(
            text(title)
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(20.0))
                .role(AccessibilityRole::Header)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground)
                .truncate(),
        )
        .child(
            IconButton::new(
                close_test_id,
                move || tr("Close", "关闭").to_owned(),
                control_icon(CLOSE_ICON, 18.0),
            )
            .size(ControlSize::Md)
            .on_press(on_close)
            .into_element(),
        )
}

/// Applies the quiet trigger chrome used by composer action controls: no border
/// or fill at rest, border and subtle fill on hover, border and accent fill
/// while open. Works on views and buttons alike.
macro_rules! quiet_trigger {
    ($trigger:expr, $open:expr) => {{
        let open = $open;
        let border_open = open.clone();
        let bg_open = open.clone();
        $trigger
            .border_curve(nsh_core::element::BorderCurve::Continuous)
            .border_1()
            .border_color(move || {
                if border_open() {
                    nsh_base::theme()
                        .border
                        .opacity($crate::ui::controls::QUIET_TRIGGER_BORDER_OPACITY)
                } else {
                    nsh_core::element::AdaptiveColor::TRANSPARENT
                }
            })
            .bg(move || {
                if bg_open() {
                    nsh_base::theme().accent
                } else {
                    nsh_core::element::AdaptiveColor::TRANSPARENT
                }
            })
            .hover(move |s| {
                s.border_color(move || {
                    nsh_base::theme()
                        .border
                        .opacity($crate::ui::controls::QUIET_TRIGGER_BORDER_OPACITY)
                })
                .bg(move || {
                    if open() {
                        nsh_base::theme().accent
                    } else {
                        nsh_base::theme()
                            .foreground
                            .opacity($crate::ui::controls::QUIET_TRIGGER_HOVER_BG_OPACITY)
                    }
                })
            })
            .transition_colors()
            .duration($crate::ui::controls::feedback_ms)
            .active(|s| s.opacity($crate::ui::controls::QUIET_TRIGGER_ACTIVE_OPACITY))
    }};
}
pub(crate) use quiet_trigger;

pub(crate) const CHECK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m4 12 5 5L20 6"/></svg>"#;
pub(crate) const CLOSE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M6 6l12 12M18 6 6 18"/></svg>"#;
pub(crate) const CHEVRON_DOWN_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;
pub(crate) const FOLDER_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>"#;
pub(crate) const USAGE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2a10 10 0 1 0 10 10H12zM16 2.5V8h5.5A9 9 0 0 0 16 2.5Z"/></svg>"#;
pub(crate) const SHIELD_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3 5 6v6c0 4.3 2.9 7.7 7 9 4.1-1.3 7-4.7 7-9V6z"/><path d="m9 12 2 2 4-4"/></svg>"#;
pub(crate) const QUEUE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h12"/><path d="M3 12h9"/><path d="M3 18h12"/><path d="M18 9v6"/><path d="M15 12h6"/></svg>"#;
pub(crate) const STEER_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 14 20 9 15 4"/><path d="M4 20v-7a4 4 0 0 1 4-4h12"/></svg>"#;
pub(crate) const EDIT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"/></svg>"#;
pub(crate) const REMOVE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#;

pub(crate) fn control_icon(markup: &'static str, size: f32) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .flex_none()
        .w(px(size))
        .h(px(size))
}

const REFRESH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 10a9 9 0 0 0-15-5L3 8m0-5v5h5m-5 6a9 9 0 0 0 15 5l3-3m0 5v-5h-5"/></svg>"#;

/// Refresh glyph that spins while `loading` is true.
pub(crate) fn spinning_refresh_icon(
    loading: impl Fn() -> bool + 'static,
    size: f32,
) -> impl IntoElement {
    let spin = motion();
    effect(move || {
        if loading() && !reduce_motion() {
            spin.play(MotionPreset::Spin);
        } else {
            spin.reset();
        }
    });
    view()
        .bind_motion(&spin)
        .child(control_icon(REFRESH_ICON, size))
}

pub(crate) fn provider_icon_view(kind: ProviderKind, size: f32) -> impl IntoElement {
    let markup = peno_provider_icons::svg(kind.as_str())
        .expect("every ProviderKind has a bundled provider icon");
    svg(ImageSrc::svg_markup(markup))
        .flex_none()
        .w(px(size))
        .h(px(size))
}

/// Neutral provider marks keep orange reserved for activity and selection.
pub(crate) fn agent_icon_tile(kind: ProviderKind, size: f32) -> impl IntoElement {
    view()
        .flex_none()
        .w(px(size))
        .h(px(size))
        .rounded(px(size * 0.28))
        .border_curve(BorderCurve::Continuous)
        .bg(move || theme().muted)
        .items_center()
        .justify_center()
        .text_color(move || theme().foreground)
        .child(provider_icon_view(kind, size * 0.6))
}
