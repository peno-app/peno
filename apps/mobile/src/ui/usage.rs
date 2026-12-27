//! Compact Home quota meters and flat, scrollable usage details.
use super::*;
use nsh_base::progress;
use probe::app::QuotaStatus;

pub(crate) fn provider_icon(
    source: impl Fn() -> Option<ImageSrc> + 'static,
    name: &str,
    size: f32,
) -> View {
    let initial = name.chars().next().unwrap_or('?').to_string();
    view()
        .size(px(size))
        .flex_none()
        .items_center()
        .justify_center()
        .accessibility_elements_hidden(true)
        .child(dynamic(move || match source() {
            Some(src) => svg(src).size(px(size)).text_color(INK).into_element(),
            None => text(initial.clone())
                .text_size(px(size * 0.75))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(INK)
                .into_element(),
        }))
}

/// Only complete percentage windows are drawn. Missing measurements and balances
/// are not zero usage. Progress exposes its exact value without a width tween.
pub(crate) fn usage_bar(value: u8, compact: bool, label: String) -> impl IntoElement {
    let tone = match value {
        90.. => RED,
        70.. => BRAND_ORANGE,
        _ if compact => MUTED.opacity(0.56),
        _ => BLUE_BUTTON,
    };
    progress()
        .test_id(if compact {
            "usage-meter"
        } else {
            "usage-progress"
        })
        .w_full()
        .value(f32::from(value))
        .accessibility_label(Some(SharedString::from(label)))
        .track_style(move |s| {
            s.w_full()
                .h(px(if compact { 3. } else { 7. }))
                .rounded_full()
                .bg(QUIET)
                .overflow_hidden()
        })
        .indicator_style(move |s| s.h_full().rounded_full().bg(tone))
}

#[derive(Clone, PartialEq)]
pub(crate) enum Reading {
    Percent(u8),
    Balance(String),
}

pub(crate) fn usage_chip(
    id: &str,
    label: impl Fn() -> String + 'static,
    short_name: &'static str,
    source: impl Fn() -> Option<ImageSrc> + 'static,
    reading: Memo<Option<Reading>>,
    status: impl Fn() -> QuotaStatus + Copy + 'static,
    press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    let loading = move || status() == QuotaStatus::Loading;
    let error = move || status() == QuotaStatus::Error;
    button()
        .test_id(id)
        .has_popup(true)
        .busy(loading)
        .accessibility_label(move || Some(label().into()))
        .accessibility_hint(i18n::usage_title())
        .min_h(px(54.))
        .min_w(|| px(110. * font_scale().max(1.)))
        .flex_none()
        .px(px(2.))
        .py_1()
        .gap_1()
        .justify_center()
        .rounded_lg()
        .transition_colors()
        .duration(feedback_ms)
        .ease_out()
        .hover(|s| s.bg(SOFT))
        .active(|s| s.bg(QUIET))
        .focus_visible(|s| s.outline(px(2.)).outline_color(FOCUS))
        .on_press(press)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_1()
                .child(provider_icon(source, short_name, 17.))
                .child(
                    text(short_name)
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(MUTED),
                )
                // Reserve the status slot so refreshing never moves a reading or its neighbors.
                .child(
                    view()
                        .flex_grow(1.)
                        .min_w(px(14.))
                        .items_end()
                        .child(when(loading, || {
                            view().test_id("usage-loading").child(link_progress(14.))
                        }))
                        .child(when(error, || icon(ICON_WARNING, 14., RED))),
                )
                .child(when(
                    move || reading.with(Option::is_some) || status() == QuotaStatus::Ready,
                    move || {
                        text(move || match reading.get() {
                            Some(Reading::Percent(pct)) => format!("{pct}%"),
                            Some(Reading::Balance(amount)) => amount,
                            None => "—".into(),
                        })
                        .tabular_nums()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || {
                            reading.with(|value| match value {
                                Some(Reading::Percent(90..)) => RED,
                                Some(Reading::Percent(70..)) => BLUE,
                                _ => INK,
                            })
                        })
                    },
                )),
        )
        .child(view().accessibility_elements_hidden(true).child(dynamic(
            move || match reading.get() {
                Some(Reading::Percent(pct)) => {
                    usage_bar(pct, true, short_name.to_owned()).into_element()
                }
                _ => view().h(px(3.)).rounded_full().bg(QUIET).into_element(),
            },
        )))
}

pub(crate) fn refresh_all(
    busy: impl Fn() -> bool + Copy + 'static,
    pending: Signal<bool>,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    icon_control("usage-refresh-all")
        .accessibility_label(i18n::usage_refresh_all())
        .disabled(move || busy() || pending.get())
        .busy(busy)
        .on_press(press)
        .child(when(busy, || link_progress(20.)).otherwise(|| icon(ICON_RETRY, 20., MUTED)))
}

pub(crate) fn heading(close: impl Fn() + 'static) -> impl IntoElement {
    view()
        .w_full()
        .items_center()
        .gap_2()
        .child(
            view()
                .w_10()
                .h(px(5.))
                .rounded_full()
                .bg(OUTLINE)
                .accessibility_elements_hidden(true),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    text(i18n::usage_title)
                        .role(AccessibilityRole::Header)
                        .flex_1()
                        .text_size(px(19.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(INK),
                )
                .child(
                    icon_control("usage-close")
                        .accessibility_label(tr("Close", "关闭"))
                        .on_press(close)
                        .child(
                            view()
                                .size(px(34.))
                                .rounded_full()
                                .bg(QUIET)
                                .items_center()
                                .justify_center()
                                .child(icon(ICON_CLOSE, 18., MUTED)),
                        ),
                ),
        )
}

pub(crate) fn refresh_provider(
    provider: &str,
    status: impl Fn() -> QuotaStatus + Copy + 'static,
    pending: Signal<bool>,
    refresh: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    let loading = move || status() == QuotaStatus::Loading;
    let error = move || status() == QuotaStatus::Error;
    let name = i18n::provider_display_name(provider);
    let retry_id = format!("usage-retry-{provider}");
    let title = move || match status() {
        QuotaStatus::Loading => tr("Refreshing…", "正在刷新…"),
        QuotaStatus::Error => tr("Retry", "重试"),
        QuotaStatus::Ready => tr("Refresh usage", "刷新用量"),
    };
    // One action, including retry. Preserve the detail and icon hit targets for automation.
    button()
        .test_id(&format!("usage-refresh-{provider}"))
        .w_full()
        .min_h(px(52.))
        .rounded(px(14.))
        .items_center()
        .justify_center()
        .transition_colors()
        .duration(feedback_ms)
        .ease_out()
        .bg(move || if loading() { QUIET } else { BLUE_BUTTON })
        .hover(|s| s.opacity(0.92))
        .active(|s| s.opacity(0.82))
        .focus_visible(|s| s.outline(px(2.)).outline_color(FOCUS))
        .disabled(move || loading() || pending.get())
        .busy(loading)
        .accessibility_label(move || Some(format!("{} · {name}", title()).into()))
        .on_press(refresh)
        .child(
            view()
                .test_id(&format!("usage-refresh-detail-{provider}"))
                .w_full()
                .min_h(px(52.))
                .py_2()
                .px_4()
                .flex_row()
                .items_center()
                .justify_center()
                .gap_2()
                .child(
                    when(loading, || link_progress(20.))
                        .otherwise(|| icon(ICON_RETRY, 20., BUTTON_TEXT)),
                )
                .child(
                    when(error, move || {
                        text(title)
                            .test_id(&retry_id)
                            .text_base()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(BUTTON_TEXT)
                    })
                    .otherwise(move || {
                        text(title)
                            .flex_shrink(1.)
                            .text_center()
                            .text_base()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || if loading() { MUTED } else { BUTTON_TEXT })
                    }),
                ),
        )
}
