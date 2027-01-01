use super::*;

impl Chat {
    pub(in crate::chat) fn remember(self, credentials: Credentials) {
        self.saved.replace(Some(credentials.clone()));
        self.devices.update(|devices| {
            devices.adopt_identity_from_credentials(&credentials);
            devices.add(credentials);
        });
        self.persist_devices();
    }

    pub(in crate::chat) fn persist_devices(self) {
        if !self.devices.with_untracked(Devices::save) {
            self.error.set(
                tr(
                    "Could not save desktops. Check free storage.",
                    "无法保存配对，请检查剩余存储空间。",
                )
                .into(),
            );
        }
    }

    pub(in crate::chat) fn device_display_name(self) -> String {
        self.device_name
            .with(|name| crate::device_name::effective_display_name(name))
    }

    pub(in crate::chat) fn rename_device_name(self) {
        let default_name = crate::device_name::system_identity().name.clone();
        let current = self.device_name.with_untracked(|name| name.clone());
        let initial = if current.is_empty() {
            default_name.clone()
        } else {
            current.clone()
        };
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(tr("Device name", "设备名称"))
                    .description(tr(
                        "Shown on paired computers. Leave it blank to restore the default name.",
                        "在已配对的电脑上显示。留空可恢复默认名称。",
                    ))
                    .input(
                        AlertDialogInput::new()
                            .default_value(initial)
                            .placeholder(default_name.clone())
                            .select_text_on_focus(true),
                    )
                    .cancel("cancel", tr("Cancel", "取消"))
                    .action("save", i18n::save())
                    .show()
                    .await;
                let Ok(result) = answer else {
                    return;
                };
                if result.action.as_deref() != Some("save") {
                    return;
                }
                let typed = result.value.unwrap_or_default();
                let custom = crate::device_name::sanitize_device_name(typed.trim())
                    .filter(|name| name != &default_name);
                let next = custom.unwrap_or_default();
                if next == current {
                    return;
                }
                if !crate::device_name::save_custom_name(
                    (!next.is_empty()).then_some(next.as_str()),
                ) {
                    self.error.set(
                        tr(
                            "Could not save device name. Check free storage.",
                            "无法保存设备名称，请检查剩余存储空间。",
                        )
                        .into(),
                    );
                    return;
                }
                self.device_name.set(next.clone());
                self.device_name_tx.with(|tx| {
                    if let Some(tx) = tx {
                        let _ = tx.send((!next.is_empty()).then_some(next.clone()));
                    }
                });
            });
        });
    }

    pub(in crate::chat) fn rename_desktop_alias(self, id: u64) {
        let Some((previous, name)) = self.devices.with_untracked(|d| {
            d.entries
                .iter()
                .find(|entry| entry.id == id)
                .map(|entry| (entry.alias.trim().to_owned(), entry.label()))
        }) else {
            return;
        };
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(tr("Set desktop alias", "设置电脑别名"))
                    .description(tr(
                        "This name is only used on this phone. Leave it blank to restore the default.",
                        "别名仅在这部手机上使用。留空可恢复默认名称。",
                    ))
                    .input(
                        AlertDialogInput::new()
                            .default_value(name.clone())
                            .placeholder(i18n::desktop_alias_placeholder())
                            .select_text_on_focus(true),
                    )
                    .cancel("cancel", tr("Cancel", "取消"))
                    .action("save", i18n::save())
                    .show()
                    .await;
                let Ok(result) = answer else {
                    return;
                };
                if result.action.as_deref() != Some("save") {
                    return;
                }
                let alias = result.value.unwrap_or_default().trim().to_owned();
                if alias == previous || alias == name {
                    return;
                }
                self.devices.update(|d| {
                    if let Some(entry) = d.entries.iter_mut().find(|e| e.id == id) {
                        entry.alias = alias;
                    }
                });
                self.persist_devices();
            });
        });
    }

    #[cfg(test)]
    pub(in crate::chat) fn alias_edit_button(
        self,
        id: u64,
        label_text: impl Fn() -> String + 'static,
    ) -> impl IntoElement {
        row_control(&format!("desktop-alias-{id}"))
            .accessibility_label(move || Some(i18n::desktop_alias_label(&label_text()).into()))
            .min_w_12()
            .px_2()
            .justify_center()
            .rounded_xl()
            .on_press(move || self.rename_desktop_alias(id))
            .child(
                text(|| tr("Alias", "别名"))
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(BLUE),
            )
    }

    pub(in crate::chat) fn forget_active(self) {
        self.forget_offline_cache();
        self.close_add();
        self.close_approval_notice();
        if let Some(key) = self.devices.with_untracked(Devices::draft_key) {
            self.previews.forget(&key);
            Storage::remove_item(&key);
            self.parked_files.with(|all| all.remove(&key));
            self.devices.update(|d| {
                let old = d.active.take();
                d.entries.retain(|e| Some(e.id) != old);
            });
            self.persist_devices();
        }
        self.routes.set(vec![Route::Home]);
    }

    pub(in crate::chat) fn switch(self, target: Target) {
        if self.switching.with(|v| v.is_some())
            || (matches!(target, Target::Desktop(_))
                && (self.pending.get_untracked() || self.picking.get_untracked()))
        {
            return;
        }
        dismiss_keyboard();
        self.switching.replace(Some(target));
        if self.cancel.with(|tx| tx.is_some()) {
            self.disconnect();
        } else {
            self.complete_switch();
        }
    }

    pub(in crate::chat) fn complete_switch(self) -> bool {
        let Some(target) = self.switching.replace(None) else {
            return false;
        };
        self.flush_offline_cache_writes();
        self.park_active_drafts();
        self.reset_view();
        self.routes.set(vec![Route::Home]);
        self.commands.replace(None);
        self.cancel.replace(None);
        self.pending.set(false);
        self.reconnect.set(None);
        self.transport.set(None);
        self.clear_diag();
        self.invitation.set(String::new());
        self.error.set(String::new());
        self.phase.set(Phase::Offline);
        match target {
            Target::Desktop(id) => {
                self.devices.update(|d| d.active = Some(id));
                self.persist_devices();
                self.saved
                    .replace(self.devices.with_untracked(Devices::current));
                self.restore_drafts_only();
                self.resume();
                self.restore_offline_directory();
            }
            Target::Paired(pair) => {
                let (link, credentials) = *pair;
                // The pairing handshake already returned a live link. Resume only the drafts.
                self.remember(credentials.clone());
                self.owner
                    .run(|| spawn(self.run_fresh_link(link, credentials)));
            }
        }
        true
    }

    pub(in crate::chat) fn park_active_drafts(self) {
        if let Some(key) = self.devices.with_untracked(Devices::draft_key) {
            let files = self.file_drafts.replace(HashMap::new());
            self.parked_files.with(|all| all.insert(key, files));
        }
    }

    pub(in crate::chat) fn restore_drafts_only(self) {
        if let Some(key) = self.devices.with_untracked(Devices::draft_key) {
            self.previews.restore(Some(key.clone()));
            self.drafts.replace(load_drafts(&key));
            self.file_drafts.replace(
                self.parked_files
                    .with(|all| all.remove(&key).unwrap_or_default()),
            );
        }
    }

    pub(in crate::chat) fn offer_pairing(self, invitation: String) {
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(tr("Connect another desktop?", "连接另一台电脑？"))
                    .description(tr(
                        "Your current pairing will be saved.",
                        "当前电脑的配对将保留。",
                    ))
                    .cancel("cancel", tr("Cancel", "取消"))
                    .action("add", tr("Connect", "连接"))
                    .show()
                    .await;
                if answer.is_ok_and(|v| v.action.as_deref() == Some("add")) {
                    self.open_add();
                    self.add_invitation.set(invitation);
                    self.connect_add();
                }
            })
        });
    }

    pub(in crate::chat) fn confirm_forget(self) {
        let Some(active) = self.devices.with_untracked(|d| d.active) else {
            return;
        };
        let name = self.active_desktop_label();
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(i18n::unpair_title(&name))
                    .description(i18n::unpair_description())
                    .cancel("cancel", i18n::cancel())
                    .destructive("forget", tr("Unpair", "解除配对"))
                    .show()
                    .await;
                if answer.is_ok_and(|v| v.action.as_deref() == Some("forget"))
                    && self.devices.with_untracked(|d| d.active) == Some(active)
                {
                    self.disconnect();
                }
            })
        });
    }

    pub(in crate::chat) fn select_desktop(self, id: u64, next: String) {
        let current = self.devices.with_untracked(|d| d.active);
        if current == Some(id) {
            self.routes.set(vec![Route::Home]);
        } else if self.phase.get_untracked() != Phase::Online || current.is_none() {
            // There is no live session to leave while reconnecting.
            self.switch(Target::Desktop(id));
        } else {
            let description = i18n::switch_description(&next, &self.active_desktop_label());
            spawn(async move {
                let answer = alert_dialog()
                    .title(tr("Connect another desktop?", "连接另一台电脑？"))
                    .description(description)
                    .cancel("cancel", i18n::cancel())
                    .action("connect", tr("Connect", "连接"))
                    .show()
                    .await;
                if answer.is_ok_and(|v| v.action.as_deref() == Some("connect"))
                    && self.devices.with_untracked(|d| {
                        d.active == current && d.entries.iter().any(|e| e.id == id)
                    })
                {
                    self.switch(Target::Desktop(id));
                }
            });
        }
    }
}
