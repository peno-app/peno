//! Left sidebar: collapsible workspace groups and their sessions.

use nsh_base::theme;
use nsh_core::element::{ImageSrc, svg};
use nsh_core::file_dialog::{FileFilter, OpenDialog};
use nsh_core::prelude::*;
use nsh_core::LiveRegion;

use crate::i18n::tr;
use crate::state::{
    BUILTIN_WORKSPACE_ICONS, SessionEntry, SessionStatus, Store, WorkspaceIcon, WorkspaceModel,
};

const FOLDER_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"#;
const TERMINAL_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" x2="20" y1="19" y2="19"/></svg>"#;
const ROCKET_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 16.5c-1.5 1.26-2 5-2 5s3.74-.5 5-2c.71-.84.7-2.13-.09-2.91a2.18 2.18 0 0 0-2.91-.09z"/><path d="m12 15-3-3a22 22 0 0 1 2-3.95A12.88 12.88 0 0 1 22 2c0 2.72-.78 7.5-6 11a22.35 22.35 0 0 1-4 2z"/><path d="M9 12H4s.55-3.03 2-4c1.62-1.08 5 0 5 0"/><path d="M12 15v5s3.03-.55 4-2c1.08-1.62 0-5 0-5"/></svg>"#;
const STAR_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/></svg>"#;
const BOLT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 14a1 1 0 0 1-.78-1.63l9.9-10.2a.5.5 0 0 1 .86.46l-1.92 6.02A1 1 0 0 0 13 10h7a1 1 0 0 1 .78 1.63l-9.9 10.2a.5.5 0 0 1-.86-.46l1.92-6.02A1 1 0 0 0 11 14z"/></svg>"#;
const BOOK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H20v20H6.5a2.5 2.5 0 0 1 0-5H20"/></svg>"#;
const CUBE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z"/><path d="m3.3 7 8.7 5 8.7-5"/><path d="M12 22V12"/></svg>"#;
const HEART_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z"/></svg>"#;
const BRANCH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="6" y1="3" x2="6" y2="15"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/></svg>"#;

fn icon_sized(markup: &str, size: f32) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .flex_none()
        .w(px(size))
        .h(px(size))
}

fn icon(markup: &str) -> impl IntoElement {
    icon_sized(markup, 14.0)
}

fn builtin_icon_info(id: &str) -> (&'static str, &'static str, &'static str) {
    match id {
        "terminal" => ("Terminal", "终端", TERMINAL_ICON),
        "rocket" => ("Rocket", "火箭", ROCKET_ICON),
        "star" => ("Star", "星标", STAR_ICON),
        "bolt" => ("Bolt", "闪电", BOLT_ICON),
        "book" => ("Book", "文档", BOOK_ICON),
        "cube" => ("Cube", "立方体", CUBE_ICON),
        "heart" => ("Heart", "爱心", HEART_ICON),
        _ => ("Folder", "文件夹", FOLDER_ICON),
    }
}

pub fn sidebar(store: Store) -> impl IntoElement {
    let workspaces = store.workspaces_signal();
    view()
        .w(px(280.0))
        .h_full()
        .flex_none()
        .flex_col()
        .bg(move || theme().sidebar)
        .border_r_1()
        .border_r_color(move || theme().sidebar_border)
        .child(
            view()
                .flex_none()
                .px(px(12.0))
                .pt(px(12.0))
                .pb(px(8.0))
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(move || tr("Workspaces", "工作区"))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    view()
                        .test_id("open-folder")
                        .accessible(true)
                        .role(AccessibilityRole::Button)
                        .label(move || tr("Open Folder", "打开文件夹"))
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .px(px(7.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .active(|s| s.opacity(0.6))
                        .hover(|s| s.bg(move || theme().sidebar_accent))
                        .transition_colors()
                        .cursor_pointer()
                        .on_press(move || store.open_folder_dialog())
                        .child(
                            view()
                                .text_color(move || theme().muted_foreground)
                                .child(icon(FOLDER_ICON)),
                        )
                        .child(
                            text(move || tr("Open Folder", "打开文件夹"))
                                .text_size(px(12.0))
                                .text_color(move || theme().sidebar_foreground),
                        ),
                ),
        )
        .child(
            scroll()
                .flex_1()
                .w_full()
                .child(
                    when(
                        move || workspaces.get().is_empty(),
                        move || sidebar_hint(),
                    )
                    .otherwise(move || {
                        each(
                            workspaces,
                            |workspace| workspace.id,
                            move |workspace, index| {
                                workspace_block(store, workspace.get(), index.get())
                            },
                        )
                    }),
                )
                .child(
                    view()
                        .px(px(10.0))
                        .pt(px(8.0))
                        .pb(px(14.0))
                        .child(ghost_button_for_session(store)),
                ),
        )
}

fn sidebar_hint() -> impl IntoElement {
    view()
        .px(px(16.0))
        .py(px(24.0))
        .flex_col()
        .items_center()
        .gap(px(8.0))
        .child(
            view()
                .w(px(36.0))
                .h(px(36.0))
                .rounded(px(10.0))
                .bg(move || theme().sidebar_accent)
                .items_center()
                .justify_center()
                .text_color(move || theme().muted_foreground)
                .child(icon(FOLDER_ICON)),
        )
        .child(
            text(move || tr("No workspaces yet", "暂无工作区"))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().sidebar_foreground),
        )
        .child(
            text(move || tr("Open a project folder to start a session.", "打开项目文件夹以开始会话。"))
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground)
                .text_center(),
        )
}

/// Bottom "New session" control: greyed out when there is no workspace.
fn ghost_button_for_session(store: Store) -> impl IntoElement {
    let enabled = move || store.active_workspace().is_some();
    view()
        .test_id("new-session")
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || tr("New Session", "新建会话"))
        .disabled(move || !enabled())
        .accessibility_state(move || AccessibilityState {
            disabled: !enabled(),
            ..AccessibilityState::default()
        })
        .w_full()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(move || theme().sidebar_border)
        .flex_row()
        .items_center()
        .justify_center()
        .hover(|s| s.bg(move || theme().sidebar_accent))
        .transition_colors()
        .active(|s| s.opacity(0.65))
        .cursor_pointer()
        .opacity(move || if enabled() { 1.0_f32 } else { 0.4_f32 })
        .on_press(move || store.new_session())
        .child(
            text(move || tr("+ New Session", "+ 新建会话"))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().sidebar_foreground),
        )
}

/// A chevron that points right while the project folder is collapsed.
fn folder_chevron(collapsed: Signal<bool>) -> impl IntoElement {
    let angle = animated_value(0.0);
    effect(move || {
        let target = if collapsed.get() { -90.0 } else { 0.0 };
        if reduce_motion() {
            angle.set(target);
        } else {
            let _ = angle.timing(target, 140.0, Easing::EaseOut);
        }
    });
    text("▾")
        .text_size(px(10.0))
        .text_color(move || theme().muted_foreground)
        .bind_rotate(&angle)
}

fn workspace_block(store: Store, workspace: WorkspaceModel, index: usize) -> impl IntoElement {
    let active_index = store.active_workspace_index();
    let is_active = move || active_index == Some(index);
    let collapsed = signal(false);
    let icon_picker_open = signal(false);
    let name = move || {
        let path = workspace.path.get();
        std::path::Path::new(path.as_ref())
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string())
    };
    let path = move || workspace.path.get().to_string();
    view()
        .group()
        .w_full()
        .flex_col()
        .py(px(2.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_start()
                .gap(px(2.0))
                .px(px(8.0))
                .pt(px(4.0))
                .child(
                    view()
                        .accessible(true)
                        .role(AccessibilityRole::Button)
                        .label(move || {
                            if collapsed.get() {
                                format!("{} {}", tr("Expand", "展开"), name())
                            } else {
                                format!("{} {}", tr("Collapse", "折叠"), name())
                            }
                        })
                        .accessibility_state(move || AccessibilityState {
                            expanded: Some(!collapsed.get()),
                            ..AccessibilityState::default()
                        })
                        .mt(px(8.0))
                        .w(px(18.0))
                        .h(px(20.0))
                        .rounded(px(5.0))
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .active(|s| s.opacity(0.6))
                        .on_press(move || collapsed.update(|v| *v = !*v))
                        .child(folder_chevron(collapsed)),
                )
                .child(
                    view()
                        .test_id(&format!("workspace-icon-{index}"))
                        .accessible(true)
                        .role(AccessibilityRole::Button)
                        .label(move || {
                            format!(
                                "{} {}",
                                tr("Set workspace icon for", "设置工作区图标："),
                                name()
                            )
                        })
                        .mt(px(5.0))
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded(px(6.0))
                        .items_center()
                        .justify_center()
                        .hover(|s| s.bg(move || theme().sidebar_accent))
                        .transition_colors()
                        .cursor_pointer()
                        .active(|s| s.opacity(0.6))
                        .on_press(move || icon_picker_open.update(|v| *v = !*v))
                        .child(
                            view()
                                .text_color(move || {
                                    if is_active() {
                                        theme().sidebar_foreground
                                    } else {
                                        theme().muted_foreground
                                    }
                                })
                                .child(dynamic(move || match workspace.icon.get() {
                                    WorkspaceIcon::BuiltIn(id) => {
                                        icon_sized(builtin_icon_info(&id).2, 16.0).into_element()
                                    }
                                    WorkspaceIcon::Image(path) => view()
                                        .w(px(16.0))
                                        .h(px(16.0))
                                        .rounded(px(4.0))
                                        .overflow_hidden()
                                        .child(image(path).w(px(16.0)).h(px(16.0)))
                                        .into_element(),
                                    WorkspaceIcon::None => {
                                        icon_sized(FOLDER_ICON, 16.0).into_element()
                                    }
                                })),
                        ),
                )
                .child(
                    view()
                        .accessible(true)
                        .role(AccessibilityRole::Button)
                        .label(move || format!("{} {}", tr("Switch workspace", "切换工作区"), name()))
                        .accessibility_state(move || AccessibilityState {
                            selected: is_active(),
                            ..AccessibilityState::default()
                        })
                        .flex_1()
                        .min_w(px(0.0))
                        .px(px(6.0))
                        .py(px(5.0))
                        .rounded(px(7.0))
                        .flex_col()
                        .gap(px(2.0))
                        .bg(move || {
                            if is_active() {
                                theme().sidebar_accent
                            } else {
                                AdaptiveColor::TRANSPARENT
                            }
                        })
                        .hover(|s| s.bg(move || theme().sidebar_accent))
                        .transition_colors()
                        .cursor_pointer()
                        .on_press(move || store.open_workspace_at(index))
                        .child(
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    text(name)
                                        .flex_1()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || {
                                            if is_active() {
                                                theme().sidebar_foreground
                                            } else {
                                                theme().muted_foreground
                                            }
                                        })
                                        .truncate(),
                                )
                                .child(
                                    text(move || workspace.sessions.with(Vec::len).to_string())
                                        .text_size(px(10.5))
                                        .text_color(move || theme().muted_foreground),
                                ),
                        )
                        .child(
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    text(path)
                                        .flex_1()
                                        .text_size(px(11.0))
                                        .text_color(move || theme().muted_foreground)
                                        .truncate(),
                                )
                                .child(when(
                                    move || workspace.git.get().is_some(),
                                    move || {
                                        view()
                                            .flex_none()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(3.0))
                                            .px(px(5.0))
                                            .py(px(1.0))
                                            .rounded(px(4.0))
                                            .border_1()
                                            .border_color(move || theme().sidebar_border)
                                            .text_color(move || theme().muted_foreground)
                                            .child(svg(ImageSrc::svg_markup(BRANCH_ICON)).w(px(10.0)).h(px(10.0)))
                                            .child(
                                                text(move || {
                                                    workspace
                                                        .git
                                                        .with(|git| {
                                                            git.as_ref().map(|c| c.label())
                                                        })
                                                        .unwrap_or_default()
                                                })
                                                .text_size(px(10.0))
                                                .text_color(move || theme().muted_foreground),
                                            )
                                    },
                                )),
                        ),
                )
                .child(
                    view()
                        .accessible(true)
                        .role(AccessibilityRole::Button)
                        .label(move || format!("{} {}", tr("New session in", "在此项目中新建会话："), name()))
                        .mt(px(7.0))
                        .w(px(20.0))
                        .h(px(20.0))
                        .rounded(px(5.0))
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .active(|s| s.opacity(0.6))
                        .hover(|s| s.bg(move || theme().sidebar_accent))
                        .transition_colors()
                        .on_press(move || store.new_session_in_workspace(workspace))
                        .child(
                            text("+")
                                .text_size(px(15.0))
                                .text_color(move || theme().muted_foreground),
                        ),
                ),
        )
        .child(when(
            move || icon_picker_open.get(),
            move || workspace_icon_picker(store, workspace, icon_picker_open),
        ))
        .child(when(
            move || !collapsed.get(),
            move || {
                view()
                    .w_full()
                    .pl(px(22.0))
                    .pr(px(6.0))
                    .pb(px(4.0))
                    .ml(px(8.0))
                    .border_l_1()
                    .border_l_color(move || theme().sidebar_border)
                    .child(each(
                        move || workspace.sessions.get(),
                        |entry: &SessionEntry| entry.id,
                        move |entry, _| session_row(store, workspace, entry.get()),
                    ))
            },
        ))
}

fn workspace_icon_picker(
    store: Store,
    workspace: WorkspaceModel,
    open: Signal<bool>,
) -> impl IntoElement {
    let notice = signal(Option::<String>::None);
    let busy = signal(false);
    let has_icon = move || workspace.icon.with(|icon| !matches!(icon, WorkspaceIcon::None));
    view()
        .mx(px(8.0))
        .mb(px(4.0))
        .px(px(10.0))
        .py(px(10.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(move || theme().sidebar_border)
        .bg(move || theme().card)
        .flex_col()
        .gap(px(8.0))
        .child(
            view()
                .w_full()
                .flex_col()
                .gap(px(2.0))
                .child(
                    text(move || tr("Workspace icon", "工作区图标"))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().card_foreground),
                )
                .child(
                    text(move || {
                        tr(
                            "Pick an icon, upload an image, or fetch the GitHub avatar.",
                            "选择内置图标、上传图片，或获取 GitHub 仓库头像。",
                        )
                    })
                    .text_size(px(10.5))
                    .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .gap(px(5.0))
                .children(BUILTIN_WORKSPACE_ICONS.iter().map(|id| {
                    builtin_icon_option(store, workspace, open, id)
                })),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(5.0))
                .child(icon_picker_button(
                    "Upload",
                    "上传",
                    "workspace-icon-upload",
                    {
                        let open = open;
                        let notice = notice;
                        move || {
                            spawn(async move {
                                let dialog = OpenDialog::files()
                                    .multiple(false)
                                    .filter(FileFilter::new(
                                        "Images",
                                        ["png", "jpg", "jpeg", "webp", "gif"],
                                    ))
                                    .title(tr("Choose Workspace Icon", "选择工作区图标"));
                                match pick_paths(dialog).await {
                                    Ok(Some(paths)) => {
                                        if let Some(path) = paths.into_iter().next() {
                                            match store.set_workspace_icon_from_file(
                                                workspace.id,
                                                &path,
                                            ) {
                                                Ok(()) => {
                                                    notice.set(None);
                                                    open.set(false);
                                                }
                                                Err(error) => notice.set(Some(error)),
                                            }
                                        }
                                    }
                                    Ok(None) => {}
                                    Err(error) => notice.set(Some(if crate::i18n::chinese() {
                                        format!("无法打开图片选择器：{error}")
                                    } else {
                                        format!("Couldn't open the image picker: {error}")
                                    })),
                                }
                            });
                        }
                    },
                ))
                .child(
                    view()
                        .test_id("workspace-icon-discover")
                        .accessible(true)
                        .role(AccessibilityRole::Button)
                        .label(move || {
                            if busy.get() {
                                tr("Fetching repository icon…", "正在获取仓库图标…")
                            } else {
                                tr("Use repository icon", "使用仓库头像")
                            }
                        })
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(move || theme().sidebar_border)
                        .bg(move || theme().background)
                        .opacity(move || if busy.get() { 0.55_f32 } else { 1.0_f32 })
                        .hover(|s| s.bg(move || theme().muted))
                        .transition_colors()
                        .active(|s| s.opacity(0.65))
                        .cursor_pointer()
                        .on_press(move || {
                            if busy.get_untracked() {
                                return;
                            }
                            busy.set(true);
                            notice.set(None);
                            let open = open;
                            let notice = notice;
                            spawn(async move {
                                let result = store
                                    .refresh_workspace_icon_from_github(workspace.id)
                                    .await;
                                busy.set(false);
                                match result {
                                    Ok(true) => open.set(false),
                                    Ok(false) => notice.set(Some(tr(
                                        "No GitHub remote found for this workspace.",
                                        "未找到此工作区的 GitHub 远程仓库。",
                                    ))),
                                    Err(error) => notice.set(Some(error)),
                                }
                            });
                        })
                        .child(
                            text(move || {
                                if busy.get() {
                                    tr("Fetching…", "获取中…")
                                } else {
                                    tr("From Git", "从仓库获取")
                                }
                            })
                            .text_size(px(11.5))
                            .text_color(move || theme().foreground),
                        ),
                )
                .child(when(has_icon, move || {
                    icon_picker_button("Clear", "清除", "workspace-icon-reset", {
                        move || {
                            store.clear_workspace_icon(workspace.id);
                            open.set(false);
                        }
                    })
                })),
        )
        .child(when(
            move || notice.get().is_some(),
            move || {
                text(move || notice.get().unwrap_or_default())
                    .w_full()
                    .role(AccessibilityRole::Alert)
                    .accessibility_live_region(|| LiveRegion::Assertive)
                    .text_size(px(10.5))
                    .text_color(move || theme().destructive)
            },
        ))
}

fn builtin_icon_option(
    store: Store,
    workspace: WorkspaceModel,
    open: Signal<bool>,
    id: &'static str,
) -> impl IntoElement {
    let selected = move || {
        workspace
            .icon
            .with(|icon| matches!(icon, WorkspaceIcon::BuiltIn(current) if current == id))
    };
    let (label_en, label_zh, markup) = builtin_icon_info(id);
    view()
        .test_id(&format!("workspace-icon-option-{id}"))
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || format!("{} {}", tr("Use icon", "使用图标"), tr(label_en, label_zh)))
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..AccessibilityState::default()
        })
        .w(px(30.0))
        .h(px(30.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(move || {
            if selected() {
                theme().primary
            } else {
                theme().border
            }
        })
        .bg(move || {
            if selected() {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .items_center()
        .justify_center()
        .active(|s| s.opacity(0.6))
        .cursor_pointer()
        .on_press(move || {
            store.set_workspace_icon_builtin(workspace.id, id);
            open.set(false);
        })
        .child(
            view()
                .text_color(move || {
                    if selected() {
                        theme().primary
                    } else {
                        theme().foreground
                    }
                })
                .child(icon_sized(markup, 16.0)),
        )
}

fn icon_picker_button(
    label_en: &'static str,
    label_zh: &'static str,
    test_id: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .test_id(test_id)
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || tr(label_en, label_zh))
        .px(px(8.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(move || theme().sidebar_border)
        .bg(move || theme().background)
        .hover(|s| s.bg(move || theme().muted))
        .transition_colors()
        .active(|s| s.opacity(0.65))
        .cursor_pointer()
        .on_press(move || on_press())
        .child(
            text(move || tr(label_en, label_zh))
                .text_size(px(11.5))
                .text_color(move || theme().foreground),
        )
}

fn session_row(
    store: Store,
    workspace: WorkspaceModel,
    entry: SessionEntry,
) -> impl IntoElement {
    let model = entry.model;
    let selected = move || workspace.active.get() == Some(entry.id);
    let spinning = computed(move || {
        !model.attention.get()
            && matches!(model.meta.get().status, SessionStatus::Running)
    });
    let spin = motion();
    effect(move || {
        if spinning.get() && !reduce_motion() {
            spin.play(MotionPreset::Spin);
        } else {
            spin.reset();
        }
    });
    view()
        .group()
        .w_full()
        .h(px(31.0))
        .my(px(1.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || {
            let meta = model.meta.get();
            let state = if model.attention.get() {
                tr("waiting for you", "等待你处理")
            } else {
                match meta.status {
                    SessionStatus::Running => tr("working", "运行中"),
                    SessionStatus::WaitingPermission => tr("waiting for approval", "等待审批"),
                    SessionStatus::Idle => tr("idle", "空闲"),
                }
            };
            format!("{} ({state})", meta.title)
        })
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..AccessibilityState::default()
        })
        .flex_row()
        .items_center()
        .gap(px(7.0))
        .bg(move || {
            if selected() {
                theme().sidebar_accent
            } else if model.attention.get() {
                theme().primary.opacity(0.08)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(move || theme().sidebar_accent.opacity(0.7)))
        .transition_colors()
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .on_press(move || store.select_in_workspace(workspace, entry.id))
        .child(
            view().bind_motion(&spin).child(
                text(move || {
                    let meta = model.meta.get();
                    if model.attention.get() {
                        "●"
                    } else {
                        match meta.status {
                            SessionStatus::Running => "◐",
                            SessionStatus::WaitingPermission => "●",
                            SessionStatus::Idle => "○",
                        }
                    }
                })
                .text_size(px(11.0))
                .text_color(move || {
                    let meta = model.meta.get();
                    if model.attention.get() {
                        theme().primary
                    } else {
                        match meta.status {
                            SessionStatus::Running => theme().primary,
                            SessionStatus::WaitingPermission => theme().destructive,
                            SessionStatus::Idle => theme().muted_foreground,
                        }
                    }
                }),
            ),
        )
        .child(
            text(move || model.meta.with(|meta| meta.title.clone()))
                .flex_1()
                .text_size(px(12.5))
                .text_color(move || {
                    if selected() {
                        theme().sidebar_foreground
                    } else {
                        theme().sidebar_foreground.opacity(0.82)
                    }
                })
                .truncate(),
        )
        .child(
            view()
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label(move || {
                    format!(
                        "{} {}",
                        tr("Delete", "删除"),
                        model.meta.with(|meta| meta.title.clone())
                    )
                })
                .w(px(18.0))
                .h(px(18.0))
                .rounded(px(4.0))
                .items_center()
                .justify_center()
                .opacity(0.0)
                .group_hover(|s| s.opacity(1.0))
                .group_focus_within(|s| s.opacity(1.0))
                .transition_opacity()
                .active(|s| s.opacity(0.5))
                .hover(|s| s.bg(move || theme().muted))
                .cursor_pointer()
                .on_press(move || store.delete_session_in(workspace, entry.id))
                .child(
                    text("×")
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
}
