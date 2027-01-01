//! Workspace welcome, folder drop artwork and the empty-session prompt.

use super::*;
use crate::ui::{FOLDER_PLUS_ICON, controls, sidebar, theme as ui_theme};
use nsh_core::element::color;

/// The folder illustration shares the app's adaptive palette. The orbit and paper
/// are SVG artwork, not a screenshot, so they stay sharp at any display scale.
pub(crate) fn folder_artwork() -> String {
    use std::fmt::Write;
    let outline = color(theme().input).to_hex();
    let background = color(theme().background).to_hex();
    let orange = color(ui_theme::brand_accent()).to_hex();
    let ink = color(theme().foreground).to_hex();
    let coal = color(ui_theme::rail_bg()).to_hex();
    let paper = color(ui_theme::rail_foreground()).to_hex();
    let mut dots = String::new();
    for i in -6..=6 {
        for j in -3..=3 {
            if i * i + 3 * j * j < 42 {
                let _ = write!(
                    dots,
                    r#"<circle cx="{}" cy="{}" r="1.15"/>"#,
                    i * 20,
                    j * 20
                );
            }
        }
    }
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 144" width="256" height="144">
<g transform="translate(128 72)" stroke-linecap="round" stroke-linejoin="round">
<g fill="{outline}">{dots}</g>
<path d="M-66 38C-113 32-101-30-38-45S79-45 84-16" stroke="{outline}" fill="none" stroke-width="1.4" stroke-dasharray="3 5"/>
<circle cx="-85" cy="-22" r="5" fill="{orange}" stroke="{background}" stroke-width="1.5"/>
<path d="M-57 26v-51q0-9 9-9h28l11 12h57q9 0 9 9v39Z" stroke="{ink}" stroke-width="2" fill="{coal}"/>
<g transform="rotate(-9)"><rect x="-34" y="-41" width="71" height="71" rx="6" fill="{paper}" stroke="{outline}"/>
<path d="M-5-26l-5 5 5 5M5-26l5 5-5 5M2-29l-4 16" stroke="{coal}" fill="none" stroke-width="1.8"/></g>
<path d="M-56 34l-6-36q-1-7 6-7H56q7 0 6 7l-6 36q-1 8-10 8h-92q-9 0-10-8Z" stroke="{orange}" stroke-width="1.5" fill="{orange}"/>
<path d="M0 9v14M-7 16H7" stroke="{coal}" stroke-width="2.5"/>
<circle cx="77" cy="-37" r="9" fill="{orange}" stroke="{background}" stroke-width="3"/>
</g></svg>"#
    )
}

pub(in crate::ui) fn folder_illustration() -> impl IntoElement {
    svg(move || ImageSrc::svg_markup(&folder_artwork()))
        .w(px(332.0))
        .max_w(relative(1.0))
        .aspect_ratio(256.0 / 144.0)
        .accessible(false)
}

pub(in crate::ui) fn empty_state(store: Store) -> impl IntoElement {
    view()
        .test_id("workspace-welcome")
        .flex_1()
        .w_full()
        .items_center()
        .justify_center()
        .px_8()
        .pb_8()
        .child(
            view()
                .absolute()
                .left_0()
                .right_0()
                .top_0()
                .h(px(66.0))
                .window_drag(true),
        )
        .child(folder_illustration())
        .child(
            text(move || tr("Open a workspace", "打开工作区"))
                .mt_6()
                .role(AccessibilityRole::Header)
                .accessibility_level(1)
                .text_size(px(32.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(
            text(move || {
                tr(
                    "Choose a project folder to start a session with a local agent.",
                    "选择项目文件夹，与本地智能体开始会话。",
                )
            })
            .mt_4()
            .text_base()
            .text_color(move || theme().muted_foreground)
            .text_center(),
        )
        .child(
            view()
                .mt_8()
                .flex_row()
                .items_center()
                .gap_3()
                .child(
                    button()
                        .test_id("welcome-open-folder")
                        .accessibility_label(move || {
                            Some(tr("Open a workspace folder", "打开工作区文件夹").into())
                        })
                        .min_h(px(48.0))
                        .px_6()
                        .rounded_xl()
                        .flex_row()
                        .gap_2()
                        .items_center()
                        .justify_center()
                        .bg(move || theme().primary)
                        .text_color(move || theme().primary_foreground)
                        .transition_colors()
                        .duration(move || if reduce_motion() { 0.0_f32 } else { 120.0_f32 })
                        .hover(|s| s.bg(move || theme().primary.opacity(0.9)))
                        .active(|s| s.opacity(0.75))
                        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                        .on_press(move || store.open_folder_dialog())
                        .child(controls::control_icon(FOLDER_PLUS_ICON, 18.0))
                        .child(
                            text(move || tr("Open folder…", "打开文件夹…"))
                                .text_base()
                                .font_weight(FontWeight::MEDIUM),
                        ),
                )
                .child(when(
                    move || {
                        store
                            .workspaces_signal()
                            .with(|list| list.iter().any(|w| w.bot_owner.is_none()))
                    },
                    move || {
                        Button::tr("New Session", "新建会话")
                            .size(ControlSize::Lg)
                            .tone(ButtonTone::Outline)
                            .on_press(move || store.new_session())
                            .into_element()
                    },
                )),
        )
        .child(
            text(move || {
                tr(
                    "Or drop a folder anywhere in this window.",
                    "也可以将文件夹拖到窗口中的任意位置。",
                )
            })
            .mt_8()
            .text_sm()
            .text_center()
            .text_color(move || theme().muted_foreground),
        )
}

pub(in crate::ui) fn restoring_history() -> impl IntoElement {
    let spin = motion();
    effect(move || {
        if reduce_motion() {
            spin.reset();
        } else {
            spin.play(MotionPreset::Spin);
        }
    });
    view()
        .test_id("history-loading")
        .flex_1()
        .w_full()
        .min_h_0()
        .items_center()
        .justify_center()
        .gap_4()
        .role(AccessibilityRole::Status)
        .accessibility_live_region(|| nsh_core::LiveRegion::Polite)
        .child(
            view()
                .bind_motion(&spin)
                .accessible(false)
                .text_color(move || theme().foreground)
                .child(controls::control_icon(ui_theme::signal_icon(), 32.0)),
        )
        .child(
            text(|| tr("Loading conversation…", "正在加载会话…"))
                .text_base()
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().muted_foreground),
        )
        .child(
            view()
                .mt_6()
                .w(relative(0.76))
                .max_w(px(576.0))
                .gap_4()
                .accessibility_elements_hidden(true)
                .children([0.77, 1.0, 0.57].into_iter().map(|width| {
                    view()
                        .w(relative(width))
                        .h(px(10.0))
                        .rounded_full()
                        .bg(move || theme().muted)
                })),
        )
}

pub(in crate::ui) fn draft_intro(store: Store) -> impl IntoElement {
    view()
        .test_id("new-session-intro")
        .w_full()
        .min_h(px(0.0))
        .flex_shrink(1.0)
        .overflow_hidden()
        .items_center()
        .justify_end()
        .pb_8()
        .child(
            image(asset!("logo.png"))
                .size(px(68.0))
                .rounded_2xl()
                .mb_6()
                .accessible(false),
        )
        .child(
            text(move || tr("What should we work on?", "今天想做什么？"))
                .role(AccessibilityRole::Header)
                .accessibility_level(1)
                .text_size(px(30.0))
                .text_center()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(
            text(move || {
                let Some(workspace) = store.active_workspace() else {
                    return String::new();
                };
                let name = sidebar::workspace_display_name(&workspace);
                match workspace.git.get() {
                    Some(checkout) => format!("{name}   /   {}", checkout.label()),
                    None => name,
                }
            })
            .mt_3()
            .max_w(relative(1.0))
            .truncate()
            .font_family("monospace")
            .text_sm()
            .text_color(move || theme().muted_foreground),
        )
}
