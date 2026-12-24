//! Inset folder choices and the separate desktop destination.
use super::*;
use probe::app::Workspace;
use sessions::{FOLDER, control};

const FOLDER_OPEN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 17V6a2 2 0 0 1 2-2h5l2 3h8a2 2 0 0 1 2 2v2"/><path d="M2 17.5 5 11h17l-3 7a3 3 0 0 1-2.8 2H4a2 2 0 0 1-2-2.5Z"/></svg>"#;
const MONITOR: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="3" width="20" height="14" rx="2"/><path d="M12 17v4m-4 0h8"/></svg>"#;
const CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m5 12 4.5 4.5L19 7"/></svg>"#;
const GROUP_RADIUS: Points = px(16.);

fn row(id: &str) -> nsh_base::ButtonElement {
    control(id).w_full().px_4().py_3().gap_3().bg(PANEL)
}

fn tile() -> View {
    view()
        .accessibility_elements_hidden(true)
        .flex_none()
        .size_9()
        .rounded_lg()
        .items_center()
        .justify_center()
}

fn folder(
    item: ReadSignal<Workspace>,
    at: Position,
    current: Signal<u64>,
    pending: Signal<bool>,
    select: impl Fn(u64) + 'static,
) -> impl IntoElement {
    let id = item.with_untracked(|item| item.id);
    let active = move || current.get() == id;
    let name = move || item.with(|item| item.name.clone());
    row(&format!("workspace-{id}"))
        .style_when(move || at.is_first(), |s| s.rounded_t(GROUP_RADIUS))
        .style_when(move || at.is_last(), |s| s.rounded_b(GROUP_RADIUS))
        .selected(active)
        .disabled(pending)
        .accessibility_label(move || Some(name().into()))
        .accessibility_hint(move || (!active()).then(|| i18n::switch_workstation().into()))
        .on_press(move || select(id))
        .child(
            tile()
                .bg(move || if active() { BLUE } else { BLUE.opacity(0.10) })
                .child(
                    when(active, || icon(FOLDER_OPEN, 20., PAPER))
                        .otherwise(|| icon(FOLDER, 20., BLUE)),
                ),
        )
        .child(
            view()
                .flex_1()
                .min_w_0()
                .child(
                    text(name)
                        .number_of_lines(2)
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .style_when(active, |s| s.font_weight(FontWeight::SEMIBOLD))
                        .text_color(INK),
                )
                .child(when(active, || {
                    text(i18n::current_workstation).text_sm().text_color(BLUE)
                })),
        )
        .child(
            view()
                .accessibility_elements_hidden(true)
                .flex_none()
                .size_5()
                .child(when(active, || icon(CHECK, 20., BLUE))),
        )
}

pub(crate) fn desktops(open: impl Fn() + 'static) -> impl IntoElement {
    row("chat-devices")
        .rounded(GROUP_RADIUS)
        .accessibility_label(i18n::my_desktops())
        .accessibility_hint(i18n::switch_desktop())
        .on_press(open)
        .child(
            tile()
                .bg(MUTED.opacity(0.10))
                .child(icon(MONITOR, 20., MUTED)),
        )
        .child(
            view()
                .flex_1()
                .min_w_0()
                .child(
                    text(i18n::my_desktops)
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(INK),
                )
                .child(text(i18n::switch_desktop).text_sm().text_color(MUTED)),
        )
        .child(
            view()
                .accessibility_elements_hidden(true)
                .flex_none()
                .size_5()
                .app_class(Some("rtl:rotate-180".into()))
                .child(icon(ICON_CHEVRON_RIGHT, 20., MUTED)),
        )
}

pub(crate) fn picker(
    folders: Signal<Vec<Workspace>>,
    current: Signal<u64>,
    pending: Signal<bool>,
    error: Signal<String>,
    select: impl Fn(u64) + Copy + 'static,
    desktop_link: impl IntoElement,
) -> impl IntoElement {
    let choices = list(
        move || folders.with(Vec::len),
        move |at| {
            // Test IDs are static. Keep each button bound to its folder as cells recycle.
            each(
                move || {
                    folders.with(|items| {
                        items
                            .get(at.index())
                            .into_iter()
                            .cloned()
                            .collect::<Vec<_>>()
                    })
                },
                |item: &Workspace| item.id,
                move |item, _| folder(item, at, current, pending, select),
            )
        },
    )
    .test_id("chat-folders")
    .key_at(move |i| folders.with(|items| items.get(i).map(|item| item.id)))
    .estimated_item_size(px(60.))
    .content_padding(px(16.))
    .separator(|| {
        // Inset to the label: row padding, icon slot and gap.
        view().bg(PANEL).child(
            view()
                .ms_16()
                .me_4()
                .h(|| px(1. / pixel_ratio().max(1.)))
                .bg(MUTED.opacity(0.25)),
        )
    })
    .empty(when(
        move || error.with(String::is_empty),
        move || {
            text(move || {
                if pending.get() {
                    i18n::loading_workstations()
                } else {
                    i18n::empty_folders()
                }
            })
            .p_4()
            .text_sm()
            .text_color(MUTED)
        },
    ))
    .footer(
        view()
            .pb_safe_area()
            .child(when(
                move || !error.with(String::is_empty),
                move || {
                    text(move || error.get())
                        .test_id("chat-error")
                        .p_4()
                        .text_sm()
                        .text_color(RED)
                },
            ))
            .child(view().pt_4().child(desktop_link)),
    )
    .flex_1()
    .w_full()
    .max_w(px(620.));
    view()
        .flex_1()
        .w_full()
        .items_center()
        .pl_safe_area()
        .pr_safe_area()
        .bg(PAPER)
        .child(choices)
}
