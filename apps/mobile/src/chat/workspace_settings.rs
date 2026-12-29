//! Per-workspace name, built-in icon and removal controls.

use super::*;
use crate::ui::{self, ActionStyle, action_button, folders, icon_control, row_control};
use nsh_core::geometry::DevicePixels;
use nsh_core::picker::PickRequest;
use probe::app::WorkspaceIcon as WireWorkspaceIcon;

impl Chat {
    pub(in crate::chat) fn open_workspace_settings(self, id: u64) {
        dismiss_keyboard();
        self.workspace_settings.set(Some(id));
    }

    fn workspace_setting(self, id: u64) -> Option<probe::app::Workspace> {
        self.workspaces
            .with_untracked(|items| items.iter().find(|w| w.id == id).cloned())
    }

    fn rename_workspace(self, id: u64, name: Option<String>) {
        self.request(Command::RenameWorkspace {
            workspace: id,
            name,
        });
    }

    fn set_workspace_icon(self, id: u64, icon: Option<String>) {
        self.request(Command::SetWorkspaceIcon {
            workspace: id,
            icon,
        });
    }

    fn refresh_workspace_icon(self, id: u64) {
        self.request(Command::RefreshWorkspaceIcon { workspace: id });
    }

    fn choose_workspace_icon(self, id: u64) {
        if self.pending.get_untracked() || self.picking.get_untracked() {
            return;
        }
        dismiss_keyboard();
        self.workspace_icon_pick.replace(Some(id));
        self.picking.set(true);
        self.workspace_settings.set(None);
    }

    fn open_workspace_icon_picker(self) {
        let Some(id) = self.workspace_icon_pick.replace(None) else {
            return;
        };
        let desktop = self.devices.with_untracked(Devices::draft_key);
        self.owner.run(|| {
            spawn(async move {
                next_frame().await;
                if self.devices.with_untracked(Devices::draft_key) != desktop {
                    self.picking.set(false);
                    return;
                }
                let mut request = PickRequest::new(true, 1);
                request.max_dimension = Some(DevicePixels(512));
                request.quality = Some(Percentage(0.85));
                let picked = pick_images(request).await;
                let prepared = blocking(move || {
                    picked
                        .into_iter()
                        .filter_map(DraftAttachment::prepare)
                        .next()
                })
                .await
                .ok()
                .flatten();
                self.picking.set(false);
                let Some(file) = prepared else {
                    return;
                };
                if self.devices.with_untracked(Devices::draft_key) != desktop
                    || self.workspace_setting(id).is_none()
                    || self.pending.get_untracked()
                {
                    return;
                }
                let attachment = file.meta.clone();
                self.workspace_icon_upload.replace(Some(file));
                self.request(Command::SetWorkspaceIconImage {
                    workspace: id,
                    attachment,
                });
                if !self.pending.get_untracked() {
                    self.workspace_icon_upload.replace(None);
                }
            });
        });
    }

    fn confirm_remove_workspace(self, id: u64) {
        let Some(workspace) = self.workspace_setting(id) else {
            return;
        };
        let Some(link) = self.commands.with(|tx| tx.clone()) else {
            return;
        };
        let name = workspace.name;
        let message = if crate::i18n::chinese() {
            format!("“{name}”将从手机和电脑的侧边栏移除，磁盘上的文件夹和会话历史不会被删除。")
        } else {
            format!(
                "“{name}” will be removed from the phone and desktop sidebars. Its folder and session history are not deleted."
            )
        };
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(tr("Delete workspace?", "删除工作区？"))
                    .description(message)
                    .cancel("cancel", tr("Cancel", "取消"))
                    .destructive("delete", i18n::delete())
                    .show()
                    .await;
                let same_link = self
                    .commands
                    .with(|tx| tx.as_ref().is_some_and(|tx| tx.same_channel(&link)));
                if answer.is_ok_and(|result| result.action.as_deref() == Some("delete"))
                    && same_link
                    && self.workspace_setting(id).is_some()
                {
                    self.workspace_settings.set(None);
                    self.request(Command::RemoveWorkspace { workspace: id });
                }
            });
        });
    }

    pub(super) fn workspace_settings_sheet(self) -> impl IntoElement {
        sheet()
            .open(move || self.workspace_settings.with(Option::is_some))
            .on_open_change(move |event: &SheetEvent| {
                if let SheetEvent::OpenChange(false, _) = event {
                    self.workspace_settings.set(None);
                }
            })
            .on_close(move || self.open_workspace_icon_picker())
            .close_on_swipe(true)
            .accessibility_label(tr("Workspace settings", "工作区设置"))
            .backdrop_style(|s| s.bg(VIEWER.opacity(0.46)))
            .child(when(
                move || self.workspace_settings.with(Option::is_some),
                move || self.workspace_settings_content(),
            ))
    }

    fn workspace_settings_content(self) -> impl IntoElement {
        let id = self.workspace_settings.get_untracked().unwrap_or_default();
        let initial = self
            .workspace_setting(id)
            .map(|workspace| workspace.name)
            .unwrap_or_default();
        let name_draft = signal(initial);
        let workspace = computed(move || {
            self.workspaces
                .with(|items| items.iter().find(|workspace| workspace.id == id).cloned())
        });
        let current_name = computed(move || {
            workspace.with(|workspace| {
                workspace
                    .as_ref()
                    .map(|workspace| workspace.name.clone())
                    .unwrap_or_default()
            })
        });
        let current_icon = computed(move || {
            workspace.with(|workspace| {
                workspace
                    .as_ref()
                    .and_then(|workspace| workspace.icon.clone())
            })
        });
        let save_name = move || {
            let trimmed = name_draft.get_untracked().trim().to_owned();
            let current = current_name.get_untracked();
            if trimmed == current {
                return;
            }
            if trimmed.is_empty() && current.is_empty() {
                return;
            }
            let name = (!trimmed.is_empty()).then_some(trimmed);
            self.rename_workspace(id, name);
        };
        view()
            .test_id("workspace-settings-sheet")
            .w_full()
            .min_h(|| px((window().height.0 - safe_area().top.0 - 12.).clamp(0., 560.)))
            .max_h(|| px((window().height.0 - safe_area().top.0 - 12.).max(0.)))
            .pl_safe_area_plus(px(22.))
            .pr_safe_area_plus(px(22.))
            .pt(px(10.))
            .pb_safe_area_plus(px(10.))
            .rounded_t(px(26.))
            .bg(PAPER)
            .gap_4()
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .pl(px(2.))
                    .child(
                        text(|| tr("Workspace settings", "工作区设置"))
                            .flex_1()
                            .min_w(px(0.))
                            .role(AccessibilityRole::Header)
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(INK),
                    )
                    .child(
                        row_control("workspace-settings-done")
                            .min_w_12()
                            .px_2()
                            .justify_center()
                            .rounded_xl()
                            .disabled(move || self.pending.get())
                            .on_press(move || {
                                save_name();
                                self.workspace_settings.set(None);
                            })
                            .child(
                                text(|| tr("Done", "完成"))
                                    .text_base()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(BLUE),
                            ),
                    ),
            )
            .child(
                scroll()
                    .test_id("workspace-settings-scroll")
                    .w_full()
                    .flex_grow(1.)
                    .flex_shrink(1.)
                    .min_h_0()
                    .child(
                        view()
                            .w_full()
                            .gap_5()
                            .pb_2()
                            .child(
                                view()
                                    .w_full()
                                    .gap_2()
                                    .child(
                                        text(|| tr("Workspace name", "工作区名称"))
                                            .px_1()
                                            .text_base()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(INK),
                                    )
                                    .child(
                                        view()
                                            .w_full()
                                            .min_h(px(56.))
                                            .flex_row()
                                            .items_center()
                                            .pl_4()
                                            .pr_1()
                                            .gap_2()
                                            .rounded(px(15.))
                                            .bg(PANEL)
                                            .border_1()
                                            .border_color(OUTLINE)
                                            .child(
                                                input()
                                                    .test_id("workspace-settings-name")
                                                    .accessible(true)
                                                    .role(AccessibilityRole::Textbox)
                                                    .label(|| tr("Workspace name", "工作区名称"))
                                                    .placeholder(|| tr("Folder name", "文件夹名称"))
                                                    .auto_fill(AutoFill::Off)
                                                    .auto_correct(false)
                                                    .max_length(80)
                                                    .value(move || name_draft.get())
                                                    .on_change(move |text: &str| {
                                                        name_draft.set(text.to_owned());
                                                    })
                                                    .on_submit(move |_: &str| save_name())
                                                    .flex_1()
                                                    .min_w(px(0.))
                                                    .h(|| px((32. * font_scale()).max(48.)))
                                                    .text_base()
                                                    .text_color(INK),
                                            ),
                                    )
                                    .child(
                                        text(|| {
                                            tr(
                                                "Shown in the sidebar. Leave blank to use the folder name.",
                                                "显示在侧边栏中。留空则使用文件夹名称。",
                                            )
                                        })
                                        .px_1()
                                        .text_sm()
                                        .text_color(MUTED),
                                    ),
                            )
                            .child(
                                view()
                                    .w_full()
                                    .gap_3()
                                    .child(
                                        text(|| tr("Workspace icon", "工作区图标"))
                                            .px_1()
                                            .text_base()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(INK),
                                    )
                                    .child(
                                        view()
                                            .w_full()
                                            .flex_row()
                                            .items_center()
                                            .gap_3()
                                            .child(dynamic(move || {
                                                match current_icon.get() {
                                                    Some(WireWorkspaceIcon::Builtin { id }) => {
                                                        let markup = folders::workspace_icon_markup(&id)
                                                            .unwrap_or(ui::ICON_FOLDER);
                                                        icon(markup, 28., INK).into_element()
                                                    }
                                                    Some(WireWorkspaceIcon::Image { hash }) => {
                                                        match self
                                                            .workspace_icon_cache
                                                            .with(|cache| cache.get(&hash).cloned())
                                                        {
                                                            Some(src) => view()
                                                                .size(px(28.))
                                                                .rounded(px(6.))
                                                                .overflow_hidden()
                                                                .child(
                                                                    image(src).w(px(28.)).h(px(28.)),
                                                                )
                                                                .into_element(),
                                                            None => icon(ui::ICON_FOLDER, 28., MUTED)
                                                                .into_element(),
                                                        }
                                                    }
                                                    None => icon(ui::ICON_FOLDER, 28., MUTED)
                                                        .into_element(),
                                                }
                                            }))
                                            .child(
                                                text(|| tr("Current icon", "当前图标"))
                                                    .text_sm()
                                                    .text_color(MUTED),
                                            ),
                                    )
                                    .child(
                                        view()
                                            .w_full()
                                            .flex_row()
                                            .flex_wrap()
                                            .items_center()
                                            .gap_2()
                                            .children(
                                                folders::BUILTIN_WORKSPACE_ICONS.iter().map(
                                                    |&icon_id| {
                                                        let (en, zh) =
                                                            folders::workspace_icon_label(icon_id);
                                                        let markup =
                                                            folders::workspace_icon_markup(icon_id)
                                                                .unwrap_or(ui::ICON_FOLDER);
                                                        row_control(&format!(
                                                            "workspace-icon-{icon_id}"
                                                        ))
                                                        .size(px(48.))
                                                        .justify_center()
                                                        .rounded_xl()
                                                        .accessibility_label(tr(en, zh))
                                                        .selected(move || {
                                                            matches!(
                                                                current_icon.get(),
                                                                Some(WireWorkspaceIcon::Builtin { id })
                                                                    if id == icon_id
                                                            )
                                                        })
                                                        .selected_style(|s| {
                                                            s.bg(ACCENT_TINT)
                                                                .border_1()
                                                                .border_color(FOCUS)
                                                        })
                                                        .disabled(move || self.pending.get())
                                                        .on_press(move || {
                                                            self.set_workspace_icon(
                                                                id,
                                                                Some(icon_id.to_owned()),
                                                            )
                                                        })
                                                        .child(icon(markup, 20., INK))
                                                        .into_element()
                                                    },
                                                ),
                                            ),
                                    )
                                    .child(
                                        row_control("workspace-icon-upload")
                                            .w_full()
                                            .min_h(px(48.))
                                            .px_2()
                                            .gap_2()
                                            .rounded_xl()
                                            .disabled(move || {
                                                self.pending.get() || self.picking.get()
                                            })
                                            .on_press(move || self.choose_workspace_icon(id))
                                            .child(icon(ui::ICON_IMAGE_PICK, 19., MUTED))
                                            .child(
                                                text(|| tr("Upload image…", "上传图片…"))
                                                    .text_base()
                                                    .text_color(INK),
                                            ),
                                    )
                                    .child(
                                        row_control("workspace-icon-git")
                                            .w_full()
                                            .min_h(px(48.))
                                            .px_2()
                                            .gap_2()
                                            .rounded_xl()
                                            .disabled(move || self.pending.get())
                                            .on_press(move || self.refresh_workspace_icon(id))
                                            .child(icon(ui::ICON_LINK, 19., MUTED))
                                            .child(
                                                text(|| tr("Use repository icon", "从仓库获取图标"))
                                                    .text_base()
                                                    .text_color(INK),
                                            ),
                                    )
                                    .child(
                                        row_control("workspace-icon-clear")
                                            .w_full()
                                            .min_h(px(48.))
                                            .px_2()
                                            .gap_2()
                                            .rounded_xl()
                                            .disabled(move || {
                                                self.pending.get() || current_icon.get().is_none()
                                            })
                                            .on_press(move || self.set_workspace_icon(id, None))
                                            .child(icon(ui::ICON_CLOSE, 18., MUTED))
                                            .child(
                                                text(|| {
                                                    tr("Use default folder icon", "使用默认文件夹图标")
                                                })
                                                .text_base()
                                                .text_color(MUTED),
                                            ),
                                    ),
                            )
                            .child(
                                view()
                                    .w_full()
                                    .gap_2()
                                    .child(
                                        action_button(
                                            "workspace-delete",
                                            || tr("Delete workspace", "删除工作区"),
                                            None,
                                            || ActionStyle::Danger,
                                        )
                                        .disabled(move || self.pending.get())
                                        .on_press(move || self.confirm_remove_workspace(id)),
                                    )
                                    .child(
                                        text(|| {
                                            tr(
                                                "Removes it from the sidebar. The folder and session history are kept.",
                                                "仅从侧边栏移除，不会删除磁盘文件夹和会话历史。",
                                            )
                                        })
                                        .px_1()
                                        .text_sm()
                                        .text_color(MUTED),
                                    ),
                            ),
                    ),
            )
    }

    pub(super) fn workspace_settings_button(self, id: u64) -> impl IntoElement {
        icon_control(&format!("workspace-settings-{id}"))
            .accessibility_label(tr("Workspace settings", "工作区设置"))
            .disabled(move || self.pending.get() || !self.capabilities.with(|c| c.manage))
            .on_press(move || self.open_workspace_settings(id))
            .child(icon(ui::ICON_SETTINGS, 19., MUTED))
    }
}
