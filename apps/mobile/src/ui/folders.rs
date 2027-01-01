//! The desktop switcher and flat workspace disclosures on Home.
use super::*;
#[cfg(test)]
use nsh_base::{ContextMenuEvents, MenuPresentation, collapsible, context_menu};

#[cfg(test)]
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

#[cfg(test)]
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

#[cfg(test)]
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
        .child(icon(ICON_CHEVRON_RIGHT, 19., IVORY))
}

pub(crate) const BUILTIN_WORKSPACE_ICONS: &[&str] = &[
    "folder", "terminal", "rocket", "star", "bolt", "book", "cube", "heart",
];

const TERMINAL_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" x2="20" y1="19" y2="19"/></svg>"#;
const ROCKET_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 16.5c-1.5 1.26-2 5-2 5s3.74-.5 5-2c.71-.84.7-2.13-.09-2.91a2.18 2.18 0 0 0-2.91-.09z"/><path d="m12 15-3-3a22 22 0 0 1 2-3.95A12.88 12.88 0 0 1 22 2c0 2.72-.78 7.5-6 11a22.35 22.35 0 0 1-4 2z"/><path d="M9 12H4s.55-3.03 2-4c1.62-1.08 5 0 5 0"/><path d="M12 15v5s3.03-.55 4-2c1.08-1.62 0-5 0-5"/></svg>"#;
const STAR_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/></svg>"#;
const BOLT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 14a1 1 0 0 1-.78-1.63l9.9-10.2a.5.5 0 0 1 .86.46l-1.92 6.02A1 1 0 0 0 13 10h7a1 1 0 0 1 .78 1.63l-9.9 10.2a.5.5 0 0 1-.86-.46l1.92-6.02A1 1 0 0 0 11 14z"/></svg>"#;
const BOOK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H20v20H6.5a2.5 2.5 0 0 1 0-5H20"/></svg>"#;
const CUBE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z"/><path d="m3.3 7 8.7 5 8.7-5"/><path d="M12 22V12"/></svg>"#;
const HEART_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z"/></svg>"#;

pub(crate) fn workspace_icon_markup(id: &str) -> Option<&'static str> {
    match id {
        "folder" => Some(ICON_FOLDER),
        "terminal" => Some(TERMINAL_ICON),
        "rocket" => Some(ROCKET_ICON),
        "star" => Some(STAR_ICON),
        "bolt" => Some(BOLT_ICON),
        "book" => Some(BOOK_ICON),
        "cube" => Some(CUBE_ICON),
        "heart" => Some(HEART_ICON),
        _ => None,
    }
}

pub(crate) fn workspace_icon_label(id: &str) -> (&'static str, &'static str) {
    match id {
        "terminal" => ("Terminal", "终端"),
        "rocket" => ("Rocket", "火箭"),
        "star" => ("Star", "星标"),
        "bolt" => ("Bolt", "闪电"),
        "book" => ("Book", "文档"),
        "cube" => ("Cube", "立方体"),
        "heart" => ("Heart", "爱心"),
        _ => ("Folder", "文件夹"),
    }
}

#[derive(Clone, PartialEq)]
#[cfg(test)]
pub(crate) enum WorkspaceIconView {
    Builtin(String),
    Image(SharedString),
}

#[derive(Clone, PartialEq)]
#[cfg(test)]
pub(crate) struct Group {
    pub id: u64,
    pub name: String,
    pub icon: Option<WorkspaceIconView>,
    pub count: usize,
    pub truncated: bool,
}

#[derive(Clone, Copy)]
#[cfg(test)]
pub(crate) struct WorkspaceMenu {
    pub enabled: bool,
    pub can_manage: Memo<bool>,
    pub can_create: Memo<bool>,
    pub pending: Memo<bool>,
}

#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub(crate) fn workspace(
    group: ReadSignal<Group>,
    selected: Memo<bool>,
    expanded: Memo<bool>,
    toggle: impl Fn() + Copy + 'static,
    new_session: impl Fn() + Copy + 'static,
    settings: impl Fn() + Copy + 'static,
    remove: impl Fn() + Copy + 'static,
    menu: WorkspaceMenu,
    sessions: impl IntoElement,
) -> impl IntoElement {
    let name = move || group.with(|g| g.name.clone());
    let detail = move || group.with(|g| i18n::session_count(g.count, g.truncated));
    let stacked = move || font_scale() > 1.3;
    let icon_id = computed(move || group.with(|g| g.icon.clone()));
    let leading = dynamic(move || {
        match icon_id.get() {
            Some(WorkspaceIconView::Builtin(id)) => {
                if let Some(markup) = workspace_icon_markup(&id) {
                    return icon(markup, 20., MUTED).into_element();
                }
            }
            Some(WorkspaceIconView::Image(src)) => {
                return view()
                    .flex_none()
                    .size(px(20.))
                    .rounded(px(5.))
                    .overflow_hidden()
                    .child(image(src).w(px(20.)).h(px(20.)))
                    .into_element();
            }
            None => {}
        }
        if expanded.get() {
            icon(ICON_FOLDER_OPEN, 20., MUTED).into_element()
        } else {
            icon(ICON_FOLDER, 20., MUTED).into_element()
        }
    });
    let id = group.with_untracked(|g| g.id);
    let trigger = row_control(&format!("workspace-{id}"))
        .w_full()
        .py_3()
        .min_h(px(56.))
        .selected(selected)
        .expanded(move || Some(expanded.get()))
        .accessibility_label(move || Some(i18n::workspace_label(&name(), Some(&detail())).into()))
        .accessibility_hint(move || Some(i18n::workspace_disclosure(expanded.get()).into()))
        .on_press(toggle)
        .child(
            view()
                .w_full()
                .px(px(18.))
                .flex_row()
                .items_center()
                .gap_3()
                .child(leading)
                .child(
                    view().flex_1().min_w_0().child(
                        text(name)
                            .min_w_0()
                            .truncate()
                            .style_when(stacked, |s| s.number_of_lines(2))
                            .text_size(px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(INK),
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
                ),
        );

    let menu_open = signal(false);
    let header = context_menu()
        .open(move || menu_open.get())
        .on_open_change(move |event: &ContextMenuEvents| {
            if let ContextMenuEvents::OpenChange(open, _) = event {
                menu_open.set(*open);
            }
        })
        .on_cancel(move || menu_open.set(false))
        .presentation(MenuPresentation::Sheet)
        .backdrop_style(|s| s.bg(VIEWER.opacity(sheet::BACKDROP_OPACITY)))
        .popup_style(|s| sheet::panel_style!(s))
        .grabber(true)
        .grabber_style(|s| s.w_full().items_center())
        .grabber_content(sheet::grabber())
        .disabled(move || !menu.enabled)
        .trigger(trigger)
        .child(
            view()
                .w_full()
                .flex_col()
                .gap_1()
                .child(sheet::heading(
                    tr("Workspace actions", "工作区操作"),
                    "workspace-menu-close",
                    move || menu_open.set(false),
                ))
                .child(sheet::menu_item_row(
                    &format!("workspace-new-session-{id}"),
                    sessions::ICON_PLUS,
                    || tr("New session here", "在此工作区新建会话").to_owned(),
                    false,
                    move || !menu.can_create.get() || menu.pending.get(),
                    move || {
                        menu_open.set(false);
                        new_session();
                    },
                ))
                .child(when(
                    move || menu.can_manage.get(),
                    move || {
                        view()
                            .w_full()
                            .flex_col()
                            .gap_1()
                            .child(sheet::menu_item_row(
                                &format!("workspace-settings-{id}"),
                                ICON_SETTINGS,
                                || tr("Workspace settings", "工作区设置").to_owned(),
                                false,
                                move || menu.pending.get(),
                                move || {
                                    menu_open.set(false);
                                    settings();
                                },
                            ))
                            .child(sheet::menu_separator_row())
                            .child(sheet::menu_item_row(
                                &format!("workspace-remove-{id}"),
                                ICON_TRASH,
                                || tr("Remove workspace", "移除工作区").to_owned(),
                                true,
                                move || menu.pending.get(),
                                move || {
                                    menu_open.set(false);
                                    remove();
                                },
                            ))
                    },
                )),
        );

    // A height-clipped reveal would hide the nested list from its parent viewport.
    collapsible()
        .w_full()
        .open(expanded)
        .reveal(false)
        .child(header)
        .child(when(
            move || !expanded.get(),
            || sessions::hairline().mx(px(18.)),
        ))
        .content(sessions)
}
