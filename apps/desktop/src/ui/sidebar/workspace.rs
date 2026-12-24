//! Collapsible workspace group block in the sidebar.

use super::empty::folder_chevron;
use super::icons::{FOLDER_ICON, builtin_icon_info, icon_sized};
use super::menus::{workspace_menu_items, workspace_more_menu};
use super::rename::workspace_inline_rename_editor;
use super::session::session_row;
use super::*;

use nsh_base::theme;
use nsh_base::{ContextMenuEvents, button, context_menu};
use nsh_core::prelude::*;

use crate::i18n::tr;
use crate::state::{SessionEntry, SessionStatus, Store, WorkspaceIcon, WorkspaceModel};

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
        .py(px(2.0))
        .child(
            view().w_full().px(px(8.0)).child(
                view()
                    .group()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(2.0))
                    .px(px(4.0))
                    .rounded(px(12.0))
                    .border_curve(BorderCurve::Continuous)
                    .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.08)))
                    .transition_colors()
                    .child(
                        button()
                            .test_id(&format!("workspace-toggle-{index}"))
                            .expanded(move || Some(!collapsed.get()))
                            .accessibility_label(move || {
                                Some(SharedString::from(if collapsed.get() {
                                    format!("{} {}", tr("Expand", "展开"), name())
                                } else {
                                    format!("{} {}", tr("Collapse", "折叠"), name())
                                }))
                            })
                            .flex_1()
                            .min_w(px(0.0))
                            .flex_row()
                            .items_center()
                            .gap(px(ITEM_CONTENT_GAP))
                            .px(px(10.0))
                            .py(px(11.0))
                            .cursor_pointer()
                            .active(|s| s.opacity(0.7))
                            .on_press(move || {
                                if renaming.get_untracked() {
                                    return;
                                }
                                store.set_workspace_collapsed(
                                    workspace.id,
                                    !collapsed.get_untracked(),
                                );
                            })
                            .child(folder_chevron(collapsed))
                            .child(
                                view()
                                    .flex_none()
                                    .w(px(ITEM_LEAD_COLUMN_WIDTH))
                                    .h(px(ITEM_LEAD_COLUMN_WIDTH))
                                    .items_center()
                                    .justify_center()
                                    .text_color(move || theme().sidebar_foreground)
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
                                            icon_sized(FOLDER_ICON, 18.0).into_element()
                                        }
                                    })),
                            )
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
                                        .gap(px(8.0))
                                        .child(
                                            text(name)
                                                .flex_1()
                                                .text_size(px(14.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(move || theme().sidebar_foreground)
                                                .truncate(),
                                        )
                                        .child(when(
                                            move || attention_count.get() > 0,
                                            move || {
                                                view()
                                                    .test_id(&format!(
                                                        "workspace-attention-{index}"
                                                    ))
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
                                                    .bg(move || theme().primary.opacity(0.12))
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(3.0))
                                                    .child(
                                                        text("●")
                                                            .text_size(px(8.0))
                                                            .text_color(move || theme().primary),
                                                    )
                                                    .child(
                                                        text(move || {
                                                            attention_count.get().to_string()
                                                        })
                                                        .text_size(px(10.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(move || theme().primary),
                                                    )
                                            },
                                        ))
                                        .child(when(
                                            move || {
                                                attention_count.get() == 0
                                                    && running_count.get() > 0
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
                                                        text("◐")
                                                            .text_size(px(10.0))
                                                            .text_color(move || theme().primary),
                                                    )
                                                    .child(
                                                        text(move || {
                                                            running_count.get().to_string()
                                                        })
                                                        .text_size(px(10.0))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(move || theme().primary),
                                                    )
                                            },
                                        ))
                                },
                            )),
                    )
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
                                    button()
                                        .test_id(&format!("workspace-new-session-{index}"))
                                        .accessibility_label(move || {
                                            Some(SharedString::from(format!(
                                                "{} {}",
                                                tr("New session in", "在此项目中新建会话："),
                                                name()
                                            )))
                                        })
                                        .w(px(28.0))
                                        .h(px(28.0))
                                        .rounded(px(8.0))
                                        .items_center()
                                        .justify_center()
                                        .opacity(0.0)
                                        .group_hover(|s| s.opacity(1.0))
                                        .group_focus_within(|s| s.opacity(1.0))
                                        .transition_opacity()
                                        .cursor_pointer()
                                        .active(|s| s.opacity(0.6))
                                        .hover(|s| {
                                            s.bg(move || theme().sidebar_foreground.opacity(0.08))
                                        })
                                        .on_press(move || store.new_session_in_workspace(workspace))
                                        .child(
                                            text("+")
                                                .text_size(px(17.0))
                                                .text_color(move || theme().muted_foreground),
                                        ),
                                )
                        },
                    )),
            ),
        )
        .child(when(
            move || !collapsed.get(),
            move || {
                view()
                    .pl(px(ITEM_LEAD_COLUMN_LEFT - WORKSPACE_TREE_GUIDE_LEFT - 1.0))
                    .pb(px(8.0))
                    .pt(px(2.0))
                    .ml(px(WORKSPACE_TREE_GUIDE_LEFT))
                    .mr(px(10.0))
                    .border_l_1()
                    .border_l_color(move || theme().sidebar_border.opacity(0.6))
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
