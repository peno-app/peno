//! Selectable miniature workspaces: both palettes are visible in either appearance.

use super::*;
use nsh_base::{radio, radio_group};
use nsh_core::element::ImageSrc;

pub(super) fn appearance_tab(store: Store) -> impl IntoElement {
    view()
        .w_full()
        .pt_9()
        .gap(px(14.0))
        .child(section_title("Theme", "主题"))
        .child(section_description(
            "Choose a light or dark workspace, or follow your system appearance.",
            "选择浅色或深色工作区，也可以跟随系统外观。",
        ))
        .child(
            radio_group()
                .axis(Axis::Horizontal)
                .accessibility_label(move || Some(tr("Theme", "主题").into()))
                .mt(px(33.0))
                .w_full()
                .flex_row()
                .gap_4()
                .child(theme_option(
                    store,
                    ThemePreference::System,
                    "System",
                    "跟随系统",
                ))
                .child(theme_option(store, ThemePreference::Light, "Light", "浅色"))
                .child(theme_option(store, ThemePreference::Dark, "Dark", "深色")),
        )
}

fn theme_option(
    store: Store,
    preference: ThemePreference,
    en: &'static str,
    zh: &'static str,
) -> impl IntoElement {
    let selected = move || store.theme_signal().get() == preference;
    radio()
        .test_id(&format!("appearance-{}", preference.as_str()))
        .checked(selected)
        .accessibility_label(move || Some(tr(en, zh).into()))
        .on_change(move |checked: &bool| {
            if *checked {
                store.set_theme(preference);
            }
        })
        .flex_1()
        .min_w_0()
        .min_h(px(156.0))
        .p(px(11.0))
        .rounded(px(15.0))
        .border_curve(BorderCurve::Continuous)
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().input)
        .hover(|s| {
            s.bg(palette::surface_subtle)
                .border_color(move || theme().ring)
        })
        .active(|s| s.bg(move || theme().muted))
        .checked_style(|s| {
            s.border_color(move || theme().ring)
                .outline(px(1.0))
                .outline_color(move || theme().ring)
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .transition_colors()
        .duration(move || if reduce_motion() { 0.0_f32 } else { 180.0_f32 })
        .child(
            svg(move || preview(preference))
                .accessibility_elements_hidden(true)
                .w_full()
                .h(px(102.0)),
        )
        .child(
            view()
                .mt(px(10.0))
                .px_1()
                .flex_row()
                .items_center()
                .child(
                    text(move || tr(en, zh))
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .line_height(px(20.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().foreground),
                )
                .child(
                    view()
                        .text_color(palette::accent_ink)
                        .opacity(move || if selected() { 1.0_f32 } else { 0.0_f32 })
                        .transition_opacity()
                        .duration(feedback_ms)
                        .child(control_icon(CHECK_ICON, 16.0)),
                ),
        )
}

// One vector drawing per option scales the full workspace together, rather than
// resizing the rail, directory and conversation independently at narrow widths.
fn preview(preference: ThemePreference) -> ImageSrc {
    let coal = palette::rail_bg().light;
    let ivory = palette::rail_foreground().light;
    let rail = palette::token_color("rail-surface", theme().muted).dark;
    let mist = theme().muted.light;
    let paper = if preference == ThemePreference::Dark {
        coal
    } else {
        ivory
    };
    let split = if preference == ThemePreference::System {
        coal
    } else {
        paper
    };
    let directory = if preference == ThemePreference::Dark {
        rail
    } else {
        mist
    };
    let composer = if preference == ThemePreference::Light {
        mist
    } else {
        theme().muted.dark
    };
    let neutral = palette::token_color("switch-off", theme().input)
        .light
        .to_hex();
    let bubble = palette::nav_selected_bg().light.to_hex();
    let accent = palette::brand_accent().light.to_hex();
    ImageSrc::svg_markup(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 164 102">
        <rect width="164" height="102" rx="9" fill="{}"/>
        <rect x="23" width="141" height="102" rx="8" fill="{}"/>
        <rect x="95" width="69" height="102" rx="8" fill="{}"/>
        <rect x="29" y="8" width="37" height="86" rx="4" fill="{}"/>
        <rect x="34" y="15" width="26" height="5" rx="2.5" fill="{accent}"/>
        <path d="M35.5 29.5h16m-16 10h22m-22 10h16m-16 10h22M75.5 40.5h51m-51 8h68m-68 8h51" stroke="{neutral}" stroke-width="3" stroke-linecap="round"/>
        <rect x="106" y="15" width="45" height="12" rx="5" fill="{bubble}"/>
        <rect x="74" y="71" width="77" height="21" rx="6" fill="{}"/>
        <circle cx="141" cy="81" r="5" fill="{accent}"/>
    </svg>"#,
        coal.to_hex(),
        paper.to_hex(),
        split.to_hex(),
        directory.to_hex(),
        composer.to_hex()
    ))
}
