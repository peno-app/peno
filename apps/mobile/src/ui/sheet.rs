//! Shared sheet surface, headers and list rows used by every mobile sheet.
use super::*;
use nsh_base::{ButtonElement, SheetElement, sheet};
#[cfg(test)]
use nsh_base::{MenuItemElement, menu_item, menu_separator};

pub(crate) const BACKDROP_OPACITY: f32 = 0.46;
const RADIUS: f32 = 26.;

pub(crate) fn grabber() -> impl IntoElement {
    view()
        .w_full()
        .items_center()
        .py(px(10.))
        .accessibility_elements_hidden(true)
        .child(view().w_10().h(px(5.)).rounded_full().bg(OUTLINE))
}

/// The common NSH sheet surface: rounded top, paper background, safe-area padding.
pub(crate) fn surface() -> SheetElement {
    sheet()
        .close_on_swipe(true)
        .backdrop_style(|s| s.bg(VIEWER.opacity(BACKDROP_OPACITY)))
}

/// The style of a menu/context sheet panel.
#[cfg(test)]
macro_rules! panel_style {
    ($s:ident) => {
        $s.rounded_t(px(26.))
            .bg(PAPER)
            .pl_safe_area_plus(px(18.))
            .pr_safe_area_plus(px(18.))
            .pt(px(8.))
            .pb_safe_area_plus(px(12.))
    };
}
#[cfg(test)]
pub(crate) use panel_style;

/// A sheet body with the shared grabber and insets.
pub(crate) fn body() -> nsh_core::element::View {
    view()
        .w_full()
        .rounded_t(px(RADIUS))
        .bg(PAPER)
        .pl_safe_area_plus(px(18.))
        .pr_safe_area_plus(px(18.))
        .pt(px(4.))
        .pb_safe_area_plus(px(12.))
        .child(grabber())
}

pub(crate) fn title(label: impl Fn() -> String + 'static) -> impl IntoElement {
    text(label)
        .role(AccessibilityRole::Header)
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(px(19.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(INK)
}

#[cfg(test)]
pub(crate) fn close_button(id: &str, close: impl Fn() + 'static) -> impl IntoElement {
    icon_control(id)
        .accessibility_label(tr("Close", "关闭"))
        .on_press(close)
        .child(
            view()
                .size(px(34.))
                .rounded_full()
                .bg(QUIET)
                .items_center()
                .justify_center()
                .child(icon(ICON_CLOSE, 17., MUTED)),
        )
}

pub(crate) fn done_button(
    id: &str,
    disabled: impl Fn() -> bool + 'static,
    press: impl Fn() + 'static,
) -> ButtonElement {
    row_control(id)
        .min_w_12()
        .px_2()
        .justify_center()
        .rounded_xl()
        .disabled(disabled)
        .accessibility_label(tr("Done", "完成"))
        .on_press(press)
        .child(
            text(|| tr("Done", "完成"))
                .text_base()
                .font_weight(FontWeight::MEDIUM)
                .text_color(BLUE),
        )
}

#[cfg(test)]
pub(crate) fn heading(
    label: &'static str,
    close_id: &str,
    close: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .w_full()
        .min_h(px(48.))
        .flex_row()
        .items_center()
        .gap_2()
        .pl(px(2.))
        .pb_3()
        .child(title(move || label.to_owned()))
        .child(close_button(close_id, close))
}

pub(crate) fn heading_done(
    label: &'static str,
    done_id: &str,
    disabled: impl Fn() -> bool + 'static,
    done: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .w_full()
        .min_h(px(48.))
        .flex_row()
        .items_center()
        .gap_2()
        .pl(px(2.))
        .pb_3()
        .child(title(move || label.to_owned()))
        .child(done_button(done_id, disabled, done))
}

/// A list row inside a sheet, shared by attachment, workspace and settings sheets.
pub(crate) fn action_row(
    id: &'static str,
    glyph: &'static str,
    label: impl Fn() -> String + 'static,
    detail: impl Fn() -> String + Copy + 'static,
    chevron: bool,
    disabled: impl Fn() -> bool + 'static,
    press: impl Fn() + 'static,
) -> ButtonElement {
    let detail_visible = move || !detail().is_empty();
    row_control(id)
        .w_full()
        .min_h(px(64.))
        .px_4()
        .py_3()
        .gap_4()
        .rounded(px(14.))
        .disabled(disabled)
        .on_press(press)
        .child(icon(glyph, 20., INK))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    text(label)
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(INK),
                )
                .child(when(detail_visible, move || {
                    text(detail).text_sm().text_color(MUTED)
                })),
        )
        .when(chevron, |v| v.child(icon(ICON_CHEVRON_RIGHT, 17., MUTED)))
}

/// A menu/action-sheet item row, shared by context sheets and menus.
#[cfg(test)]
pub(crate) fn menu_item_row(
    id: &str,
    glyph: &'static str,
    label: impl Fn() -> String + 'static,
    destructive: bool,
    disabled: impl Fn() -> bool + 'static,
    press: impl Fn() + 'static,
) -> MenuItemElement {
    let ink = if destructive { RED } else { INK };
    menu_item()
        .test_id(id)
        .disabled(disabled)
        .destructive(destructive)
        .on_select(press)
        .w_full()
        .min_h(px(64.))
        .flex_row()
        .items_center()
        .gap(px(18.))
        .px_4()
        .rounded(px(14.))
        .transition_colors()
        .duration(feedback_ms)
        .ease_out()
        .hover(|s| s.bg(QUIET))
        .active(|s| s.bg(OUTLINE))
        .focus_visible(|s| s.outline(px(2.)).outline_color(FOCUS))
        .child(icon(glyph, 21., ink))
        .child(
            text(label)
                .flex_1()
                .min_w_0()
                .text_base()
                .font_weight(FontWeight::MEDIUM)
                .text_color(ink),
        )
}

#[cfg(test)]
pub(crate) fn menu_separator_row() -> impl IntoElement {
    menu_separator().w_full().h(px(1.)).my_1().bg(BORDER)
}
