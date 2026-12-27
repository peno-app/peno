//! Sidebar empty states and animated header indicators.

use super::Directory;
use super::icons::{COLLAPSE_ALL_ICON, SEARCH_ICON, icon_sized};

use nsh_core::prelude::*;

use crate::i18n::tr;
use crate::ui::controls::{Button, ControlSize};

pub(super) fn sidebar_search_empty(
    query: Signal<String>,
    directory: Directory,
) -> impl IntoElement {
    view()
        .test_id("sidebar-search-empty")
        .px(px(16.0))
        .pt_16()
        .pb_8()
        .items_center()
        .gap_4()
        .child(
            view()
                .text_color(move || nsh_base::theme().muted_foreground)
                .child(icon_sized(SEARCH_ICON, 27.0)),
        )
        .child(
            text(move || tr("No matches", "没有匹配的结果"))
                .text_base()
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || nsh_base::theme().sidebar_foreground),
        )
        .child(
            text(move || match directory {
                Directory::Bots => tr(
                    "Try another bot name or summary.",
                    "试试其他 Bot 名称或简介。",
                ),
                Directory::Sessions => tr(
                    "Try another workspace or session.",
                    "试试其他工作区或会话。",
                ),
                Directory::Schedule => tr("Try another automation name.", "试试其他任务名称。"),
                Directory::Usage => tr("Try another provider name.", "试试其他智能体名称。"),
            })
            .text_sm()
            .line_height(px(21.0))
            .text_color(move || nsh_base::theme().muted_foreground)
            .text_center(),
        )
        .child(
            Button::tr("Clear search", "清除搜索")
                .size(ControlSize::Lg)
                .tone(crate::ui::controls::ButtonTone::Outline)
                .test_id("sidebar-search-empty-clear")
                .on_press(move || query.set(String::new()))
                .into_element(),
        )
}

pub(super) fn sidebar_hint(store: super::Store) -> impl IntoElement {
    view()
        .px_5()
        .pt_3()
        .pb_6()
        .gap_4()
        .items_start()
        .child(
            text(|| {
                tr(
                    "Open a folder to see its sessions here.",
                    "打开文件夹，在此查看其中的会话。",
                )
            })
            .text_sm()
            .line_height(px(21.0))
            .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(
            Button::tr("Open folder…", "打开文件夹…")
                .test_id("directory-open-folder")
                .size(ControlSize::Lg)
                .tone(crate::ui::controls::ButtonTone::Outline)
                .on_press(move || store.open_folder_dialog())
                .into_element(),
        )
}

/// A chevron that points right while the project folder is collapsed.
pub(super) fn folder_chevron(collapsed: Memo<bool>) -> impl IntoElement {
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
        .text_color(move || nsh_base::theme().muted_foreground)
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
        .text_color(move || nsh_base::theme().muted_foreground)
        .bind_rotate(&angle)
        .child(icon_sized(COLLAPSE_ALL_ICON, 16.0))
}
