//! Collapsible workspace group block in the sidebar.

use super::empty::folder_chevron;
use super::icons;
use super::icons::{FOLDER_ICON, builtin_icon_info, icon_sized};
use super::menus::{workspace_menu_items, workspace_more_menu};
use super::rename::workspace_inline_rename_editor;
use super::session::session_row;
use super::*;

use nsh_base::theme;
use nsh_base::{ContextMenuEvents, context_menu};
use nsh_core::prelude::*;

use crate::i18n::tr;
use crate::state::{SessionEntry, SessionStatus, Store, WorkspaceIcon, WorkspaceModel};
use crate::ui::controls::{ControlSize, IconButton, IconButtonTone, RowButton, RowTone};

pub(super) fn workspace_block(
    store: Store,
    workspace: WorkspaceModel,
    index: usize,
    query: Signal<String>,
) -> impl IntoElement {
    let collapsed = workspace.collapsed;
    let menu_open = signal(false);
    let context_open = signal(false);
    let renaming = signal(false);
    let rename_draft = signal(String::new());
    let name = move || workspace_display_name(&workspace);
    let attention_count = computed(move || {
        workspace
            .sessions
            .get()
            .iter()
            .filter(|entry| {
                let meta = entry.model.meta.get();
                meta.bot_id.is_none()
                    && (entry.model.attention.get()
                        || matches!(meta.status, SessionStatus::WaitingPermission))
            })
            .count()
    });
    let running_count = computed(move || {
        workspace
            .sessions
            .get()
            .iter()
            .filter(|entry| {
                let meta = entry.model.meta.get();
                meta.bot_id.is_none()
                    && !entry.model.attention.get()
                    && matches!(meta.status, SessionStatus::Running)
            })
            .count()
    });
    let filtered_sessions = computed(move || {
        let q = query.get().trim().to_lowercase();
        let sessions = workspace.sessions.get();
        if q.is_empty() || workspace_matches_query(&workspace, &q) {
            sessions
                .into_iter()
                .filter(|entry| session_visible(entry.model))
                .collect()
        } else {
            sessions
                .into_iter()
                .filter(|entry| {
                    session_visible(entry.model)
                        && entry.model.meta.get().title.to_lowercase().contains(&q)
                })
                .collect()
        }
    });
    let block = view()
        .w_full()
        .flex_col()
        .py(px(1.0))
        .child(
            view().w_full().px(px(10.0)).child(
                RowButton::new(move || {
                    if collapsed.get() {
                        format!("{} {}", tr("Expand", "展开"), name())
                    } else {
                        format!("{} {}", tr("Collapse", "折叠"), name())
                    }
                })
                .test_id(format!("workspace-toggle-{index}"))
                .expanded(move || !collapsed.get())
                .tone(RowTone::Sidebar)
                .size(ControlSize::Md)
                .on_press(move || {
                    if renaming.get_untracked() {
                        return;
                    }
                    store.set_workspace_collapsed(workspace.id, !collapsed.get_untracked());
                })
                .child(when(
                    move || renaming.get(),
                    move || {
                        workspace_inline_rename_editor(
                            store,
                            workspace,
                            index,
                            renaming,
                            rename_draft,
                        )
                    },
                ))
                .child(when(
                    move || !renaming.get(),
                    move || {
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex_row()
                            .items_center()
                            .gap(px(ITEM_CONTENT_GAP))
                            .child(folder_chevron(collapsed))
                            .child(
                                view()
                                    .flex_none()
                                    .w(px(ITEM_LEAD_COLUMN_WIDTH))
                                    .h(px(ITEM_LEAD_COLUMN_WIDTH))
                                    .items_center()
                                    .justify_center()
                                    .text_color(crate::ui::theme::rail_foreground)
                                    .child(dynamic(move || match workspace.icon.get() {
                                        WorkspaceIcon::BuiltIn(id) => {
                                            icon_sized(builtin_icon_info(&id).2, 18.0)
                                                .into_element()
                                        }
                                        WorkspaceIcon::Image(path) => view()
                                            .w(px(18.0))
                                            .h(px(18.0))
                                            .rounded(px(5.0))
                                            .overflow_hidden()
                                            .child(image(path).w(px(18.0)).h(px(18.0)))
                                            .into_element(),
                                        WorkspaceIcon::None => {
                                            icon_sized(FOLDER_ICON, 17.0).into_element()
                                        }
                                    })),
                            )
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        text(name)
                                            .flex_1()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(crate::ui::theme::rail_foreground)
                                            .truncate(),
                                    )
                                    .child(when(
                                        move || attention_count.get() > 0,
                                        move || {
                                            view()
                                                .test_id(&format!("workspace-attention-{index}"))
                                                .accessible(true)
                                                .role(AccessibilityRole::Status)
                                                .label(move || {
                                                    format!(
                                                        "{} {}",
                                                        attention_count.get(),
                                                        tr(
                                                            "sessions need attention",
                                                            "个会话待处理"
                                                        )
                                                    )
                                                })
                                                .flex_none()
                                                .px(px(6.0))
                                                .py(px(2.0))
                                                .rounded(px(9.0))
                                                .bg(move || {
                                                    crate::ui::theme::brand_accent().opacity(0.16)
                                                })
                                                .flex_row()
                                                .items_center()
                                                .gap(px(3.0))
                                                .child(
                                                    view()
                                                        .w(px(5.0))
                                                        .h(px(5.0))
                                                        .rounded_full()
                                                        .bg(crate::ui::theme::brand_accent),
                                                )
                                                .child(
                                                    text(move || attention_count.get().to_string())
                                                        .text_size(px(10.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(move || {
                                                            crate::ui::theme::brand_accent()
                                                        }),
                                                )
                                        },
                                    ))
                                    .child(when(
                                        move || {
                                            attention_count.get() == 0 && running_count.get() > 0
                                        },
                                        move || {
                                            view()
                                                .test_id(&format!("workspace-running-{index}"))
                                                .accessible(true)
                                                .role(AccessibilityRole::Status)
                                                .label(move || {
                                                    format!(
                                                        "{} {}",
                                                        running_count.get(),
                                                        tr("sessions running", "个会话运行中")
                                                    )
                                                })
                                                .flex_none()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(3.0))
                                                .child(
                                                    view()
                                                        .w(px(6.0))
                                                        .h(px(6.0))
                                                        .rounded_full()
                                                        .border_1()
                                                        .border_color(move || {
                                                            crate::ui::theme::brand_accent()
                                                        }),
                                                )
                                                .child(
                                                    text(move || running_count.get().to_string())
                                                        .text_size(px(10.0))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(move || {
                                                            crate::ui::theme::brand_accent()
                                                        }),
                                                )
                                        },
                                    )),
                            )
                    },
                ))
                .child(when(
                    move || !renaming.get(),
                    move || {
                        view()
                            .flex_none()
                            .flex_row()
                            .items_center()
                            .gap(px(2.0))
                            .child(workspace_more_menu(
                                store,
                                workspace,
                                index,
                                menu_open,
                                renaming,
                                rename_draft,
                            ))
                            .child(
                                view()
                                    .flex_none()
                                    .opacity(0.0)
                                    .group_hover(|s| s.opacity(1.0))
                                    .group_focus_within(|s| s.opacity(1.0))
                                    .transition_opacity()
                                    .child(
                                        IconButton::new(
                                            format!("workspace-new-session-{index}"),
                                            move || {
                                                format!(
                                                    "{} {}",
                                                    tr("New session in", "在此项目中新建会话："),
                                                    name()
                                                )
                                            },
                                            icon_sized(icons::PLUS_ICON, 14.0),
                                        )
                                        .size(ControlSize::Md)
                                        .tone(IconButtonTone::Sidebar)
                                        .on_press(move || store.new_session_in_workspace(workspace))
                                        .into_element(),
                                    ),
                            )
                    },
                ))
                .into_element(),
            ),
        )
        .child(when(
            move || !collapsed.get(),
            move || {
                view()
                    .pl(px(0.0))
                    .pb(px(8.0))
                    .pt(px(1.0))
                    .px(px(10.0))
                    .child(each(
                        filtered_sessions,
                        |entry: &SessionEntry| entry.id,
                        move |entry, _| session_row(store, workspace, entry.get(), index),
                    ))
            },
        ));
    context_menu()
        .open(move || context_open.get())
        .close_on_press_outside(false)
        .disabled(move || renaming.get())
        .on_open_change(move |event: &ContextMenuEvents| {
            if let ContextMenuEvents::OpenChange(open, _) = event {
                context_open.set(*open);
            }
        })
        .on_cancel(move || context_open.set(false))
        .popup_style(|s| {
            s.w(px(210.0))
                .p(px(6.0))
                .rounded(px(14.0))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(theme().border.opacity(0.45))
                .bg(theme().card)
                .shadow_md()
                .flex_col()
                .gap(px(2.0))
        })
        .trigger(block)
        .child(workspace_menu_items(
            store,
            workspace,
            index,
            context_open,
            renaming,
            rename_draft,
        ))
}
