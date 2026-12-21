//! Settings Appearance tab: theme picker.

use super::*;

pub(super) fn appearance_tab(store: Store) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(24.0))
        .child(section_header(
            "Appearance",
            "外观",
            "Choose how the app looks. System follows your computer's light or dark mode.",
            "选择应用的显示方式。跟随系统会自动匹配电脑的浅色或深色模式。",
        ))
        .child(settings_card(
            view()
                .w_full()
                .flex_col()
                .gap(px(16.0))
                .px(px(20.0))
                .py(px(18.0))
                .child(
                    text(move || tr("Theme", "主题"))
                        .text_size(px(13.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().card_foreground),
                )
                .child(theme_segmented(store)),
        ))
}

fn theme_segmented(store: Store) -> impl IntoElement {
    radio_group()
        .axis(Axis::Horizontal)
        .accessibility_label(move || Some(SharedString::from(tr("Appearance", "外观"))))
        .w_full()
        .flex_row()
        .gap(px(3.0))
        .p(px(4.0))
        .rounded(px(13.0))
        .border_1()
        .border_color(move || theme().border.opacity(0.45))
        .bg(move || theme().muted.opacity(0.55))
        .child(theme_segment(
            store,
            ThemePreference::System,
            "System",
            "跟随系统",
            "appearance-system",
            MONITOR_ICON,
        ))
        .child(theme_segment(
            store,
            ThemePreference::Light,
            "Light",
            "浅色",
            "appearance-light",
            SUN_ICON,
        ))
        .child(theme_segment(
            store,
            ThemePreference::Dark,
            "Dark",
            "深色",
            "appearance-dark",
            MOON_ICON,
        ))
}

fn theme_segment(
    store: Store,
    preference: ThemePreference,
    label_en: &'static str,
    label_zh: &'static str,
    test_id: &'static str,
    icon_markup: &'static str,
) -> impl IntoElement {
    let selected = move || store.theme_signal().get() == preference;
    radio()
        .test_id(test_id)
        .checked(move || store.theme_signal().get() == preference)
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{}: {}",
                tr("Appearance", "外观"),
                tr(label_en, label_zh)
            )))
        })
        .on_change(move |checked: &bool| {
            if *checked {
                store.set_theme(preference);
            }
        })
        .flex_1()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .py(px(8.0))
        .px(px(10.0))
        .rounded(px(9.0))
        .border_1()
        .border_color(move || {
            if selected() {
                theme().border.opacity(0.7)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .bg(move || {
            if selected() {
                theme().background.opacity(0.92)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.opacity(0.85))
        .transition_colors()
        .active(|s| s.opacity(0.65))
        .cursor_pointer()
        .child(
            view()
                .text_color(move || {
                    if selected() {
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                })
                .child(icon(icon_markup)),
        )
        .child(
            text(move || tr(label_en, label_zh))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if selected() {
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
}
