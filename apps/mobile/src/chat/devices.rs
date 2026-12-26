use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const KEY: &str = "link_v2";
#[cfg(target_os = "ios")]
const ACCOUNT: &str = "desktop_keychain_account";
#[cfg(target_os = "ios")]
const SERVICE: &str = "app.peno.mobile.pairings";

#[derive(Clone, PartialEq, Default, Serialize, Deserialize)]
pub(super) struct Devices {
    #[serde(default)]
    identity: Option<probe::Identity>,
    #[serde(default)]
    relay_tokens: BTreeMap<String, String>,
    entries: Vec<Device>,
    active: Option<u64>,
    serial: u64,
    #[serde(skip)]
    pub(super) locked: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Device {
    id: u64,
    workspace: String,
    #[serde(default)]
    alias: String,
    credentials: Credentials,
}

const ICON_DESKTOP: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8M12 17v4"/></svg>"#;
const ICON_PENCIL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 3a2.85 2.83 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5Z"/><path d="m15 5 4 4"/></svg>"#;
const ICON_BELL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/></svg>"#;

impl Device {
    fn label(&self) -> String {
        if !self.alias.trim().is_empty() {
            self.alias.trim().to_owned()
        } else if !self.workspace.is_empty() {
            self.workspace.clone()
        } else {
            i18n::default_desktop_name(self.id)
        }
    }
}

pub(super) enum Target {
    Desktop(u64),
}

impl Devices {
    pub(super) fn load() -> Self {
        let locked = || Self {
            locked: true,
            ..Self::default()
        };
        #[cfg(target_os = "ios")]
        if let Some(account) = Storage::get_item(ACCOUNT) {
            let mut devices =
                security_framework::passwords::get_generic_password(SERVICE, &account)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                    .unwrap_or_else(locked);
            if !devices.locked && devices.ensure_identity() {
                let _ = devices.save();
            }
            return devices;
        }
        if let Some(text) = Storage::get_item(KEY) {
            let mut devices: Self = serde_json::from_str(&text).unwrap_or_else(|_| locked());
            if !devices.locked && devices.ensure_identity() && !devices.save() {
                return locked();
            }
            #[cfg(target_os = "ios")]
            if !devices.locked && devices.save() {
                Storage::remove_item(KEY);
            }
            return devices;
        }
        let mut devices = Self::default();
        devices.ensure_identity();
        let _ = devices.save();
        devices
    }

    fn ensure_identity(&mut self) -> bool {
        if self.locked || self.identity.is_some() {
            return false;
        }
        match probe::Identity::generate() {
            Ok(identity) => {
                self.identity = Some(identity);
                true
            }
            Err(_) => {
                self.locked = true;
                false
            }
        }
    }

    pub(super) fn phone_identity(&self) -> Option<probe::Identity> {
        self.identity.clone()
    }

    pub(super) fn relay_token(&self, relay: &str) -> Option<String> {
        if relay.is_empty() {
            return None;
        }
        self.relay_tokens.get(relay).cloned().or_else(|| {
            self.entries
                .iter()
                .find(|entry| entry.credentials.url == relay)
                .map(|entry| entry.credentials.token.clone())
        })
    }

    #[cfg(not(target_os = "ios"))]
    fn save(&self) -> bool {
        !self.locked
            && serde_json::to_string(self).is_ok_and(|text| Storage::set_item(KEY, text).is_ok())
    }

    #[cfg(target_os = "ios")]
    fn save(&self) -> bool {
        use security_framework::{
            access_control::{ProtectionMode, SecAccessControl},
            passwords,
        };
        if self.locked {
            return false;
        }
        let Ok(bytes) = serde_json::to_vec(self) else {
            return false;
        };
        if let Some(account) = Storage::get_item(ACCOUNT) {
            return passwords::set_generic_password(SERVICE, &account, &bytes).is_ok();
        }
        // A reinstall must not silently pick up a previous installation's pairing.
        let mut random = [0; 16];
        if getrandom::fill(&mut random).is_err() {
            return false;
        }
        let account: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let mut options = passwords::PasswordOptions::new_generic_password(SERVICE, &account);
        let Ok(access) = SecAccessControl::create_with_protection(
            Some(ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly),
            0,
        ) else {
            return false;
        };
        options.set_access_control(access);
        if passwords::set_generic_password_options(&bytes, options).is_err() {
            return false;
        }
        if Storage::set_item(ACCOUNT, account.clone()).is_err() {
            let _ = passwords::delete_generic_password(SERVICE, &account);
            return false;
        }
        Storage::remove_item(KEY);
        true
    }

    fn add(&mut self, credentials: Credentials) {
        if !credentials.token.is_empty() {
            self.relay_tokens
                .insert(credentials.url.clone(), credentials.token.clone());
        }
        if let Some(existing) = self.entries.iter_mut().find(|entry| {
            entry.credentials.url == credentials.url
                && entry.credentials.device_id == credentials.device_id
                && entry.credentials.pairing_id == credentials.pairing_id
                && entry.credentials.peer_id == credentials.peer_id
        }) {
            self.active = Some(existing.id);
            existing.credentials = credentials;
            existing.workspace.clear();
            return;
        }
        self.serial += 1;
        self.active = Some(self.serial);
        self.entries.push(Device {
            id: self.serial,
            workspace: String::new(),
            alias: String::new(),
            credentials,
        });
    }

    pub(super) fn replace_credentials(&mut self, credentials: &Credentials) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| Some(entry.id) == self.active)
        {
            entry.credentials = credentials.clone();
        }
    }

    pub(super) fn current(&self) -> Option<Credentials> {
        self.entries
            .iter()
            .find(|entry| Some(entry.id) == self.active)
            .map(|entry| entry.credentials.clone())
    }

    pub(super) fn draft_key(&self) -> Option<String> {
        self.active.map(|id| format!("desktop_drafts_v2:{id}"))
    }
}

impl Chat {
    pub(super) fn remember(self, credentials: Credentials) {
        self.saved.replace(Some(credentials.clone()));
        self.devices.update(|devices| devices.add(credentials));
        self.persist_devices();
    }

    pub(super) fn persist_devices(self) {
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

    pub(super) fn name_desktop(self, name: &str) {
        let changed = self.devices.with_untracked(|d| {
            d.entries
                .iter()
                .any(|e| Some(e.id) == d.active && e.workspace != name)
        });
        if changed {
            self.devices.update(|d| {
                if let Some(entry) = d.entries.iter_mut().find(|e| Some(e.id) == d.active) {
                    entry.workspace = name.to_owned();
                }
            });
            self.persist_devices();
        }
    }

    pub(super) fn rename_desktop_alias(self, id: u64) {
        let previous = self.devices.with_untracked(|d| {
            d.entries
                .iter()
                .find(|entry| entry.id == id)
                .map(|entry| entry.alias.trim().to_owned())
                .unwrap_or_default()
        });
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(tr("Set desktop alias", "设置电脑别名"))
                    .description(tr(
                        "Leave blank to use the default name.",
                        "留空则恢复默认名称。",
                    ))
                    .input(
                        AlertDialogInput::new()
                            .default_value(previous.clone())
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
                if alias == previous {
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

    fn alias_edit_button(
        self,
        id: u64,
        label_text: impl Fn() -> String + 'static,
    ) -> impl IntoElement {
        button()
            .test_id(&format!("desktop-alias-{id}"))
            .accessibility_label(move || Some(i18n::desktop_alias_label(&label_text()).into()))
            .min_h(px(44.))
            .px_3()
            .flex_row()
            .items_center()
            .gap_1()
            .rounded_xl()
            .bg(BLUE.opacity(0.08))
            .active(|s| s.bg(BLUE.opacity(0.16)))
            .focus_visible(|s| s.bg(BLUE.opacity(0.18)))
            .on_press(move || self.rename_desktop_alias(id))
            .child(icon(ICON_PENCIL, 14., BLUE))
            .child(
                text(|| tr("Alias", "别名"))
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(BLUE),
            )
    }

    pub(super) fn forget_active(self) {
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

    pub(super) fn switch(self, target: Target) {
        if self.pending.get_untracked()
            || self.picking.get_untracked()
            || self.switching.with(|v| v.is_some())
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

    pub(super) fn complete_switch(self) -> bool {
        let Some(target) = self.switching.replace(None) else {
            return false;
        };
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
        self.devices.update(|d| {
            d.active = Some(match target {
                Target::Desktop(id) => id,
            });
        });
        self.persist_devices();
        let saved = self.devices.with_untracked(Devices::current);
        self.saved.replace(saved);
        self.resume_saved_drafts();
        true
    }

    pub(super) fn begin_fresh_switch(self, credentials: Credentials) {
        self.park_active_drafts();
        self.saved.replace(Some(credentials.clone()));
        let mut active_id = 0;
        self.devices.update(|devices| {
            devices.add(credentials);
            active_id = devices.active.unwrap_or(0);
        });
        self.persist_devices();
        self.switching.replace(Some(Target::Desktop(active_id)));
        if self.cancel.with(|tx| tx.is_some()) {
            self.disconnect();
        } else {
            self.complete_switch();
        }
    }

    fn park_active_drafts(self) {
        if let Some(key) = self.devices.with_untracked(Devices::draft_key) {
            let files = self.file_drafts.replace(HashMap::new());
            self.parked_files.with(|all| all.insert(key, files));
        }
    }

    pub(super) fn resume_saved_drafts(self) -> bool {
        if let Some(key) = self.devices.with_untracked(Devices::draft_key) {
            self.previews.restore(Some(key.clone()));
            self.drafts.replace(load_drafts(&key));
            self.file_drafts.replace(
                self.parked_files
                    .with(|all| all.remove(&key).unwrap_or_default()),
            );
            self.resume();
            true
        } else {
            false
        }
    }

    pub(super) fn offer_pairing(self, invitation: String) {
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

    pub(super) fn confirm_forget(self) {
        let active = self.devices.with_untracked(|d| d.active);
        self.owner.run(|| spawn(async move {
            let answer = alert_dialog().title(tr("Unpair desktop?", "解除桌面配对？"))
                .description(tr("This removes the pairing on this phone and this computer. Desktop sessions are not deleted. You’ll need a new invitation to reconnect.", "将解除手机与这台电脑的配对；电脑端会话不会删除。重新连接需要新的配对邀请。"))
                .cancel("cancel", tr("Cancel", "取消")).destructive("forget", tr("Unpair", "解除配对")).show().await;
            if answer.is_ok_and(|v| v.action.as_deref() == Some("forget")) && active.is_some() && self.devices.with_untracked(|d| d.active) == active { self.disconnect(); }
        }));
    }

    pub(super) fn notice_id(self, session: u64) -> String {
        format!(
            "approval:{}:{session}",
            self.devices
                .with_untracked(|d| d.active.unwrap_or_default())
        )
    }

    pub(super) fn open_devices(self) {
        dismiss_keyboard();
        self.routes.update(|routes| {
            if !routes.contains(&Route::Devices) {
                routes.push(Route::Devices);
            }
        });
    }

    /// Compact single-line entry to My desktops on the offline pairing page.
    pub(super) fn devices_button(self) -> impl IntoElement {
        button()
            .test_id("chat-devices")
            .accessibility_label(format!(
                "{}, {}",
                i18n::my_desktops(),
                i18n::saved_desktops_hint(self.device_count())
            ))
            .w_full()
            .h(px(56.))
            .flex_row()
            .items_center()
            .gap(px(11.))
            .px(px(14.))
            .rounded(px(16.))
            .bg(PANEL)
            .border_1()
            .border_color(MUTED.opacity(0.12))
            .transition_colors()
            .duration(120.)
            .ease_out()
            .hover(|s| s.bg(MUTED.opacity(0.05)))
            .active(|s| s.bg(BLUE.opacity(0.08)))
            .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
            .on_press(move || self.open_devices())
            .child(
                view()
                    .flex_none()
                    .size(px(32.))
                    .rounded(px(9.))
                    .bg(BLUE.opacity(0.09))
                    .items_center()
                    .justify_center()
                    .accessibility_elements_hidden(true)
                    .child(icon(crate::ui::ICON_MONITOR, 18., BLUE)),
            )
            .child(
                text(i18n::my_desktops)
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(INK),
            )
            .child(
                text(move || i18n::saved_desktops_short_hint(self.device_count()))
                    .text_xs()
                    .text_color(MUTED)
                    .truncate()
                    .flex_1()
                    .min_w_0()
                    .text_right(),
            )
            .child(icon(ICON_CHEVRON_RIGHT, 16., MUTED))
    }

    pub(super) fn has_active_device(self) -> bool {
        self.devices
            .with(|d| d.entries.iter().any(|e| Some(e.id) == d.active))
    }

    pub(super) fn has_devices(self) -> bool {
        self.devices.with(|d| !d.entries.is_empty())
    }

    pub(super) fn active_desktop_label(self) -> String {
        self.devices.with(|d| {
            d.entries
                .iter()
                .find(|entry| Some(entry.id) == d.active)
                .map(|entry| entry.label())
                .unwrap_or_else(|| tr("Desktop", "电脑").to_owned())
        })
    }

    pub(super) fn device_count(self) -> usize {
        self.devices.with(|d| d.entries.len())
    }

    fn desktop_card(
        self,
        entry: ReadSignal<Device>,
        row_index: ReadSignal<usize>,
    ) -> impl IntoElement {
        let is_last =
            computed(move || row_index.get() + 1 >= self.devices.with(|d| d.entries.len()));
        let id = entry.get_untracked().id;
        let active = move || self.devices.with(|d| d.active == Some(id));
        let online = move || active() && self.phase.get() == Phase::Online;

        let select = button()
            .test_id(&format!("desktop-{id}"))
            .accessibility_label(move || {
                let label = entry.with(Device::label);
                let label = if active() {
                    format!("{label} · {}", i18n::current_desktop())
                } else {
                    label
                };
                Some(label.into())
            })
            .flex_1()
            .min_w_0()
            .min_h(px(72.))
            .px(px(14.))
            .py(px(12.))
            .flex_row()
            .items_center()
            .gap(px(11.))
            .selected(active)
            .disabled(move || self.pending.get())
            .transition_colors()
            .duration(move || if reduce_motion() { 0_f32 } else { 120_f32 })
            .ease_out()
            .hover(|s| s.bg(BLUE.opacity(0.04)))
            .active(|s| s.bg(BLUE.opacity(0.1)))
            .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
            .on_press(move || {
                if active() {
                    self.routes.set(vec![Route::Home]);
                } else {
                    self.switch(Target::Desktop(id));
                }
            })
            .child(
                view()
                    .accessibility_elements_hidden(true)
                    .size(px(38.))
                    .flex_none()
                    .rounded(px(11.))
                    .items_center()
                    .justify_center()
                    .bg(move || {
                        if active() {
                            BLUE.opacity(0.12)
                        } else {
                            MUTED.opacity(0.10)
                        }
                    })
                    .child(icon(
                        ICON_DESKTOP,
                        20.,
                        move || if active() { BLUE } else { MUTED },
                    )),
            )
            .child(
                view()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                text(move || entry.with(Device::label))
                                    .min_w_0()
                                    .flex_shrink(1.)
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(INK)
                                    .truncate(),
                            )
                            .child(when(active, move || {
                                view()
                                    .flex_none()
                                    .px(px(7.))
                                    .py(px(2.))
                                    .rounded(px(6.))
                                    .bg(GREEN.opacity(0.11))
                                    .child(
                                        text(i18n::current_desktop)
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(GREEN),
                                    )
                            }))
                            .child(when(
                                move || {
                                    entry.with(|e| {
                                        !e.alias.trim().is_empty() && !e.workspace.is_empty()
                                    })
                                },
                                move || {
                                    text(move || entry.get().workspace.clone())
                                        .min_w_0()
                                        .flex_shrink(1.)
                                        .text_xs()
                                        .text_color(MUTED)
                                        .truncate()
                                },
                            )),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .pt_0()
                            .child(
                                view()
                                    .accessibility_elements_hidden(true)
                                    .size(px(6.))
                                    .rounded_full()
                                    .bg(move || {
                                        if online() {
                                            GREEN
                                        } else if active() {
                                            AMBER
                                        } else {
                                            MUTED.opacity(0.45)
                                        }
                                    }),
                            )
                            .child(
                                text(move || {
                                    let route = i18n::connection_route_label(
                                        &entry.with(|e| e.credentials.url.clone()),
                                    );
                                    let status = if !active() {
                                        tr("Not connected", "未连接")
                                    } else if self.phase.get() == Phase::Online {
                                        tr("Connected", "已连接")
                                    } else {
                                        tr("Reconnecting…", "正在重连…")
                                    };
                                    format!("{route} · {status}")
                                })
                                .text_xs()
                                .text_color(move || {
                                    if online() {
                                        GREEN
                                    } else if active() {
                                        AMBER
                                    } else {
                                        MUTED
                                    }
                                }),
                            ),
                    ),
            )
            .child(
                view()
                    .accessibility_elements_hidden(true)
                    .flex_none()
                    .child(icon(ICON_CHEVRON_RIGHT, 16., MUTED)),
            );

        view()
            .w_full()
            .flex_col()
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .child(select)
                    .child(
                        view()
                            .pr(px(12.))
                            .flex_none()
                            .child(self.alias_edit_button(id, move || entry.with(Device::label))),
                    ),
            )
            .child(when(
                move || !is_last.get(),
                move || {
                    view()
                        .w_full()
                        .h(px(1.))
                        .ms(px(63.))
                        .bg(MUTED.opacity(0.14))
                },
            ))
    }

    fn unpair_footer(self) -> impl IntoElement {
        when(
            move || self.devices.with(|d| d.active.is_some()),
            move || {
                let card = button()
                    .test_id("chat-disconnect")
                    .w_full()
                    .min_h(px(50.))
                    .px_4()
                    .rounded(px(14.))
                    .bg(RED.opacity(0.09))
                    .border_1()
                    .border_color(RED.opacity(0.14))
                    .items_center()
                    .justify_center()
                    .disabled(move || self.pending.get())
                    .disabled_style(|s| s.opacity(0.45))
                    .hover(|s| s.bg(RED.opacity(0.04)))
                    .active(|s| s.bg(RED.opacity(0.1)))
                    .focus_visible(|s| s.outline(px(2.)).outline_color(RED))
                    .on_press(move || self.confirm_forget())
                    .child(
                        text(|| tr("Unpair current desktop", "解除当前电脑配对"))
                            .text_base()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(RED),
                    );
                let hint = text(|| {
                    tr(
                        "Removes the pairing on this phone and the paired computer.",
                        "同时解除手机与电脑端的配对。",
                    )
                })
                .px_2()
                .text_center()
                .text_xs()
                .text_color(MUTED);
                view()
                    .w_full()
                    .flex_none()
                    .border_t_1()
                    .border_color(MUTED.opacity(0.14))
                    .bg(PANEL)
                    .pl_safe_area_plus(px(16.))
                    .pr_safe_area_plus(px(16.))
                    .pt_3()
                    .pb_safe_area_plus(px(12.))
                    .items_center()
                    .child(
                        view()
                            .w_full()
                            .max_w(px(588.))
                            .gap_2()
                            .child(card)
                            .child(hint),
                    )
            },
        )
    }

    pub(crate) fn devices_page(self) -> NavPage {
        header_style(
            nav_page()
                .title(i18n::my_desktops)
                .on_dismiss(move || self.routes.update(|r| r.retain(|v| *v != Route::Devices))),
        )
        .child(
            view()
                .flex_1()
                .w_full()
                .items_center()
                .bg(PAPER)
                .child(
                    view().flex_1().w_full().max_w(px(620.)).child(
                        scroll()
                            .test_id("devices-scroll")
                            .flex_1()
                            .w_full()
                            .keyboard_taps(KeyboardTaps::Handled)
                            .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
                            .child(devices_list_content(self)),
                    ),
                )
                .child(self.unpair_footer()),
        )
        .child(self.add_desktop_sheet())
    }
}

impl Chat {
    pub(super) fn speech_language_menu(self) -> impl IntoElement {
        speech_language_menu_inner(self)
    }
}

fn speech_language_menu_inner(chat: Chat) -> impl IntoElement {
    use peno_chat_presentation::speech::{SPEECH_LANGUAGE_OPTIONS, SpeechLanguage};
    let open = chat.voice_lang_sheet_open;
    let current_label = move || {
        let lang = chat.voice_lang.get();
        if lang == SpeechLanguage::System {
            let effective = crate::speech_prefs::effective_tag(lang);
            if crate::i18n::chinese() {
                format!("跟随系统（{effective}）")
            } else {
                format!("System ({effective})")
            }
        } else if crate::i18n::chinese() {
            lang.label_zh().to_owned()
        } else {
            lang.label_en().to_owned()
        }
    };
    let row_button = button()
        .test_id("voice-lang-row")
        .w_full()
        .min_h(px(56.))
        .px_4()
        .flex_row()
        .items_center()
        .gap_3()
        .active(|s| s.bg(BLUE.opacity(0.06)))
        .on_press(move || open.set(true))
        .child(icon(voice::ICON_MIC, 20., BLUE))
        .child(
            text(move || tr("Voice input language", "语音识别语言"))
                .flex_1()
                .min_w(px(0.))
                .text_base()
                .text_color(INK),
        )
        .child(
            text(current_label)
                .text_sm()
                .text_color(MUTED)
                .max_w(px(150.))
                .truncate(),
        )
        .child(icon(ICON_CHEVRON_RIGHT, 16., MUTED));

    view()
            .w_full()
            .gap_2()
            .child(
                text(move || tr("SPEECH RECOGNITION", "语音识别"))
                    .px_4()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(MUTED),
            )
            .child(
                view()
                    .w_full()
                    .bg(PANEL)
                    .rounded_2xl()
                    .overflow_hidden()
                    .border_1()
                    .border_color(MUTED.opacity(0.1))
                    .child(
                        nsh_base::menu()
                            .test_id("voice-lang-menu")
                            .w_full()
                            .open(move || Some(open.get()))
                            .on_open_change(move |event: &nsh_base::MenuEvent| {
                                if let nsh_base::MenuEvent::OpenChange(next, _) = event {
                                    open.set(*next);
                                }
                            })
                            .presentation(nsh_base::MenuPresentation::Sheet)
                            .backdrop_style(|s| s.bg(INK.opacity(0.38)))
                            .popup_style(|s| s.rounded_t(px(28.)).bg(PANEL))
                            .grabber(true)
                            .trigger(row_button)
                            .child(
                                view().w_full().px(px(16.)).pt(px(12.)).pb_safe_area_plus(px(20.)).gap(px(6.))
                                    .child(
                                        text(move || tr("Voice input language", "语音识别语言"))
                                            .text_size(px(18.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(INK)
                                            .px(px(8.))
                                            .py(px(6.)),
                                    )
                                    .child(each(
                                        move || SPEECH_LANGUAGE_OPTIONS.to_vec(),
                                        |lang: &SpeechLanguage| lang.as_str(),
                                        move |item: ReadSignal<SpeechLanguage>, _| {
                                            let lang = item.get_untracked();
                                            nsh_base::menu_item()
                                                .test_id(lang_test_id(lang))
                                                .role(AccessibilityRole::MenuItemRadio)
                                                .checked(move || chat.voice_lang.get() == lang)
                                                .accessibility_label(move || Some(SharedString::from(if crate::i18n::chinese() {
                                                    lang.label_zh().to_owned()
                                                } else {
                                                    lang.label_en().to_owned()
                                                })))
                                                .on_select(move || chat.set_voice_language(lang))
                                                .w_full()
                                                .min_h(px(50.))
                                                .px(px(14.))
                                                .rounded(px(14.))
                                                .flex_row()
                                                .items_center()
                                                .justify_between()
                                                .bg(move || {
                                                    if chat.voice_lang.get() == lang {
                                                        ACCENT_TINT
                                                    } else {
                                                        AdaptiveColor::TRANSPARENT
                                                    }
                                                })
                                                .active(|s| s.opacity(0.7))
                                                .child(
                                                    view().flex_1().min_w(px(0.)).flex_col().gap(px(2.))
                                                        .child(
                                                            text(move || if crate::i18n::chinese() {
                                                                lang.label_zh().to_owned()
                                                            } else {
                                                                lang.label_en().to_owned()
                                                            })
                                                            .text_size(px(16.))
                                                            .text_color(INK),
                                                        )
                                                        .child(when(
                                                            move || lang == SpeechLanguage::System,
                                                            move || {
                                                                text(crate::speech_prefs::system_language_tag)
                                                                    .text_size(px(12.))
                                                                    .text_color(MUTED)
                                                            },
                                                        )),
                                                )
                                                .child(when(
                                                    move || chat.voice_lang.get() == lang,
                                                    move || icon(crate::ui::ICON_CHECK, 18.0, BLUE),
                                                ))
                                        },
                                    )),
                            ),
                    )
                    .child(view().mx_4().h(px(1.)).bg(MUTED.opacity(0.14)))
                    .child(
                        text(move || {
                            tr(
                                "Used when dictating messages. System default uses the device's preferred language.",
                                "用于语音转文字时识别说话的语言；默认读取系统首选语言。",
                            )
                        })
                        .px_4()
                        .py(px(10.))
                        .text_xs()
                        .line_height(px(17.))
                        .text_color(MUTED),
                    ),
            )
}

fn devices_list_content(chat: Chat) -> impl IntoElement {
    view()
        .w_full()
        .gap_5()
        .pl_safe_area_plus(px(16.))
        .pr_safe_area_plus(px(16.))
        .pt_3()
        .pb_safe_area_plus(px(24.))
                                // Group 1: Paired computers
                                .child(
                                    view()
                                        .w_full()
                                        .gap_2()
                                        .child(
                                            text(|| tr("Paired computers", "已配对的电脑"))
                                                .px_4()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(MUTED),
                                        )
                                        .child(
                                            view()
                                                .w_full()
                                                .bg(PANEL)
                                                .rounded_2xl()
                                                .overflow_hidden()
                                                .border_1()
                                                .border_color(MUTED.opacity(0.1))
                                                .child(each(
                                                    move || chat.devices.with(|d| d.entries.clone()),
                                                    |e: &Device| e.id,
                                                    move |entry, row_index| {
                                                        chat.desktop_card(entry, row_index)
                                                    },
                                                ))
                                                .child(
                                                    view()
                                                        .h(px(1.))
                                                        .mx_4()
                                                        .bg(MUTED.opacity(0.14)),
                                                )
                                                .child(
                                                    button()
                                                        .test_id("desktop-add")
                                                        .w_full()
                                                        .min_h(px(52.))
                                                        .px_4()
                                                        .flex_row()
                                                        .items_center()
                                                        .justify_center()
                                                        .gap_2()
                                                        .active(|s| s.bg(BLUE.opacity(0.08)))
                                                        .focus_visible(|s| s.bg(BLUE.opacity(0.12)))
                                                        .on_press(move || chat.open_add())
                                                        .child(icon(ICON_PLUS, 16., BLUE))
                                                        .child(
                                                            text(|| tr("Add desktop", "添加电脑"))
                                                                .text_base()
                                                                .font_weight(FontWeight::MEDIUM)
                                                                .text_color(BLUE),
                                                        ),
                                                ),
                                        )
                                        .child(
                                            text(|| {
                                                tr(
                                                    "Tap a computer to switch. Use Set alias to give it an easy-to-recognize name.",
                                                    "轻点电脑即可切换连接，设置别名方便识别。",
                                                )
                                            })
                                            .px_4()
                                            .text_xs()
                                            .line_height(px(18.))
                                            .text_color(MUTED),
                                        ),
                                )
                                // Group 2: Approval notifications
                                .child(
                                    view()
                                        .w_full()
                                        .gap_2()
                                        .child(
                                            text(|| tr("APPROVAL NOTIFICATIONS", "审批通知"))
                                                .px_4()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(MUTED),
                                        )
                                        .child(
                                            view()
                                                .w_full()
                                                .bg(PANEL)
                                                .rounded_2xl()
                                                .overflow_hidden()
                                                .border_1()
                                                .border_color(MUTED.opacity(0.1))
                                                .child(
                                                    view()
                                                        .w_full()
                                                        .p_4()
                                                        .flex_row()
                                                        .items_start()
                                                        .gap_3()
                                                        .child(
                                                            view()
                                                                .size(px(40.))
                                                                .flex_none()
                                                                .rounded_full()
                                                                .bg(BLUE.opacity(0.1))
                                                                .items_center()
                                                                .justify_center()
                                                                .child(icon(ICON_BELL, 20., BLUE)),
                                                        )
                                                        .child(
                                                            view()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .gap_1()
                                                                .child(
                                                                    text(move || {
                                                                        crate::i18n::notifications(
                                                                            chat.permission.get(),
                                                                        )
                                                                    })
                                                                    .text_base()
                                                                    .font_weight(FontWeight::SEMIBOLD)
                                                                    .text_color(INK),
                                                                )
                                                                .child(
                                                                    text(move || {
                                                                        crate::i18n::push_status(
                                                                            chat.relay_push.get(),
                                                                            chat.registered.get(),
                                                                            chat.saved.with(|saved| {
                                                                                saved.as_ref().is_some_and(|c| c.url.is_empty())
                                                                            }),
                                                                        )
                                                                    })
                                                                    .text_sm()
                                                                    .line_height(px(20.))
                                                                    .text_color(MUTED),
                                                                ),
                                                        ),
                                                )
                                                .child(when(
                                                    move || {
                                                        chat.permission.get()
                                                            == NotificationPermission::Default
                                                    },
                                                    move || {
                                                        view()
                                                            .px_4()
                                                            .items_end()
                                                            .child(link(
                                                                "enable-notices",
                                                                || {
                                                                    tr(
                                                                        "Enable notifications",
                                                                        "开启通知",
                                                                    )
                                                                },
                                                                move || chat.check_permission(true),
                                                            ))
                                                    },
                                                ))
                                                .child(when(
                                                    move || chat.settings_available.get(),
                                                    move || {
                                                        view()
                                                            .w_full()
                                                            .border_t_1()
                                                            .border_color(MUTED.opacity(0.14))
                                                            .child(
                                                                button()
                                                                    .test_id("notification-settings")
                                                                    .w_full()
                                                                    .min_h(px(48.))
                                                                    .px_4()
                                                                    .flex_row()
                                                                    .items_center()
                                                                    .justify_between()
                                                                    .active(|s| s.bg(BLUE.opacity(0.06)))
                                                                    .on_press(move || {
                                                                        spawn(async move {
                                                                            let _ =
                                                                                open_app_settings()
                                                                                    .await;
                                                                        });
                                                                    })
                                                                    .child(
                                                                        text(|| {
                                                                            tr(
                                                                                "Open system settings",
                                                                                "打开系统设置",
                                                                            )
                                                                        })
                                                                        .text_base()
                                                                        .text_color(BLUE),
                                                                    )
                                                                    .child(icon(
                                                                        ICON_CHEVRON_RIGHT,
                                                                        16.,
                                                                        MUTED,
                                                                    )),
                                                            )
                                                    },
                                                )),
                                        ),
                                )
    .child(speech_language_group(chat))
    .child(chat.error_view())
}

fn speech_language_group(chat: Chat) -> impl IntoElement {
    view().w_full().child(chat.speech_language_menu())
}

fn lang_test_id(lang: peno_chat_presentation::speech::SpeechLanguage) -> &'static str {
    use peno_chat_presentation::speech::SpeechLanguage::*;
    match lang {
        System => "voice-lang-option-auto",
        ChineseSimplified => "voice-lang-option-zh-CN",
        ChineseTraditional => "voice-lang-option-zh-TW",
        Cantonese => "voice-lang-option-yue-CN",
        EnglishUs => "voice-lang-option-en-US",
        Japanese => "voice-lang-option-ja-JP",
        Korean => "voice-lang-option-ko-KR",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn credentials(token: &str, peer_id: &str) -> Credentials {
        Credentials {
            url: "wss://relay.example/v2/ws".into(),
            device_id: "phone-1".into(),
            token: token.into(),
            private_key: "private".into(),
            public_key: "public".into(),
            pairing_id: "pair-1".into(),
            peer_id: peer_id.into(),
            peer_key: "peer-key".into(),
            secret: "secret".into(),
            direct: Vec::new(),
            last_direct: None,
        }
    }

    #[component]
    fn FolderPicker() -> impl IntoElement {
        let routes = signal(vec![Route::Home]);
        let chat = Chat::new(routes);
        chat.devices
            .update(|d| d.add(credentials("token", "desktop")));
        let directory = move |names: Vec<String>| {
            chat.apply(
                View::Workspaces {
                    active: 1,
                    workspaces: names
                        .into_iter()
                        .enumerate()
                        .map(|(index, name)| probe::app::Workspace {
                            id: index as u64 + 1,
                            name,
                            collapsed: true,
                            sessions: vec![],
                            truncated: false,
                        })
                        .collect(),
                    agent: None,
                    agents: vec![],
                    agent_icons: BTreeMap::new(),
                    capabilities: Capabilities::default(),
                    more: false,
                },
                false,
            );
        };
        directory(vec!["Test".into(), "kiroTest".into()]);
        view()
            .flex_1()
            .child(
                nav_stack()
                    .flex_1()
                    .w_full()
                    .child(chat.home_page(routes))
                    .child(when(
                        move || routes.with(|r| r.contains(&Route::Devices)),
                        move || chat.devices_page(),
                    )),
            )
            .child(button().child(text("Many")).on_press(move || {
                directory((1..=90).map(|id| format!("Folder {id}")).collect());
            }))
            .child(
                button()
                    .child(text("Clear"))
                    .on_press(move || directory(vec![])),
            )
    }

    #[test]
    fn folders_share_label_alignment_and_only_mark_the_confirmed_choice() -> Result<(), String> {
        let mut app = nsh_testing::Headless::start(nsh_engine::EngineConfig::new(
            nsh_testing::windowed_root::<FolderPicker>(),
        ))
        .unwrap();
        app.wait_for("role:button[Test, 0 sessions]")?;
        let bounds = |s| app.screen().layout(s).unwrap().unwrap().bounds;
        let first = bounds("id:workspace-1 >> text:Test");
        let second = bounds("id:workspace-2 >> text:kiroTest");
        assert_eq!(first.origin.x, second.origin.x);
        assert!(bounds("id:workspace-2").size.height >= px(48.));
        let desktops = bounds("id:chat-devices");
        let search = bounds("id:chat-search-open");
        assert_eq!(desktops.center().y, search.center().y);
        assert!(desktops.right() <= search.origin.x && desktops.size.width >= px(44.));
        assert!(app.screen().selected("id:workspace-1")?);
        assert!(!app.screen().selected("id:workspace-2")?);
        assert!(bounds("No sessions yet").bottom() < second.origin.y);
        app.press("role:button[kiroTest, 0 sessions]")?;
        app.wait_for("text:No sessions yet >> nth=1")?;
        assert!(app.screen().enabled("id:workspace-1")?);
        assert!(app.screen().selected("id:workspace-1")?);
        app.press("id:workspace-1")?;
        app.wait_for_gone("text:No sessions yet >> nth=1", Duration::from_secs(2))?;
        app.wait_for("No sessions yet")?;
        assert!(!app.shows("Loading sessions…"));
        app.press("Clear")?;
        app.wait_for("Open a folder in the desktop app to see it here.")?;
        app.press("role:button[My desktops]")?;
        app.wait_for("id:desktop-add")
    }

    #[test]
    fn folders_follow_visual_order_for_keyboard_activation() -> Result<(), String> {
        let mut config =
            nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<FolderPicker>());
        // The headless driver tabs through buttons in the desktop idiom.
        config.environment.os = nsh_core::platform::Os::MacOs;
        config.environment.idiom = nsh_core::platform::Idiom::Desktop;
        config.environment.reduce_motion = true;
        let mut app = nsh_testing::Headless::start(config).unwrap();
        app.wait_for("role:button[kiroTest, 0 sessions]")?;
        let background = |app: &nsh_testing::Headless| {
            app.screen()
                .view_style("id:workspace-2")
                .unwrap()
                .unwrap()
                .background_color
        };
        let rest = background(&app);
        app.hover("id:workspace-2")?;
        assert_ne!(background(&app), rest);
        // Tab order: My desktops, online status card, workspace-1, workspace-2.
        app.press_key("tab")?;
        app.press_key("tab")?;
        app.press_key("tab")?;
        app.press_key("enter")?;
        app.wait_for("text:No sessions yet >> nth=1")
    }

    #[test]
    fn folders_recycle_by_id_at_large_type() -> Result<(), String> {
        let mut config =
            nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<FolderPicker>());
        config.environment.color_scheme = nsh_engine::ColorScheme::Dark;
        config.environment.locale = nsh_core::platform::Locale::parse("zh-CN").unwrap();
        config.environment.locale_settings.languages =
            nsh_core::platform::Languages::one(config.environment.locale);
        config.environment.reduce_motion = true;
        config.environment.font_scale = 1.6;
        config.clock = nsh_engine::Clock::manual(std::time::SystemTime::UNIX_EPOCH);
        config.viewport = Size::new(px(320.), px(640.));
        let mut app = nsh_testing::Headless::start(config).unwrap();
        app.wait_for("id:workspace-1 >> text:0 个会话")?;
        assert!(
            !app.screen()
                .layout("role:button[我的电脑]")?
                .unwrap()
                .clipped
        );
        app.press("Many")?;
        app.scroll("id:chat-sessions", px(10000.))?;
        app.wait_for("id:workspace-90 >> text:Folder 90")?;
        app.press("role:button[Folder 90，0 个会话]")?;
        app.scroll("id:chat-sessions", px(500.))?;
        app.wait_for("还没有会话")
    }

    #[test]
    fn legacy_saved_devices_without_alias_still_deserialize() {
        let legacy = serde_json::json!({
            "entries": [{
                "id": 7,
                "workspace": "Studio",
                "credentials": credentials("token", "peer-7"),
            }],
            "active": 7,
            "serial": 7,
        });
        let devices: Devices = serde_json::from_value(legacy).unwrap();
        assert_eq!(devices.entries[0].alias, "");
        assert_eq!(devices.entries[0].label(), "Studio");
    }

    #[test]
    fn desktop_alias_can_be_set_cleared_and_shown_on_home_title() -> Result<(), String> {
        use nsh_testing::DialogAnswer;

        #[component]
        fn AliasHarness() -> impl IntoElement {
            let routes = signal(vec![Route::Home]);
            let chat = Chat::new(routes);
            chat.devices.update(|d| {
                d.add(credentials("t1", "peer-1"));
                d.add(credentials("t2", "peer-2"));
                d.entries[0].workspace = "Test".into();
                d.entries[1].workspace = "Work".into();
            });
            chat.phase.set(Phase::Online);
            view()
                .flex_1()
                .child(
                    nav_stack()
                        .flex_1()
                        .w_full()
                        .child(chat.home_page(routes))
                        .child(when(
                            move || routes.with(|r| r.contains(&Route::Devices)),
                            move || chat.devices_page(),
                        )),
                )
                .child(
                    button()
                        .test_id("back-home-test")
                        .child(text("Back home"))
                        .on_press(move || chat.routes.set(vec![Route::Home])),
                )
        }

        let wait_dialog = |app: &mut nsh_testing::Headless| {
            for _ in 0..50 {
                if app.pending_dialog().is_some() {
                    return Ok(());
                }
                app.wait(Duration::from_millis(20))?;
            }
            Err("desktop alias dialog did not appear".to_owned())
        };

        let mut app = nsh_testing::Headless::start(nsh_engine::EngineConfig::new(
            nsh_testing::windowed_root::<AliasHarness>(),
        ))
        .map_err(|e| e.to_string())?;
        app.answer_dialogs_myself();
        app.wait_for("id:chat-home-desktop-title >> text:Work")?;

        app.press("id:chat-devices")?;
        app.wait_for("id:desktop-add")?;
        app.press("id:desktop-alias-2")?;
        wait_dialog(&mut app)?;
        app.answer_dialog(DialogAnswer::TypeAndPress {
            text: "  办公室 Mac  ".into(),
            button: "Save".into(),
        })?;
        app.wait_for("办公室 Mac")?;
        app.press("id:back-home-test")?;

        // Home title shows the alias and opens My desktops when pressed.
        app.wait_for("id:chat-home-desktop-title >> text:办公室 Mac")?;
        assert!(!app.shows("Sessions"));
        app.press("id:chat-home-desktop-title")?;
        app.wait_for("id:desktop-add")?;

        // Clearing the alias restores the workspace name on the Home title.
        app.press("id:desktop-alias-2")?;
        wait_dialog(&mut app)?;
        app.answer_dialog(DialogAnswer::TypeAndPress {
            text: "   ".into(),
            button: "Save".into(),
        })?;
        app.press("id:back-home-test")?;
        app.wait_for("id:chat-home-desktop-title >> text:Work")?;
        assert!(!app.shows("办公室 Mac"));
        Ok(())
    }

    #[test]
    fn devices_page_fits_large_type_in_dark_chinese_without_clipping() -> Result<(), String> {
        #[component]
        fn BigTypeDevices() -> impl IntoElement {
            let routes = signal(vec![Route::Devices]);
            let chat = Chat::new(routes);
            chat.devices.update(|d| {
                d.add(credentials("t1", "peer-1"));
                d.add(credentials("t2", "peer-2"));
                d.entries[0].workspace = "工作室的长项目目录名称".into();
                d.entries[0].alias = "放在客厅角落里连接显示器的主力工作站电脑".into();
            });
            view()
                .flex_1()
                .child(nav_stack().flex_1().w_full().child(chat.devices_page()))
        }

        let mut config =
            nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<BigTypeDevices>());
        config.environment.color_scheme = nsh_engine::ColorScheme::Dark;
        config.environment.locale = nsh_core::platform::Locale::parse("zh-CN").unwrap();
        config.environment.locale_settings.languages =
            nsh_core::platform::Languages::one(config.environment.locale);
        config.environment.reduce_motion = true;
        config.environment.font_scale = 1.6;
        config.clock = nsh_engine::Clock::manual(std::time::SystemTime::UNIX_EPOCH);
        config.viewport = Size::new(px(320.), px(640.));
        let mut app = nsh_testing::Headless::start(config).map_err(|e| e.to_string())?;
        app.wait_for("id:desktop-add")?;
        app.wait_for("id:chat-disconnect")?;
        assert!(!app.screen().layout("id:chat-disconnect")?.unwrap().clipped);
        for _ in 0..8 {
            if app
                .screen()
                .layout("id:desktop-alias-2")?
                .is_some_and(|l| !l.clipped)
            {
                break;
            }
            app.scroll("id:devices-scroll", px(-300.))?;
        }
        let alias = app.screen().layout("id:desktop-alias-2")?.unwrap();
        assert!(!alias.clipped);
        let select = app.screen().layout("id:desktop-2")?.unwrap();
        assert!(select.bounds.right() <= alias.bounds.origin.x + px(1.));
        Ok(())
    }

    #[test]
    fn resumed_pairing_keeps_its_preview_cache_identity() {
        let mut devices = Devices::default();
        devices.add(credentials("old-token", "desktop-1"));
        let old_key = devices.draft_key();
        devices.add(credentials("rotated-token", "desktop-1"));
        assert_eq!(devices.entries.len(), 1);
        assert_eq!(devices.draft_key(), old_key);
        assert_eq!(devices.current().unwrap().token, "rotated-token");

        devices.add(credentials("other-peer-token", "desktop-2"));
        assert_eq!(devices.entries.len(), 2);
        assert_ne!(devices.draft_key(), old_key);
    }
    #[test]
    fn direct_only_credentials_use_direct_endpoint_and_skip_relay_tokens() {
        let mut devices = Devices::default();
        let first = "ws://192.168.1.20:6769/v2/link";
        let second = "ws://192.168.1.21:6769/v2/link";
        let mut direct = Credentials {
            url: String::new(),
            device_id: "phone-1".into(),
            token: String::new(),
            private_key: "private".into(),
            public_key: "public".into(),
            pairing_id: "pair-1".into(),
            peer_id: "host-1".into(),
            peer_key: "peer-key".into(),
            secret: "secret".into(),
            direct: vec![first.into(), second.into()],
            last_direct: Some(first.into()),
        };
        devices.add(direct.clone());
        assert!(devices.relay_token("").is_none());
        let saved = devices.current().unwrap();
        assert_eq!(saved.last_direct.as_deref(), Some(first));

        direct.last_direct = Some(second.into());
        devices.replace_credentials(&direct);
        let saved = devices.current().unwrap();
        assert_eq!(saved.last_direct.as_deref(), Some(second));
        assert_eq!(devices.entries.len(), 1);
    }
}
