use super::*;

impl Chat {
    pub(in crate::chat) fn notice_id(self, session: u64) -> String {
        format!(
            "approval:{}:{session}",
            self.devices
                .with_untracked(|d| d.active.unwrap_or_default())
        )
    }

    pub(in crate::chat) fn open_devices(self) {
        dismiss_keyboard();
        self.routes.update(|routes| {
            if !routes.contains(&Route::Devices) {
                routes.push(Route::Devices);
            }
        });
    }

    pub(in crate::chat) fn devices_button(self) -> impl IntoElement {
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

    pub(in crate::chat) fn has_active_device(self) -> bool {
        self.devices
            .with(|d| d.entries.iter().any(|e| Some(e.id) == d.active))
    }

    pub(in crate::chat) fn has_devices(self) -> bool {
        self.devices.with(|d| !d.entries.is_empty())
    }

    pub(in crate::chat) fn active_desktop_label(self) -> String {
        self.devices.with(|d| {
            d.entries
                .iter()
                .find(|entry| Some(entry.id) == d.active)
                .map(|entry| entry.label())
                .unwrap_or_else(|| tr("Desktop", "电脑").to_owned())
        })
    }

    pub(in crate::chat) fn device_count(self) -> usize {
        self.devices.with(|d| d.entries.len())
    }

    #[cfg(test)]
    pub(in crate::chat) fn desktop_card(self, entry: ReadSignal<Device>) -> impl IntoElement {
        let id = entry.with_untracked(|entry| entry.id);
        let active = move || self.devices.with(|d| d.active == Some(id));
        let online = move || active() && self.phase.get() == Phase::Online;
        let label = move || entry.with(Device::label);
        let latency = move || if online() { self.latency.get() } else { None };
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
        let full_detail = move || match latency() {
            Some(ms) => format!("{} · {ms} ms", detail()),
            None => detail(),
        };
        let select = row_control(&format!("desktop-{id}"))
            .accessibility_label(move || {
                Some(if active() {
                    format!(
                        "{} · {} · {}",
                        label(),
                        i18n::current_desktop(),
                        full_detail()
                    )
                    .into()
                } else {
                    format!("{} · {}", label(), full_detail()).into()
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
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .child(
                                text(detail)
                                    .text_sm()
                                    .text_color(move || if online() { GREEN } else { MUTED }),
                            )
                            .child(when(
                                move || latency().is_some(),
                                move || {
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .child(text(" · ").text_sm().text_color(move || {
                                            if online() { GREEN } else { MUTED }
                                        }))
                                        .child(
                                            text(move || {
                                                latency()
                                                    .map(|ms| format!("{ms} ms"))
                                                    .unwrap_or_default()
                                            })
                                            .test_id(&format!("desktop-latency-{id}"))
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(move || {
                                                latency().map(latency_color).unwrap_or(MUTED)
                                            }),
                                        )
                                },
                            )),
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

    #[cfg(test)]
    pub(in crate::chat) fn unpair_footer(self) -> impl IntoElement {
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

    #[cfg(test)]
    pub(crate) fn devices_page(self) -> NavPage {
        header_style(
            nav_page()
                .title(i18n::my_desktops)
                .on_dismiss(move || self.routes.update(|r| r.retain(|v| *v != Route::Devices))),
        )
        .child(self.devices_content())
    }

    /// The devices screen's content, kept for Rust layout tests.
    #[cfg(test)]
    pub(crate) fn devices_content(self) -> impl IntoElement {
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
            .child(speech_language_sheet(self))
            .child(self.add_desktop_sheet())
    }
}

#[cfg(test)]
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
pub(in crate::chat) fn speech_language_sheet(chat: Chat) -> impl IntoElement {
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
                .min_h(px(64.))
                .px_4()
                .py_3()
                .mb_1()
                .rounded(px(14.))
                .flex_row()
                .items_center()
                .gap_3()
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
    crate::ui::sheet::surface()
        .test_id("voice-lang-menu")
        .open(move || Some(open.get()))
        .on_open_change(move |event: &SheetEvent| {
            if let SheetEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .accessibility_label(i18n::voice_language_title())
        .child(
            crate::ui::sheet::body()
                .max_h(|| px((window().height.0 - safe_area().top.0 - 12.).max(0.)))
                .child(crate::ui::sheet::heading(
                    i18n::voice_language_title(),
                    "voice-lang-close",
                    move || open.set(false),
                ))
                .child(scroll().w_full().flex_shrink(1.).min_h_0().child(options)),
        )
}

#[cfg(test)]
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

#[cfg(test)]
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

#[cfg(test)]
fn device_name_row(chat: Chat) -> impl IntoElement {
    row_control("device-name-row")
        .w_full()
        .min_h(px(64.))
        .px_4()
        .py_3()
        .gap_4()
        .accessibility_label(move || {
            Some(i18n::device_name_label(&chat.device_display_name()).into())
        })
        .on_press(move || chat.rename_device_name())
        .child(icon(ui::ICON_PHONE, 20., INK))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_x_2()
                .style_when(|| font_scale() > 1.3, |s| s.flex_col().items_start())
                .child(
                    text(i18n::device_name_title)
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(INK),
                )
                .child(
                    text(move || chat.device_display_name())
                        .test_id("device-name-value")
                        .text_sm()
                        .text_color(MUTED),
                ),
        )
        .child(icon(ICON_CHEVRON_RIGHT, 18., MUTED))
}

#[cfg(test)]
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
            tr("This phone", "本机"),
            device_name_row(chat),
        ))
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

pub(in crate::chat) fn mobile_version() -> String {
    let manifest = serde_json::from_str::<serde_json::Value>(include_str!("../../../nsh.json"))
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

#[cfg(test)]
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
            view().w_full().child(divider()).child(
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
                            .child(text(i18n::check_updates_hint).text_sm().text_color(MUTED)),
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
fn latency_color(ms: u32) -> AdaptiveColor {
    use peno_chat_presentation::latency::{LatencyQuality, latency_quality};
    match latency_quality(ms) {
        LatencyQuality::Good => GREEN,
        LatencyQuality::Fair => AMBER,
        LatencyQuality::Poor => RED,
    }
}
