//! Workspace disclosures share the session list's leading and trailing edges.
use super::*;
use nsh_base::collapsible;
use probe::app::Workspace;
use sessions::{FOLDER, control};

const FOLDER_OPEN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 17V6a2 2 0 0 1 2-2h5l2 3h8a2 2 0 0 1 2 2v2"/><path d="M2 17.5 5 11h17l-3 7a3 3 0 0 1-2.8 2H4a2 2 0 0 1-2-2.5Z"/></svg>"#;
const MONITOR: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="3" width="20" height="14" rx="2"/><path d="M12 17v4m-4 0h8"/></svg>"#;

pub(crate) fn desktops(open: impl Fn() + 'static) -> impl IntoElement {
    control("chat-devices")
        .w_12()
        .justify_center()
        .rounded_full()
        .accessibility_label(i18n::my_desktops())
        .accessibility_hint(i18n::switch_desktop())
        .on_press(open)
        .child(icon(MONITOR, 22., BLUE))
}

#[derive(Clone, Copy)]
pub(crate) struct Group {
    pub selected: Memo<bool>,
    pub expanded: Memo<bool>,
    pub detail: Memo<Option<String>>,
    pub pending: Signal<bool>,
}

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
        pending,
    } = group;
    let name = move || item.with(|item| item.name.clone());
    let trigger = control(&format!("workspace-{}", item.with_untracked(|w| w.id)))
        .w_full()
        .px_5()
        .py_2()
        .gap_2()
        .bg(PAPER)
        .selected(selected)
        .expanded(move || Some(expanded.get()))
        .disabled(pending)
        .disabled_style(|s| s.opacity(0.7))
        .accessibility_label(move || {
            Some(i18n::workspace_label(&name(), detail.get().as_deref()).into())
        })
        .accessibility_hint(move || (!selected.get()).then(|| i18n::switch_workspace().into()))
        .on_press(toggle)
        .child(
            view()
                .accessibility_elements_hidden(true)
                .flex_none()
                .size_4()
                .child(
                    when(selected, || icon(FOLDER_OPEN, 16., BLUE))
                        .otherwise(|| icon(FOLDER, 16., MUTED)),
                ),
        )
        .child(
            view()
                .flex_1()
                .min_w_0()
                .flex_row()
                .items_center()
                .gap_2()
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
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(INK),
                )
                .child(when(
                    move || detail.with(Option::is_some),
                    move || {
                        text(move || detail.get().unwrap_or_default())
                            .flex_none()
                            .tabular_nums()
                            .text_sm()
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
    collapsible()
        .w_full()
        .open(expanded)
        .reveal(true)
        .child(trigger)
        .content(sessions)
}
