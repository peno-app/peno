//! Workspace cards with a folder header and grouped session rows.
use super::*;
use nsh_base::collapsible;
use probe::app::Workspace;
use sessions::control;

pub(crate) fn desktops(open: impl Fn() + 'static) -> impl IntoElement {
    control("chat-devices")
        .w_12()
        .justify_center()
        .rounded_full()
        .accessibility_label(i18n::my_desktops())
        .accessibility_hint(i18n::switch_desktop())
        .on_press(open)
        .child(icon(crate::ui::ICON_MONITOR, 22., BLUE))
}

#[derive(Clone, Copy)]
pub(crate) struct Group {
    pub selected: Memo<bool>,
    pub expanded: Memo<bool>,
    pub detail: Memo<Option<String>>,
}

/// Full rounded card: folder header on top, session list directly below when expanded.
/// Uses `Collapsible` without the clipped reveal wrapper so nested parent-viewport
/// lists compute their outer offset cleanly and keyboard/tab order stays native.
pub(crate) fn workspace(
    item: ReadSignal<Workspace>,
    group: Group,
    toggle: impl Fn() + 'static,
    sessions: impl IntoElement,
) -> impl IntoElement {
    let Group {
        selected,
        expanded,
        detail,
    } = group;
    let name = move || item.with(|item| item.name.clone());
    let trigger = control(&format!("workspace-{}", item.with_untracked(|w| w.id)))
        .w_full()
        .px(px(14.))
        .py(px(11.))
        .min_h(px(54.))
        .gap(px(11.))
        .bg(PANEL)
        .style_when(
            move || expanded.get(),
            |s| s.rounded_t(px(20.)).rounded_b(px(0.)),
        )
        .style_when(move || !expanded.get(), |s| s.rounded(px(20.)))
        .selected(selected)
        .expanded(move || Some(expanded.get()))
        .accessibility_label(move || {
            Some(i18n::workspace_label(&name(), detail.get().as_deref()).into())
        })
        .accessibility_hint(move || Some(i18n::workspace_disclosure(expanded.get()).into()))
        .on_press(toggle)
        .child(
            view()
                .accessibility_elements_hidden(true)
                .flex_none()
                .size(px(34.))
                .rounded(px(10.))
                .items_center()
                .justify_center()
                .bg(move || {
                    if expanded.get() || selected.get() {
                        BLUE.opacity(0.11)
                    } else {
                        MUTED.opacity(0.10)
                    }
                })
                .child(
                    when(
                        move || expanded.get() || selected.get(),
                        || icon(crate::ui::ICON_FOLDER_OPEN, 18., BLUE),
                    )
                    .otherwise(|| icon(ICON_FOLDER, 18., MUTED)),
                ),
        )
        .child(
            view()
                .flex_1()
                .min_w_0()
                .flex_row()
                .items_center()
                .flex_wrap()
                .gap_x_2()
                .style_when(
                    || font_scale() > 1.3,
                    |s| s.flex_col().items_start().gap_1(),
                )
                .child(
                    text(name)
                        .min_w_0()
                        .flex_shrink(1.)
                        .truncate()
                        .style_when(|| font_scale() > 1.3, |s| s.w_full().number_of_lines(2))
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(INK),
                )
                .child(when(
                    move || detail.with(Option::is_some),
                    move || {
                        text(move || detail.get().unwrap_or_default())
                            .flex_none()
                            .tabular_nums()
                            .text_xs()
                            .text_color(MUTED)
                    },
                )),
        )
        .child(
            view()
                .accessibility_elements_hidden(true)
                .flex_none()
                .app_class(Some("rtl:-scale-x-100".into()))
                .child(
                    view()
                        .transition_transform()
                        .duration(move || if reduce_motion() { 0. } else { CHEVRON_MS })
                        .ease_out()
                        .rotate(move || deg(if expanded.get() { 90. } else { 0. }))
                        .child(icon(ICON_CHEVRON_RIGHT, 16., MUTED)),
                ),
        );

    view()
        .w_full()
        .rounded(px(20.))
        .bg(PANEL)
        .border_1()
        .border_color(MUTED.opacity(0.12))
        .overflow_hidden()
        .child(
            collapsible()
                .w_full()
                .open(expanded)
                .reveal(false)
                .child(trigger)
                .content(
                    view()
                        .w_full()
                        .child(view().h(px(0.5)).bg(MUTED.opacity(0.13)))
                        .child(sessions),
                ),
        )
}
