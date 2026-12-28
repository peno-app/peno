//! Shared tooltip primitives for status chips.

use super::super::*;

const TOOLTIP_WIDTH: f32 = 268.0;
const TOOLTIP_PAD_X: f32 = 16.0;
pub(super) const TOOLTIP_INNER_WIDTH: f32 = TOOLTIP_WIDTH - TOOLTIP_PAD_X * 2.0;

pub(super) fn tooltip_icon(markup: &str, color: AdaptiveColor) -> AnyElement {
    view()
        .flex_none()
        .text_color(move || color)
        .child(svg(ImageSrc::svg_markup(markup)).w(px(14.0)).h(px(14.0)))
        .into_element()
}

pub(super) fn tooltip_header(
    title: String,
    icon: AnyElement,
    accent: AdaptiveColor,
    badge: Option<(String, AdaptiveColor)>,
) -> impl IntoElement {
    let mut row = view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(
            view()
                .flex_none()
                .w(px(24.0))
                .h(px(24.0))
                .rounded(px(7.0))
                .items_center()
                .justify_center()
                .bg(move || accent.opacity(0.12))
                .child(icon),
        )
        .child(
            text(title)
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground)
                .truncate(),
        );
    if let Some((label, color)) = badge {
        row = row.child(
            view()
                .flex_none()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .px(px(6.0))
                .py(px(2.0))
                .rounded_full()
                .bg(move || color.opacity(0.12))
                .child(
                    view()
                        .flex_none()
                        .w(px(5.0))
                        .h(px(5.0))
                        .rounded_full()
                        .bg(move || color),
                )
                .child(
                    text(label)
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || color),
                ),
        );
    }
    row
}

pub(super) fn tooltip_card(
    test_id: &'static str,
    header: impl IntoElement,
    body: impl IntoElement,
) -> impl IntoElement {
    view()
        .test_id(test_id)
        .w(px(TOOLTIP_WIDTH))
        .p(px(TOOLTIP_PAD_X))
        .rounded_2xl()
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.55))
        .bg(move || theme().popover)
        .shadow_md()
        .flex_col()
        .gap(px(10.0))
        .child(header)
        .child(body)
}

pub(super) fn tooltip_hero(
    value: String,
    subtitle: String,
    accent: AdaptiveColor,
) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(3.0))
        .child(
            text(value)
                .text_size(px(27.0))
                .tabular_nums()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || accent),
        )
        .child(
            text(subtitle)
                .text_xs()
                .text_color(move || theme().muted_foreground),
        )
}

pub(super) fn tooltip_row(
    label: String,
    value: String,
    value_color: Option<AdaptiveColor>,
) -> impl IntoElement {
    let color = value_color.unwrap_or_else(|| theme().foreground);
    view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            text(label)
                .flex_none()
                .text_size(px(13.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(value)
                .min_w(px(0.0))
                .font_family("monospace")
                .tabular_nums()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || color)
                .truncate(),
        )
}

pub(super) fn tooltip_divider() -> impl IntoElement {
    view()
        .w_full()
        .h(px(1.0))
        .bg(move || theme().border.opacity(0.35))
}

pub(super) fn tooltip_caption(value: String) -> impl IntoElement {
    text(value)
        .w_full()
        .text_xs()
        .text_color(move || theme().muted_foreground)
}

pub(super) fn tooltip_progress_bar(pct: Option<u8>, color: AdaptiveColor) -> impl IntoElement {
    let width = pct
        .map(|pct| TOOLTIP_INNER_WIDTH * f32::from(pct.min(100)) / 100.0)
        .unwrap_or(0.0);
    let mut track = view()
        .w_full()
        .h(px(6.0))
        .rounded_full()
        .overflow_hidden()
        .flex_row()
        .bg(move || theme().muted);
    if width > 0.0 {
        track = track.child(
            view()
                .flex_none()
                .h_full()
                .w(px(width.max(3.0)))
                .rounded_full()
                .bg(move || color),
        );
    }
    track
}
