//! Fixed destination rail. Only the directory beside it resizes or folds.

use super::Directory;
use super::icons::{SETTINGS_ICON, icon_sized, icon_tooltip};
use crate::i18n::tr;
use crate::state::{SettingsTab, Store};
use crate::ui::controls::feedback_ms;
use crate::ui::theme::{brand_accent, rail_bg, rail_foreground, rail_muted, token_color};
use nsh_base::{button, tooltip};
use nsh_core::element::desktop::title_bar;
use nsh_core::prelude::*;

pub(super) const WIDTH: f32 = 76.0;
const SESSIONS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round"><path d="M4 18V6a3 3 0 0 1 3-3h11a3 3 0 0 1 3 3v9a3 3 0 0 1-3 3H9l-5 3zM8 8h9m-9 5h5"/></svg>"#;
const SCHEDULE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 8a9 9 0 1 1 0 8M4 3v5h5m3-1v5l3 2"/></svg>"#;
const REMOTE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><rect x="5" y="2" width="14" height="20" rx="3"/><path d="M11 18h2"/></svg>"#;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Destination {
    Main(Directory),
    Remote,
    Settings,
}

fn active_destination(store: Store, directory: Memo<Directory>) -> Destination {
    if store.settings_open_signal().get() {
        if store.settings_tab_signal().get() == SettingsTab::MobileTest {
            Destination::Remote
        } else {
            Destination::Settings
        }
    } else {
        Destination::Main(directory.get())
    }
}

pub(super) fn navigation(
    store: Store,
    folded: Signal<bool>,
    directory: Memo<Directory>,
) -> impl IntoElement {
    use Destination::Main;
    use Directory::{Bots, Schedule, Sessions, Usage};
    let current = computed(move || active_destination(store, directory));
    let item = move |target: Destination| {
        let (id, en, zh, icon) = match target {
            Main(Sessions) => ("sessions-open", "Sessions", "会话", SESSIONS),
            Main(Schedule) => ("automations-open", "Schedule", "定时任务", SCHEDULE),
            Main(Bots) => ("bots-open", "Bots", "Bot", crate::ui::BOT_ICON),
            Main(Usage) => ("usage-open", "Usage", "用量", super::USAGE_ICON),
            Destination::Remote => ("remote-open", "Remote", "远程连接", REMOTE),
            Destination::Settings => ("settings-open", "Settings", "设置", SETTINGS_ICON),
        };
        let label = move || match target {
            Main(Sessions) if folded.get() => tr("Show sessions", "显示会话列表"),
            Main(Bots) if folded.get() => tr("Show bots", "显示 Bot 列表"),
            Main(Schedule) if folded.get() => tr("Show automations", "显示定时任务列表"),
            Main(Usage) if folded.get() => tr("Show usage", "显示用量列表"),
            Main(page) => page.title(),
            Destination::Remote => tr("Remote connection", "远程连接"),
            _ => tr(en, zh),
        };
        let selected = move || current.get() == target;
        let surface = move || token_color("rail-surface", rail_foreground().opacity(0.12));
        button()
            .test_id(id)
            .accessibility_label(move || Some(SharedString::from(label())))
            .tooltip(tooltip().child(icon_tooltip(label)))
            .selected(selected)
            .group()
            .flex_none()
            .w(px(68.0))
            .min_h(px(68.0))
            .rounded(px(12.0))
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .text_color(move || {
                if selected() {
                    rail_foreground()
                } else {
                    rail_muted()
                }
            })
            .focus_visible(|s| s.outline(px(2.0)).outline_color(brand_accent))
            .on_press(move || match target {
                Main(page) => {
                    let hidden = folded.get_untracked();
                    folded.set(false);
                    match page {
                        Sessions => store.open_sessions(),
                        Schedule => store.open_automations(),
                        Bots => store.open_bots(),
                        Usage if hidden => store.open_usage(),
                        Usage => store.toggle_usage(),
                    }
                }
                Destination::Remote => store.open_settings_at(SettingsTab::MobileTest),
                Destination::Settings => store.toggle_settings(),
            })
            .child(
                view()
                    .relative()
                    .w(px(52.0))
                    .h(px(44.0))
                    .rounded(px(13.0))
                    .border_curve(BorderCurve::Continuous)
                    .items_center()
                    .justify_center()
                    .bg(move || {
                        if selected() {
                            surface()
                        } else {
                            AdaptiveColor::TRANSPARENT
                        }
                    })
                    .group_hover(move |s| {
                        s.bg(move || {
                            if selected() {
                                surface()
                            } else {
                                rail_foreground().opacity(0.07)
                            }
                        })
                    })
                    .group_active(|s| s.bg(move || rail_foreground().opacity(0.18)))
                    .transition_colors()
                    .duration(feedback_ms)
                    .child(icon_sized(icon, 22.0))
                    .child(when(selected, || {
                        view()
                            .absolute()
                            .top(px(6.0))
                            .right(px(8.0))
                            .size(px(7.0))
                            .rounded_full()
                            .bg(brand_accent)
                    })),
            )
            .child(
                text(move || tr(en, zh))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM),
            )
    };
    view()
        .test_id("navigation-rail")
        .flex_none()
        .w(px(WIDTH))
        .h_full()
        .bg(rail_bg)
        .flex_col()
        .items_center()
        .pb_3()
        .gap_1()
        .child(
            view()
                .w_full()
                .flex_none()
                .h(move || px(title_bar().top.0.max(48.0)))
                .window_drag(true),
        )
        .child(
            button()
                .test_id("rail-open-folder")
                .accessibility_label(|| Some(tr("Open project folder…", "打开项目文件夹…").into()))
                .tooltip(tooltip().child(icon_tooltip(|| tr("Open folder…", "打开文件夹…"))))
                .w(px(60.0))
                .h(px(56.0))
                .flex_none()
                .mb(move || px(if window().height.0 < 600.0 { 0.0 } else { 20.0 }))
                .rounded_xl()
                .items_center()
                .justify_center()
                .transition_colors()
                .duration(feedback_ms)
                .hover(|s| s.bg(move || rail_foreground().opacity(0.07)))
                .active(|s| s.bg(move || rail_foreground().opacity(0.18)))
                .focus_visible(|s| s.outline(px(2.0)).outline_color(brand_accent))
                .on_press(move || store.open_folder_dialog())
                .child(image(asset!("logo.png")).size(px(52.0)).accessible(false)),
        )
        .child(item(Main(Sessions)))
        .child(item(Main(Schedule)))
        .child(item(Main(Bots)))
        .child(item(Main(Usage)))
        .child(view().flex_1())
        .child(item(Destination::Remote))
        .child(item(Destination::Settings))
}
