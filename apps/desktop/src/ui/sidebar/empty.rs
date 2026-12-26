//! Sidebar empty states and animated header indicators.

use super::icons::{COLLAPSE_ALL_ICON, FOLDER_ICON, SEARCH_ICON, icon, icon_sized};

use nsh_core::prelude::*;

use crate::i18n::tr;
use crate::ui::controls::{Button, ControlSize};

pub(super) fn sidebar_search_empty(query: Signal<String>) -> impl IntoElement {
    view()
        .test_id("sidebar-search-empty")
        .px(px(16.0))
        .py(px(24.0))
        .flex_col()
        .items_center()
        .gap(px(8.0))
        .child(
            view()
                .w(px(36.0))
                .h(px(36.0))
                .rounded(px(10.0))
                .bg(move || super::super::theme::rail_foreground().opacity(0.07))
                .items_center()
                .justify_center()
                .text_color(move || super::super::theme::rail_muted())
                .child(icon(SEARCH_ICON)),
        )
        .child(
            text(move || tr("No matches", "没有匹配的结果"))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || super::super::theme::rail_foreground()),
        )
        .child(
            text(move || {
                tr(
                    "Try another bot, workspace or session.",
                    "试试其他 Bot、工作区或会话。",
                )
            })
            .text_size(px(12.0))
            .text_color(move || super::super::theme::rail_muted())
            .text_center(),
        )
        .child(
            Button::tr("Clear search", "清除搜索")
                .size(ControlSize::Sm)
                .test_id("sidebar-search-empty-clear")
                .on_press(move || query.set(String::new()))
                .into_element(),
        )
}

pub(super) fn sidebar_hint() -> impl IntoElement {
    view()
        .px(px(16.0))
        .py(px(24.0))
        .flex_col()
        .items_center()
        .gap(px(8.0))
        .child(
            view()
                .w(px(36.0))
                .h(px(36.0))
                .rounded(px(10.0))
                .bg(move || super::super::theme::rail_foreground().opacity(0.07))
                .items_center()
                .justify_center()
                .text_color(move || super::super::theme::rail_muted())
                .child(icon(FOLDER_ICON)),
        )
        .child(
            text(move || tr("No workspaces yet", "暂无工作区"))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || super::super::theme::rail_foreground()),
        )
        .child(
            text(move || {
                tr(
                    "Open a project folder to start a session.",
                    "打开项目文件夹以开始会话。",
                )
            })
            .text_size(px(12.0))
            .text_color(move || super::super::theme::rail_muted())
            .text_center(),
        )
}

/// A chevron that points right while the project folder is collapsed.
pub(super) fn folder_chevron(collapsed: Signal<bool>) -> impl IntoElement {
    let angle = animated_value(0.0);
    effect(move || {
        let target = if collapsed.get() { -90.0 } else { 0.0 };
        if reduce_motion() {
            angle.set(target);
        } else {
            let _ = angle.timing(target, 140.0, Easing::EaseOut);
        }
    });
    const CHEVRON_DOWN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;
    view()
        .w(px(12.0))
        .h(px(12.0))
        .flex_none()
        .items_center()
        .justify_center()
        .text_color(move || super::super::theme::rail_muted())
        .bind_rotate(&angle)
        .child(icon_sized(CHEVRON_DOWN, 12.0))
}

/// The header's collapse-all button icon (chevrons pointing inward);
/// rotated 180° it becomes the expand-all icon (chevrons pointing outward),
/// following whether any workspace is expanded.
pub(super) fn collapse_all_icon(any_expanded: Memo<bool>) -> impl IntoElement {
    let angle = animated_value(if any_expanded.get_untracked() {
        0.0
    } else {
        180.0
    });
    effect(move || {
        let target = if any_expanded.get() { 0.0 } else { 180.0 };
        if reduce_motion() {
            angle.set(target);
        } else {
            let _ = angle.timing(target, 140.0, Easing::EaseOut);
        }
    });
    view()
        .w(px(16.0))
        .h(px(16.0))
        .items_center()
        .justify_center()
        .text_color(move || super::super::theme::rail_muted())
        .bind_rotate(&angle)
        .child(icon_sized(COLLAPSE_ALL_ICON, 16.0))
}
