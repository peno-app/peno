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
    settings_segmented(
        "Appearance",
        "外观",
        move || store.theme_signal().get(),
        move |preference| store.set_theme(preference),
        vec![
            SegmentedOption {
                value: ThemePreference::System,
                test_id: "appearance-system",
                label_en: "System",
                label_zh: "跟随系统",
                icon: Some(MONITOR_ICON),
            },
            SegmentedOption {
                value: ThemePreference::Light,
                test_id: "appearance-light",
                label_en: "Light",
                label_zh: "浅色",
                icon: Some(SUN_ICON),
            },
            SegmentedOption {
                value: ThemePreference::Dark,
                test_id: "appearance-dark",
                label_en: "Dark",
                label_zh: "深色",
                icon: Some(MOON_ICON),
            },
        ],
    )
}
