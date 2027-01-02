//! The desktop switcher and flat workspace disclosures on Home.
#[cfg(test)]
use super::workspace_icons::workspace_icon_markup;
#[cfg(test)]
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
