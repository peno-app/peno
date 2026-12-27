//! The desktop switcher and flat workspace disclosures on Home.
use super::*;
use nsh_base::collapsible;

pub(crate) fn desktops(open: impl Fn() + 'static) -> impl IntoElement {
    row_control("chat-devices")
        .min_w_12()
        .max_w(relative(1.))
        .rounded_xl()
        .accessibility_label(i18n::my_desktops())
        .accessibility_hint(i18n::switch_desktop())
        .on_press(open)
        .child(directory_title())
}

pub(crate) fn directory_title() -> impl IntoElement {
    text(|| tr("Sessions", "会话"))
        .test_id("sessions-heading")
        .role(AccessibilityRole::Header)
        .min_w_0()
        .flex_shrink(1.)
        .truncate()
        .text_size(px(28.))
        .max_font_size_multiplier(1.3)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(INK)
}

pub(crate) fn desktop_switcher(
    name: impl Fn() -> String + Copy + 'static,
    connection: impl Fn() -> String + Copy + 'static,
    open: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id("chat-online-status")
        .w_full()
        .min_h(px(82.))
        .ps(px(18.))
        .pe_5()
        .py_4()
        .rounded(px(20.))
        .bg(HERO_DARK)
        .flex_row()
        .items_center()
        .gap(px(17.))
        .accessibility_label(move || Some(format!("{} · {}", name(), connection()).into()))
        .accessibility_hint(i18n::switch_desktop())
        .transition_opacity()
        .duration(feedback_ms)
        .ease_out()
        .hover(|s| s.opacity(0.95))
        .active(|s| s.opacity(0.85))
        .focus_visible(|s| s.outline(px(2.)).outline_color(FOCUS))
        .on_press(open)
        .child(icon(ICON_MONITOR, 26., IVORY))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(
                    text(name)
                        .truncate()
                        .style_when(|| font_scale() > 1.3, |s| s.number_of_lines(2))
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(IVORY),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(9.))
                        .child(
                            view()
                                .accessibility_elements_hidden(true)
                                .flex_none()
                                .size(px(8.))
                                .rounded_full()
                                .bg(BRAND_ORANGE),
                        )
                        .child(
                            text(connection)
                                .flex_1()
                                .min_w_0()
                                .text_size(px(13.))
                                .text_color(FOG)
                                .font_weight(FontWeight::MEDIUM),
                        ),
                ),
        )
        .child(
            view()
                .rotate(deg(90.))
                .child(icon(ICON_CHEVRON_RIGHT, 19., IVORY)),
        )
}

#[derive(Clone, PartialEq)]
pub(crate) struct Group {
    pub id: u64,
    pub name: String,
    pub count: usize,
    pub truncated: bool,
}

pub(crate) fn workspace(
    group: ReadSignal<Group>,
    selected: Memo<bool>,
    expanded: Memo<bool>,
    toggle: impl Fn() + 'static,
    sessions: impl IntoElement,
) -> impl IntoElement {
    let name = move || group.with(|g| g.name.clone());
    let detail = move || group.with(|g| i18n::session_count(g.count, g.truncated));
    let stacked = move || font_scale() > 1.3 || group.with(|g| g.truncated);
    let trigger = row_control(&format!("workspace-{}", group.with_untracked(|g| g.id)))
        .w_full()
        .px_1()
        .py_3()
        .min_h(move || px(if expanded.get() { 56. } else { 70. }))
        .gap_3()
        .selected(selected)
        .expanded(move || Some(expanded.get()))
        .accessibility_label(move || Some(i18n::workspace_label(&name(), Some(&detail())).into()))
        .accessibility_hint(move || Some(i18n::workspace_disclosure(expanded.get()).into()))
        .on_press(toggle)
        .child(
            when(expanded, || icon(ICON_FOLDER_OPEN, 20., MUTED))
                .otherwise(|| icon(ICON_FOLDER, 20., MUTED)),
        )
        .child(
            view()
                .flex_1()
                .min_w_0()
                .flex_row()
                .items_center()
                .gap_2()
                .style_when(stacked, |s| s.flex_col().items_start().gap_1())
                .child(
                    text(name)
                        .min_w_0()
                        .truncate()
                        .style_when(move || !stacked(), |s| s.flex_1())
                        .style_when(stacked, |s| s.w_full().number_of_lines(2))
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(INK),
                )
                .child(
                    text(move || {
                        group.with(|g| {
                            if font_scale() > 1.3 || g.truncated {
                                i18n::session_count(g.count, g.truncated)
                            } else {
                                g.count.to_string()
                            }
                        })
                    })
                    .test_id("workspace-count")
                    .flex_none()
                    .tabular_nums()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(MUTED),
                ),
        )
        .child(
            view()
                .accessibility_elements_hidden(true)
                .flex_none()
                .app_class(Some("rtl:-scale-x-100".into()))
                .child(
                    view()
                        .transition_transform()
                        .duration(|| if reduce_motion() { 0. } else { CHEVRON_MS })
                        .ease_out()
                        .rotate(move || deg(if expanded.get() { 90. } else { 0. }))
                        .child(icon(ICON_CHEVRON_RIGHT, 18., MUTED)),
                ),
        );

    // A height-clipped reveal would hide the nested list from its parent viewport.
    collapsible()
        .w_full()
        .open(expanded)
        .reveal(false)
        .child(trigger)
        .child(when(
            move || !expanded.get(),
            || sessions::hairline().mx_1(),
        ))
        .content(sessions)
}
