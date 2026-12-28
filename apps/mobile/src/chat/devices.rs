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

use crate::ui::{self, ActionStyle, action_button, icon_control, row_control};
const ICON_BELL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/></svg>"#;
const ICON_UPDATE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 1 1-2.64-6.36"/><path d="M21 3v6h-6"/><path d="M12 8v8m-3-3 3 3 3-3"/></svg>"#;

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
    // The old connection must finish before a newly paired link takes over its cancel handle.
    Paired(Box<(probe::Phone, Credentials)>),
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

    fn alias_edit_button(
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
        match target {
            Target::Desktop(id) => {
                self.devices.update(|d| d.active = Some(id));
                self.persist_devices();
                self.saved
                    .replace(self.devices.with_untracked(Devices::current));
                self.restore_drafts_only();
                self.resume();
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

    fn park_active_drafts(self) {
        if let Some(key) = self.devices.with_untracked(Devices::draft_key) {
            let files = self.file_drafts.replace(HashMap::new());
            self.parked_files.with(|all| all.insert(key, files));
        }
    }

    pub(super) fn restore_drafts_only(self) {
        if let Some(key) = self.devices.with_untracked(Devices::draft_key) {
            self.previews.restore(Some(key.clone()));
            self.drafts.replace(load_drafts(&key));
            self.file_drafts.replace(
                self.parked_files
                    .with(|all| all.remove(&key).unwrap_or_default()),
            );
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

    fn select_desktop(self, id: u64, next: String) {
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

    pub(super) fn devices_button(self) -> impl IntoElement {
        icon_control("chat-devices")
            .h(px(56.))
            .accessibility_label(i18n::my_desktops())
            .accessibility_hint(move || {
                Some(if self.has_devices() {
                    i18n::saved_desktops_hint(self.device_count()).into()
                } else {
                    i18n::switch_desktop().into()
                })
            })
            .disabled(move || !matches!(self.phase.get(), Phase::Offline | Phase::Reconnecting))
            .on_press(move || self.open_devices())
            .child(
                when(
                    move || self.phase.get() == Phase::Reconnecting,
                    || icon(ui::ICON_BACK, 24., INK),
                )
                .otherwise(|| icon(ui::ICON_MONITOR, 22., INK)),
            )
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

    fn desktop_card(self, entry: ReadSignal<Device>) -> impl IntoElement {
        let id = entry.with_untracked(|entry| entry.id);
        let active = move || self.devices.with(|d| d.active == Some(id));
        let online = move || active() && self.phase.get() == Phase::Online;
        let label = move || entry.with(Device::label);
        let detail = move || {
            let route = if online() && self.transport.get() == Some(probe::link::Transport::Direct)
            {
                i18n::connection_route_label("")
            } else {
                entry.with(|e| i18n::connection_route_label(&e.credentials.url))
            };
            let status = if online() {
                tr("Connected", "已连接")
            } else if active() && self.phase.get() == Phase::Reconnecting {
                tr("Reconnecting…", "正在重连…")
            } else {
                tr("Not connected", "未连接")
            };
            format!("{route} · {status}")
        };
        let select = row_control(&format!("desktop-{id}"))
            .accessibility_label(move || {
                Some(if active() {
                    format!("{} · {} · {}", label(), i18n::current_desktop(), detail()).into()
                } else {
                    format!("{} · {}", label(), detail()).into()
                })
            })
            .flex_1()
            .min_w_0()
            .min_h(px(85.))
            .pl(px(14.))
            .pr_1()
            .py_3()
            .gap(px(14.))
            .style_when(|| font_scale() > 1.3, |s| s.pl_2().gap_2())
            .selected(active)
            .disabled(move || self.pending.get() || self.picking.get())
            .on_press(move || self.select_desktop(id, label()))
            .child(
                view()
                    .accessibility_elements_hidden(true)
                    .size(px(42.))
                    .flex_none()
                    .rounded_xl()
                    .items_center()
                    .justify_center()
                    .bg(move || if active() { ACCENT_TINT } else { QUIET })
                    .child(icon(ui::ICON_MONITOR, 22., move || {
                        if active() { BLUE } else { MUTED }
                    })),
            )
            .child(
                view()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        text(label)
                            .text_base()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(INK)
                            .number_of_lines(2),
                    )
                    .child(
                        text(detail)
                            .text_sm()
                            .text_color(move || if online() { GREEN } else { MUTED }),
                    ),
            );
        view()
            .w_full()
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .pr_4()
                    .child(select)
                    .child(self.alias_edit_button(id, label))
                    .child(
                        view()
                            .flex_none()
                            .accessibility_elements_hidden(true)
                            .child(
                                when(active, || icon(ui::ICON_CHECK, 18., MUTED))
                                    .otherwise(|| icon(ICON_CHEVRON_RIGHT, 18., MUTED)),
                            ),
                    ),
            )
            .child(
                view()
                    .h(px(1.))
                    .ms(px(68.))
                    .me_4()
                    .bg(BORDER)
                    .style_when(|| font_scale() > 1.3, |s| s.ms(px(56.))),
            )
    }

    fn unpair_footer(self) -> impl IntoElement {
        when(
            move || self.has_active_device(),
            move || {
                view()
                    .w_full()
                    .flex_none()
                    .max_w(px(620.))
                    .bg(PAPER)
                    .pl_safe_area_plus(px(20.))
                    .pr_safe_area_plus(px(20.))
                    .pb_safe_area_plus(px(16.))
                    .child(view().h(px(1.)).bg(BORDER).mb_4())
                    .child(
                        action_button(
                            "chat-disconnect",
                            || tr("Unpair current desktop…", "解除当前电脑配对…"),
                            Some(ui::ICON_UNPAIR),
                            || ActionStyle::Danger,
                        )
                        .accessibility_label(tr("Unpair current desktop", "解除当前电脑配对"))
                        .disabled(move || self.pending.get())
                        .on_press(move || self.confirm_forget()),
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
                .child(self.unpair_footer())
                .child(speech_language_sheet(self)),
        )
        .child(self.add_desktop_sheet())
    }
}

fn speech_language_row(chat: Chat) -> impl IntoElement {
    use peno_chat_presentation::speech::SpeechLanguage;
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
    let trigger = row_control("voice-lang-row")
        .w_full()
        .min_h(px(56.))
        .rounded_xl()
        .px_4()
        .py_2()
        .gap_4()
        .accessibility_label(move || {
            Some(format!("{} · {}", i18n::voice_language_title(), current_label()).into())
        })
        .style_when(open, |s| s.bg(QUIET))
        .child(icon(voice::ICON_MIC, 20., INK))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_x_2()
                .style_when(|| font_scale() > 1.2, |s| s.flex_col().items_start())
                .child(
                    text(i18n::voice_language_title)
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(INK),
                )
                .child(text(current_label).text_sm().text_color(MUTED)),
        )
        .child(icon(ICON_CHEVRON_RIGHT, 18., MUTED));
    trigger
        .has_popup(true)
        .expanded(move || Some(open.get()))
        .on_press(move || open.set(true))
}

// Keep the sheet outside the settings scroll view, just like the Add desktop dialog.
fn speech_language_sheet(chat: Chat) -> impl IntoElement {
    use peno_chat_presentation::speech::{SPEECH_LANGUAGE_OPTIONS, SpeechLanguage};
    let open = chat.voice_lang_sheet_open;
    let options = nsh_base::radio_group()
        .w_full()
        .accessibility_label(i18n::voice_language_title())
        .children(SPEECH_LANGUAGE_OPTIONS.iter().copied().map(move |lang| {
            let selected = move || chat.voice_lang.get() == lang;
            let label = move || {
                if i18n::chinese() {
                    lang.label_zh()
                } else {
                    lang.label_en()
                }
            };
            nsh_base::radio()
                .test_id(lang_test_id(lang))
                .checked(selected)
                .accessibility_label(move || Some(SharedString::from(label())))
                .on_change(move |_: &bool| {
                    chat.set_voice_language(lang);
                    open.set(false);
                })
                .w_full()
                .min_h(px(52.))
                .px_4()
                .py_2()
                .mb_1()
                .rounded_xl()
                .flex_row()
                .items_center()
                .gap_2()
                .transition_colors()
                .duration(ui::feedback_ms)
                .ease_out()
                .hover(|s| s.bg(QUIET))
                .active(|s| s.bg(OUTLINE))
                .checked_style(|s| s.bg(ACCENT_TINT))
                .focus_visible(|s| s.outline(px(2.)).outline_color(FOCUS))
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .child(text(label).text_base().text_color(INK))
                        .when(lang == SpeechLanguage::System, |s| {
                            s.child(
                                text(crate::speech_prefs::system_language_tag)
                                    .text_sm()
                                    .text_color(MUTED),
                            )
                        }),
                )
                .child(when(selected, || icon(ui::ICON_CHECK, 20., BLUE)))
        }));
    sheet()
        .test_id("voice-lang-menu")
        .open(move || Some(open.get()))
        .on_open_change(move |event: &SheetEvent| {
            if let SheetEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .accessibility_label(i18n::voice_language_title())
        .close_on_swipe(true)
        .backdrop_style(|s| s.bg(VIEWER.opacity(0.46)))
        .child(
            controls::sheet_body()
                .max_h(|| px((window().height.0 - safe_area().top.0 - 12.).max(0.)))
                .child(controls::sheet_heading(
                    i18n::voice_language_title(),
                    "voice-lang-close",
                    open,
                    false,
                ))
                .child(scroll().w_full().flex_shrink(1.).min_h_0().child(options)),
        )
}

fn settings_group(title: &'static str, rows: impl IntoElement) -> impl IntoElement {
    view()
        .w_full()
        .gap_3()
        .child(
            text(title)
                .role(AccessibilityRole::Header)
                .px_1()
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(INK),
        )
        .child(
            view()
                .w_full()
                .bg(SOFT)
                .rounded_2xl()
                .overflow_hidden()
                .border_1()
                .border_color(BORDER)
                .child(rows),
        )
}

fn notification_rows(chat: Chat) -> impl IntoElement {
    let divider = || view().h(px(1.)).ms(px(52.)).me_4().bg(BORDER);
    view()
        .w_full()
        .child(
            view()
                .min_h(px(64.))
                .px_4()
                .py_3()
                .flex_row()
                .items_center()
                .gap_4()
                .child(icon(ICON_BELL, 20., INK))
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .flex_row()
                        .flex_wrap()
                        .justify_between()
                        .gap_x_2()
                        .items_center()
                        .style_when(|| font_scale() > 1.3, |s| s.flex_col().items_start())
                        .child(
                            text(|| tr("Notifications", "通知"))
                                .text_base()
                                .text_color(INK)
                                .font_weight(FontWeight::MEDIUM),
                        )
                        .child(
                            text(move || i18n::notifications(chat.permission.get()))
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || match chat.permission.get() {
                                    NotificationPermission::Granted => GREEN,
                                    NotificationPermission::Denied => RED,
                                    _ => MUTED,
                                }),
                        ),
                ),
        )
        .child(when(
            move || chat.permission.get() == NotificationPermission::Default,
            move || {
                view().child(divider()).child(
                    row_control("enable-notices")
                        .pl(px(52.))
                        .pr_4()
                        .py_2()
                        .on_press(move || chat.check_permission(true))
                        .child(
                            text(|| tr("Enable notifications", "开启通知"))
                                .flex_1()
                                .min_w_0()
                                .text_base()
                                .text_color(BLUE),
                        ),
                )
            },
        ))
        .child(when(chat.settings_available, move || {
            view().child(divider()).child(
                row_control("notification-settings")
                    .min_h(px(60.))
                    .px_4()
                    .py_2()
                    .gap_4()
                    .on_press(|| {
                        spawn(async {
                            let _ = open_app_settings().await;
                        });
                    })
                    .child(icon(ui::ICON_SETTINGS, 20., INK))
                    .child(
                        text(i18n::open_system_settings)
                            .flex_1()
                            .min_w_0()
                            .text_base()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(INK),
                    )
                    .child(icon(ui::ICON_EXTERNAL, 18., MUTED)),
            )
        }))
}

fn devices_list_content(chat: Chat) -> impl IntoElement {
    let computers = view()
        .w_full()
        .child(each(
            move || chat.devices.with(|d| d.entries.clone()),
            |e: &Device| e.id,
            move |entry, _| chat.desktop_card(entry),
        ))
        .child(
            row_control("desktop-add")
                .w_full()
                .min_h(px(60.))
                .px_4()
                .py_2()
                .gap_3()
                .disabled(move || chat.pending.get() || chat.picking.get())
                .on_press(move || chat.open_add())
                .child(
                    view()
                        .w_10()
                        .items_center()
                        .child(icon(ICON_PLUS, 22., BLUE)),
                )
                .child(
                    text(|| tr("Add desktop…", "添加电脑…"))
                        .flex_1()
                        .min_w_0()
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(BLUE),
                ),
        );
    view()
        .w_full()
        .gap_6()
        .pl_safe_area_plus(px(18.))
        .pr_safe_area_plus(px(18.))
        .pt_6()
        .pb(move || {
            if chat.has_active_device() {
                px(12.)
            } else {
                safe_area().bottom + px(24.)
            }
        })
        .child(settings_group(
            tr("Paired computers", "已配对的电脑"),
            computers,
        ))
        .child(
            view()
                .gap_3()
                .child(settings_group(
                    tr("Approval notifications", "审批通知"),
                    notification_rows(chat),
                ))
                .child(
                    text(move || i18n::notification_help(chat.permission.get()))
                        .px_1()
                        .text_sm()
                        .text_color(MUTED),
                )
                .child(when(
                    move || chat.has_active_device(),
                    move || {
                        text(move || {
                            i18n::push_status(
                                chat.relay_push.get(),
                                chat.registered.get(),
                                chat.saved
                                    .with(|saved| saved.as_ref().is_some_and(|c| c.url.is_empty())),
                            )
                        })
                        .px_1()
                        .text_sm()
                        .text_color(MUTED)
                    },
                )),
        )
        .child(speech_language_row(chat))
        .child(settings_group(i18n::about_title(), about_rows()))
        .child(chat.error_view())
}

fn mobile_version() -> String {
    let manifest = serde_json::from_str::<serde_json::Value>(include_str!("../../nsh.json"))
        .unwrap_or_default();
    let info = app_info();
    let version = info
        .as_ref()
        .and_then(|info| info.version.clone())
        .or_else(|| manifest["version"].as_str().map(str::to_owned))
        .unwrap_or_default();
    let build = info
        .and_then(|info| info.build)
        .or_else(|| manifest["build"].as_u64());
    i18n::version_label(&version, build)
}

fn about_rows() -> impl IntoElement {
    let version = mobile_version();
    let divider = || view().h(px(1.)).ms(px(52.)).me_4().bg(BORDER);
    view()
        .w_full()
        .child(
            view()
                .test_id("about-version")
                .min_h(px(60.))
                .px_4()
                .py_3()
                .flex_row()
                .items_center()
                .gap_4()
                .child(icon(ICON_UPDATE, 20., INK))
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .child(
                            text(i18n::about_title)
                                .text_base()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(INK),
                        )
                        .child(text(version).text_sm().text_color(MUTED)),
                ),
        )
        .child(when(cfg!(target_os = "android"), move || {
            view()
                .w_full()
                .child(divider())
                .child(
                    row_control("update-check")
                        .w_full()
                        .min_h(px(60.))
                        .px_4()
                        .py_3()
                        .gap_4()
                        .on_press(move || {
                            spawn(nsh_core::runtime::prompt_for_update(
                                nsh_core::runtime::UpdatePromptOptions::default(),
                            ));
                        })
                        .child(icon(ICON_UPDATE, 20., BLUE))
                        .child(
                            view()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    text(i18n::check_updates)
                                        .text_base()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(BLUE),
                                )
                                .child(
                                    text(i18n::check_updates_hint)
                                        .text_sm()
                                        .text_color(MUTED),
                                ),
                        ),
                )
        }))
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
        let desktops = bounds("id:chat-online-status");
        let search = bounds("id:chat-search-open");
        assert!(search.bottom() <= desktops.origin.y);
        assert!(desktops.size.height >= px(82.));
        assert!(desktops.bottom() <= first.origin.y);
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
        app.press("id:chat-devices")?;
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
        // The in-page search control is now in the same keyboard order as the
        // desktop switcher and workspace disclosures. New session is disabled.
        for _ in 0..5 {
            app.press_key("tab")?;
        }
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
        app.wait_for("text:Work")?;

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

        // The desktop switcher now carries the alias below the Sessions heading.
        app.wait_for("text:办公室 Mac")?;
        assert!(!app.screen().matches("text:Work")?);
        app.press("id:chat-online-status")?;
        app.wait_for("id:desktop-add")?;

        // Clearing the alias restores the workspace name on the Home title.
        app.press("id:desktop-alias-2")?;
        wait_dialog(&mut app)?;
        app.answer_dialog(DialogAnswer::TypeAndPress {
            text: "   ".into(),
            button: "Save".into(),
        })?;
        app.press("id:back-home-test")?;
        app.wait_for("text:Work")?;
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
