//! Sidebar workspace and session action menus.

use super::icons::{
    COPY_ICON, FOLDER_OPEN_ICON, MORE_ICON, PENCIL_ICON, PLUS_ICON, REFRESH_ICON, TRASH_ICON,
    icon_sized,
};
use super::*;

use nsh_base::theme;
use nsh_base::{MenuEvent, MenuItemElement, menu, menu_item, menu_separator};
use nsh_core::prelude::*;

use crate::i18n::reveal_label_en_zh;

pub(super) fn workspace_more_menu(
    store: Store,
    workspace: WorkspaceModel,
    index: usize,
    menu_open: Signal<bool>,
    renaming: Signal<bool>,
    rename_draft: Signal<String>,
) -> impl IntoElement {
    let name = move || workspace_display_name(&workspace);
    menu()
        .open(move || menu_open.get())
        .on_open_change(move |event: &MenuEvent| {
            if let MenuEvent::OpenChange(open, _) = event {
                menu_open.set(*open);
                if *open {
                    renaming.set(false);
                }
            }
        })
        .placement(Placement::Bottom)
        .align(Align::End)
        .offset(Points(4.0))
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
        .flex_none()
        .trigger(
            button()
                .test_id(&format!("workspace-more-{index}"))
                .accessibility_label(move || {
                    Some(SharedString::from(format!(
                        "{} {}",
                        tr("More actions for", "更多操作："),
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
                .bg(move || {
                    if menu_open.get() {
                        theme().sidebar_foreground.opacity(0.08)
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.08)))
                .cursor_pointer()
                .active(|s| s.opacity(0.6))
                .child(
                    view()
                        .text_color(move || theme().muted_foreground)
                        .child(icon_sized(MORE_ICON, 15.0)),
                ),
        )
        .child(workspace_menu_items(
            store,
            workspace,
            index,
            menu_open,
            renaming,
            rename_draft,
        ))
}

pub(super) fn workspace_menu_items(
    store: Store,
    workspace: WorkspaceModel,
    index: usize,
    menu_open: Signal<bool>,
    renaming: Signal<bool>,
    rename_draft: Signal<String>,
) -> impl IntoElement {
    let (reveal_en, reveal_zh) = reveal_label_en_zh(try_os());
    view()
        .w_full()
        .flex_col()
        .gap(px(2.0))
        .child(style_menu_item(
            menu_item()
                .test_id(&format!("workspace-menu-new-session-{index}"))
                .on_select(move || {
                    menu_open.set(false);
                    store.new_session_in_workspace(workspace);
                })
                .child(menu_item_label(PLUS_ICON, "New session", "新建会话", false)),
        ))
        .child(menu_divider())
        .child(style_menu_item(
            menu_item()
                .test_id(&format!("workspace-menu-rename-{index}"))
                .on_select(move || {
                    menu_open.set(false);
                    rename_draft.set(workspace_display_name(&workspace));
                    renaming.set(true);
                })
                .child(menu_item_label(PENCIL_ICON, "Rename", "重命名", false)),
        ))
        .child(style_menu_item(
            menu_item()
                .test_id(&format!("workspace-menu-settings-{index}"))
                .on_select(move || {
                    menu_open.set(false);
                    store.open_workspace_settings(workspace.id);
                })
                .child(menu_item_label(
                    SETTINGS_ICON,
                    "Workspace settings",
                    "工作区设置",
                    false,
                )),
        ))
        .child(menu_divider())
        .child(style_menu_item(
            menu_item()
                .test_id(&format!("workspace-menu-reveal-{index}"))
                .on_select(move || {
                    menu_open.set(false);
                    let path = workspace.path.get_untracked().to_string();
                    spawn(async move {
                        let _ = reveal_path(path).await;
                    });
                })
                .child(menu_item_label(
                    FOLDER_OPEN_ICON,
                    reveal_en,
                    reveal_zh,
                    false,
                )),
        ))
        .child(menu_divider())
        .child(style_menu_item(
            menu_item()
                .test_id(&format!("workspace-menu-delete-{index}"))
                .destructive(true)
                .on_select(move || {
                    menu_open.set(false);
                    store.confirm_remove_workspace(workspace);
                })
                .child(menu_item_label(
                    TRASH_ICON,
                    "Delete workspace",
                    "删除工作区",
                    true,
                )),
        ))
}

fn menu_divider() -> impl IntoElement {
    menu_separator()
        .w_full()
        .h(px(1.0))
        .my(px(5.0))
        .bg(move || theme().border)
}

fn style_menu_item(item: MenuItemElement) -> MenuItemElement {
    item.w_full()
        .flex_row()
        .items_center()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .hover(|s| s.bg(move || theme().foreground.opacity(0.06)))
        .transition_colors()
        .active(|s| s.opacity(0.65))
        .cursor_pointer()
}

fn menu_item_label(
    markup: &'static str,
    label_en: &'static str,
    label_zh: &'static str,
    destructive: bool,
) -> impl IntoElement {
    menu_item_content(markup, move || tr(label_en, label_zh), destructive, None)
}

fn menu_item_content(
    markup: &'static str,
    label: impl Fn() -> String + 'static,
    destructive: bool,
    spin: Option<Motion>,
) -> impl IntoElement {
    let icon = view()
        .flex_none()
        .text_color(move || {
            if destructive {
                theme().destructive
            } else {
                theme().muted_foreground
            }
        })
        .child(icon_sized(markup, 14.0));
    let icon = match spin {
        Some(spin) => icon.bind_motion(&spin),
        None => icon,
    };
    view()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(icon)
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || {
                    if destructive {
                        theme().destructive
                    } else {
                        theme().foreground
                    }
                })
                .truncate(),
        )
}

pub(super) fn session_actions_menu(
    store: Store,
    workspace: WorkspaceModel,
    entry: SessionEntry,
    menu_open: Signal<bool>,
    renaming: Signal<bool>,
    rename_draft: Signal<String>,
) -> impl IntoElement {
    let model = entry.model;
    menu()
        .open(move || menu_open.get())
        .on_open_change(move |event: &MenuEvent| {
            if let MenuEvent::OpenChange(open, _) = event {
                menu_open.set(*open);
            }
        })
        .placement(Placement::Bottom)
        .align(Align::End)
        .offset(Points(4.0))
        .popup_style(|s| {
            s.w(px(186.0))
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
        .flex_none()
        .trigger(
            button()
                .test_id(&format!("session-more-{}", entry.id))
                .accessibility_label(move || {
                    Some(SharedString::from(format!(
                        "{} {}",
                        tr("Session actions for", "会话操作："),
                        model.meta.with(|meta| meta.title.clone())
                    )))
                })
                .w(px(24.0))
                .h(px(24.0))
                .rounded(px(6.0))
                .items_center()
                .justify_center()
                .opacity(0.0)
                .group_hover(|s| s.opacity(1.0))
                .group_focus_within(|s| s.opacity(1.0))
                .transition_opacity()
                .bg(move || {
                    if menu_open.get() {
                        theme().muted
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .active(|s| s.opacity(0.5))
                .hover(|s| s.bg(move || theme().muted))
                .cursor_pointer()
                .child(
                    view()
                        .text_color(move || theme().muted_foreground)
                        .child(icon_sized(MORE_ICON, 13.0)),
                ),
        )
        .child(session_menu_items(
            store,
            workspace,
            entry,
            menu_open,
            renaming,
            rename_draft,
        ))
}

pub(super) fn session_menu_items(
    store: Store,
    workspace: WorkspaceModel,
    entry: SessionEntry,
    menu_open: Signal<bool>,
    renaming: Signal<bool>,
    rename_draft: Signal<String>,
) -> impl IntoElement {
    let model = entry.model;
    let spin = motion();
    effect(move || {
        if model.title_pending.get() && !reduce_motion() {
            spin.play(MotionPreset::Spin);
        } else {
            spin.reset();
        }
    });
    let was_pending = stored(false);
    effect(move || {
        let pending = model.title_pending.get();
        if was_pending.replace(pending) && !pending && menu_open.get_untracked() {
            menu_open.set(false);
        }
    });
    view()
        .w_full()
        .flex_col()
        .gap(px(2.0))
        .child(style_menu_item(
            menu_item()
                .test_id(&format!("session-menu-rename-{}", entry.id))
                .on_select(move || {
                    menu_open.set(false);
                    rename_draft.set(model.meta.with_untracked(|meta| meta.title.clone()));
                    renaming.set(true);
                })
                .child(menu_item_label(
                    PENCIL_ICON,
                    "Rename session",
                    "重命名会话",
                    false,
                )),
        ))
        .child(style_menu_item(
            menu_item()
                .test_id(&format!("session-menu-regenerate-{}", entry.id))
                .close_on_select(false)
                .disabled(move || model.title_pending.get())
                .opacity(move || {
                    if model.title_pending.get() {
                        0.55_f32
                    } else {
                        1.0_f32
                    }
                })
                .on_select(move || {
                    if model.title_pending.get_untracked() {
                        return;
                    }
                    if !store.regenerate_session_title(workspace, entry.id) {
                        menu_open.set(false);
                    }
                })
                .child(menu_item_content(
                    REFRESH_ICON,
                    move || {
                        if model.title_pending.get() {
                            tr("Generating title…", "正在生成标题…")
                        } else {
                            tr("Regenerate title", "重新生成标题")
                        }
                    },
                    false,
                    Some(spin),
                )),
        ))
        .child(when(
            move || model.meta.with(|meta| meta.session_id.is_some()),
            move || {
                style_menu_item(
                    menu_item()
                        .test_id(&format!("session-menu-copy-id-{}", entry.id))
                        .on_select(move || {
                            menu_open.set(false);
                            if let Some(id) =
                                model.meta.with_untracked(|meta| meta.session_id.clone())
                            {
                                drop(set_clipboard_text(id));
                            }
                        })
                        .child(menu_item_label(
                            COPY_ICON,
                            "Copy session ID",
                            "复制会话 ID",
                            false,
                        )),
                )
            },
        ))
        .child(style_menu_item(
            menu_item()
                .test_id(&format!("session-menu-delete-{}", entry.id))
                .destructive(true)
                .on_select(move || {
                    menu_open.set(false);
                    store.delete_session_in(workspace, entry.id);
                })
                .child(menu_item_label(
                    TRASH_ICON,
                    "Delete session",
                    "删除会话",
                    true,
                )),
        ))
}
