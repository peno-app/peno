use super::*;
use serde::{Deserialize, Serialize};

const KEY: &str = "desktops_v2";
#[cfg(target_os = "ios")]
const ACCOUNT: &str = "desktop_keychain_account";
#[cfg(target_os = "ios")]
const SERVICE: &str = "app.peno.mobile.pairings";

#[derive(Clone, PartialEq, Default, Serialize, Deserialize)]
pub(super) struct Devices {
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
    credentials: Credentials,
}

pub(super) enum Target {
    Desktop(u64),
    Add(Option<probe::PairLink>),
}

impl Devices {
    pub(super) fn load() -> Self {
        let locked = || Self {
            locked: true,
            ..Self::default()
        };
        #[cfg(target_os = "ios")]
        if let Some(account) = Storage::get_item(ACCOUNT) {
            return security_framework::passwords::get_generic_password(SERVICE, &account)
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_else(locked);
        }
        if let Some(text) = Storage::get_item(KEY) {
            let devices: Self = serde_json::from_str(&text).unwrap_or_else(|_| locked());
            #[cfg(target_os = "ios")]
            if !devices.locked && devices.save() {
                Storage::remove_item(KEY);
            }
            return devices;
        }
        let mut devices = Self::default();
        if let Some(credentials) = load_link() {
            devices.add(credentials);
            if let Some(text) = Storage::get_item(DRAFTS_KEY)
                && Storage::set_item(devices.draft_key().unwrap(), text).is_err()
            {
                return devices;
            }
            if devices.save() {
                Storage::remove_item(LINK_KEY);
                Storage::remove_item(DRAFTS_KEY);
            }
        }
        devices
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
            credentials,
        });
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

    fn persist_devices(self) {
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

    pub(super) fn forget_active(self) {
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
            Storage::remove_item(LINK_KEY);
            Storage::remove_item(DRAFTS_KEY);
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
        if let Some(key) = self.devices.with_untracked(Devices::draft_key) {
            let files = self.file_drafts.replace(HashMap::new());
            self.parked_files.with(|all| all.insert(key, files));
        }
        self.reset_view();
        self.routes.set(vec![Route::Home]);
        self.commands.replace(None);
        self.cancel.replace(None);
        self.pending.set(false);
        self.reconnect.set(None);
        self.clear_diag();
        self.invitation.set(String::new());
        self.error.set(String::new());
        self.phase.set(Phase::Offline);
        self.devices.update(|d| {
            d.active = match target {
                Target::Desktop(id) => Some(id),
                Target::Add(_) => None,
            }
        });
        self.persist_devices();
        let saved = self.devices.with_untracked(Devices::current);
        self.address.set(
            saved
                .as_ref()
                .map(|c| c.url.clone())
                .unwrap_or_else(probe::default_url),
        );
        self.saved.replace(saved);
        if let Some(key) = self.devices.with_untracked(Devices::draft_key) {
            self.previews.restore(Some(key.clone()));
            self.drafts.replace(load_drafts(&key));
            self.file_drafts.replace(
                self.parked_files
                    .with(|all| all.remove(&key).unwrap_or_default()),
            );
            self.resume();
        } else if let Target::Add(Some(link)) = target {
            self.accept_link(link);
        }
        true
    }

    pub(super) fn offer_pairing(self, link: probe::PairLink) {
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(tr("Connect another desktop?", "连接另一台电脑？"))
                    .description(format!(
                        "{}\n{}",
                        link.relay,
                        tr(
                            "Your current pairing will be saved.",
                            "当前电脑的配对将保留。"
                        )
                    ))
                    .cancel("cancel", tr("Cancel", "取消"))
                    .action("add", tr("Connect", "连接"))
                    .show()
                    .await;
                if answer.is_ok_and(|v| v.action.as_deref() == Some("add")) {
                    self.switch(Target::Add(Some(link)));
                }
            })
        });
    }

    pub(super) fn confirm_forget(self) {
        let active = self.devices.with_untracked(|d| d.active);
        self.owner.run(|| spawn(async move {
            let answer = alert_dialog().title(tr("Unpair desktop?", "解除桌面配对？"))
                .description(tr("This removes its drafts from this phone. You’ll need a new invitation to reconnect. Desktop sessions are not deleted.", "此电脑的手机草稿将被移除，重新连接需要新邀请。桌面会话不会删除。"))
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

    pub(super) fn devices_button(self) -> impl IntoElement {
        button()
            .test_id("chat-devices")
            .accessibility_label(i18n::my_desktops())
            .w_full()
            .min_h_12()
            .flex_row()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded_2xl()
            .bg(PANEL)
            .active(|s| s.opacity(0.7))
            .focus_visible(|s| s.bg(BLUE.opacity(0.12)))
            .on_press(move || self.open_devices())
            .child(
                view()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        text(i18n::my_desktops)
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(INK),
                    )
                    .child(text(i18n::switch_desktop).text_sm().text_color(MUTED)),
            )
            .child(icon(ICON_CHEVRON_RIGHT, 18., MUTED))
    }

    pub(super) fn has_devices(self) -> bool {
        self.devices.with(|d| !d.entries.is_empty())
    }

    pub(crate) fn devices_page(self) -> NavPage {
        header_style(
            nav_page()
                .title(i18n::my_desktops)
                .on_dismiss(move || self.routes.update(|r| r.retain(|v| *v != Route::Devices))),
        )
        .child(
            scroll().flex_1().w_full().child(
                view()
                    .pl_safe_area_plus(px(16.))
                    .pr_safe_area_plus(px(16.))
                    .pt_4()
                    .pb_safe_area_plus(px(16.))
                    .gap_4()
                    .child(view().bg(PANEL).rounded_2xl().child(each(
                        move || self.devices.with(|d| d.entries.clone()),
                        |e: &Device| e.id,
                        move |entry, _| {
                            let id = entry.get_untracked().id;
                            let active = move || self.devices.with(|d| d.active == Some(id));
                            button()
                                .test_id(&format!("desktop-{id}"))
                                .min_h_12()
                                .p_4()
                                .gap_1()
                                .rounded_2xl()
                                .selected(active)
                                .disabled(move || self.pending.get())
                                .active(|s| s.bg(BLUE.opacity(0.1)))
                                .focus_visible(|s| s.bg(BLUE.opacity(0.12)))
                                .on_press(move || {
                                    if active() {
                                        self.routes.set(vec![Route::Home]);
                                    } else {
                                        self.switch(Target::Desktop(id));
                                    }
                                })
                                .child(
                                    text(move || {
                                        entry.with(|e| {
                                            if e.workspace.is_empty() {
                                                format!("{} {id}", tr("Desktop", "电脑"))
                                            } else {
                                                e.workspace.clone()
                                            }
                                        })
                                    })
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(INK),
                                )
                                .child(
                                    text(move || entry.with(|e| e.credentials.url.clone()))
                                        .text_sm()
                                        .text_color(MUTED)
                                        .selectable(false),
                                )
                                .child(
                                    text(move || {
                                        let relay = if entry
                                            .with(|e| e.credentials.url == probe::OFFICIAL_URL)
                                        {
                                            tr("Official relay", "官方中继")
                                        } else {
                                            tr("Self-hosted relay", "自托管中继")
                                        };
                                        let status = if !active() {
                                            tr("Connect", "连接")
                                        } else if self.phase.get() == Phase::Online {
                                            tr("Connected", "已连接")
                                        } else {
                                            tr("Reconnecting…", "正在重连…")
                                        };
                                        format!("{relay} · {status}")
                                    })
                                    .text_sm()
                                    .text_color(move || if active() { GREEN } else { BLUE }),
                                )
                        },
                    )))
                    .child(action(
                        "desktop-add",
                        || tr("Add desktop", "添加电脑"),
                        move || self.switch(Target::Add(None)),
                    ))
                    .child(
                        view()
                            .bg(PANEL)
                            .rounded_2xl()
                            .p_4()
                            .gap_2()
                            .child(
                                text(|| tr("Approval notifications", "审批通知"))
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(INK),
                            )
                            .child(
                                text(move || crate::i18n::notifications(self.permission.get()))
                                    .text_sm()
                                    .text_color(MUTED),
                            )
                            .child(
                                text(move || {
                                    crate::i18n::push_status(
                                        self.relay_push.get(),
                                        self.registered.get(),
                                    )
                                })
                                .text_sm()
                                .text_color(MUTED),
                            )
                            .child(when(
                                move || self.permission.get() == NotificationPermission::Default,
                                move || {
                                    link(
                                        "enable-notices",
                                        || tr("Enable notifications", "开启通知"),
                                        move || self.check_permission(true),
                                    )
                                },
                            ))
                            .child(when(
                                move || self.settings_available.get(),
                                move || {
                                    link(
                                        "notification-settings",
                                        || tr("Open system settings", "打开系统设置"),
                                        move || {
                                            spawn(async move {
                                                let _ = open_app_settings().await;
                                            });
                                        },
                                    )
                                },
                            )),
                    )
                    .child(when(
                        move || self.devices.with(|d| d.active.is_some()),
                        move || {
                            button()
                                .test_id("chat-disconnect")
                                .min_h_12()
                                .justify_center()
                                .items_center()
                                .disabled(move || self.pending.get())
                                .active(|s| s.opacity(0.65))
                                .on_press(move || self.confirm_forget())
                                .child(
                                    text(|| tr("Unpair current desktop", "解除当前电脑配对"))
                                        .text_base()
                                        .text_color(RED),
                                )
                        },
                    ))
                    .child(self.error_view()),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn credentials(token: &str, peer_id: &str) -> Credentials {
        Credentials {
            url: "wss://relay.example/v1/ws".into(),
            device_id: "phone-1".into(),
            token: token.into(),
            private_key: "private".into(),
            public_key: "public".into(),
            pairing_id: "pair-1".into(),
            peer_id: peer_id.into(),
            peer_key: "peer-key".into(),
            secret: "secret".into(),
        }
    }

    #[component]
    fn FolderPicker() -> impl IntoElement {
        let routes = signal(vec![Route::Home]);
        let chat = Chat::new(signal(String::new()), routes);
        chat.devices
            .update(|d| d.add(credentials("token", "desktop")));
        chat.phase.set(Phase::Online);
        chat.active_workspace.set(1);
        chat.workspace_expanded.set(HashSet::from([1]));
        chat.workspace_sessions
            .set(HashMap::from([(1, WorkspacePage::default())]));
        chat.workspace.set("Test".into());
        chat.workspaces.set(vec![
            probe::app::Workspace {
                id: 1,
                name: "Test".into(),
                collapsed: Some(false),
            },
            probe::app::Workspace {
                id: 2,
                name: "kiroTest".into(),
                collapsed: Some(true),
            },
        ]);
        let (tx, mut rx) = mpsc::channel(1);
        chat.commands.replace(Some(tx));
        let sent = signal(String::new());
        spawn(async move {
            while let Some(command) = rx.recv().await {
                match command {
                    Command::WorkspaceSessions { workspace } => {
                        sent.set(format!("Loading {workspace}"))
                    }
                    _ => panic!("unexpected command"),
                }
            }
        });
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
            .child(text(move || sent.get()))
            .child(button().child(text("Many")).on_press(move || {
                chat.workspaces.set(
                    (1..=90)
                        .map(|id| probe::app::Workspace {
                            id,
                            name: format!("Folder {id}"),
                            collapsed: Some(true),
                        })
                        .collect(),
                );
            }))
            .child(button().child(text("Clear")).on_press(move || {
                chat.workspaces.set(vec![]);
                chat.pending.set(false);
            }))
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
        app.press("role:button[kiroTest]")?;
        app.wait_for("Loading 2")?;
        assert!(app.screen().enabled("id:workspace-1")?);
        assert!(app.screen().selected("id:workspace-1")?);
        app.press("id:workspace-1")?;
        app.wait_for_gone("No sessions yet", Duration::from_secs(2))?;
        app.wait_for("Loading sessions…")?;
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
        app.wait_for("role:button[kiroTest]")?;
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
        app.press_key("tab")?;
        app.press_key("tab")?;
        app.press_key("enter")?;
        app.wait_for("Loading 2")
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
        app.press("role:button[Folder 90]")?;
        app.wait_for("Loading 90")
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
}
