//! Mobile sharing UI. The daemon owns the relay host, pairing and session
//! dispatch; this window connects over local IPC for pairing controls and
//! status updates.

use super::{
    CARD_RADIUS, PENCIL_ICON, PHONE_ICON, action_button, control_icon, palette, qr, section_title,
    settings_input,
};
use crate::host_info::HostInfo;
use crate::i18n::{tr, tr_ago, tr_count};
use crate::state::{MobileSettingsFile, RelayLine, RelaySelection, RouteInputError, Store};
use crate::ui::controls::{Button, ButtonTone, CHECK_ICON, ControlSize, IconButton};
use nsh_base::theme;
use nsh_core::prelude::*;
use peno_daemon::local::{
    DesktopMessage, DeviceInfo, DevicePhase, DeviceState, HostStatus, ServerMessage,
    connect_or_spawn_in, send_line,
};
use peno_link::Failure;
use std::path::PathBuf;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::sync::mpsc;

mod bridge;
mod device;

use device::*;

#[derive(Clone, PartialEq)]
enum Phase {
    Off,
    Connecting,
    Invite,
    Copied,
    CopyFailed,
    Verify(String),
    Confirmed,
    Failed(Failure),
}

enum BridgeCommand {
    Begin { address: String },
    Confirm,
    Forget,
    ForgetDevice { link_id: u64 },
    SetAlias { link_id: u64, alias: Option<String> },
    SetHostName { name: Option<String> },
    RetryDevice { link_id: u64 },
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

#[derive(Clone, Copy)]
pub(crate) struct Share {
    owner: Owner,
    phase: Signal<Phase>,
    pub(super) relay_lines: Signal<Vec<RelayLine>>,
    pub(super) selected_relay: Signal<RelaySelection>,
    pub(super) device_name: Signal<Option<String>>,
    pub(super) host_info: Signal<HostInfo>,
    settings_dir: Stored<PathBuf>,
    devices: Signal<Vec<DeviceInfo>>,
    now_ms: Signal<i64>,
    ticket: Stored<String>,
    invitation_received: Signal<Option<std::time::Instant>>,
    bridge: Stored<Option<mpsc::UnboundedSender<BridgeCommand>>>,
    started: Stored<bool>,
    ticker_started: Stored<bool>,
}

impl Share {
    fn start_button(self, store: Store) -> impl IntoElement {
        const QR_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3h6v6H3zM15 3h6v6h-6zM3 15h6v6H3zM15 15v3h3v3m3-6v1m-7 5h.2m6.8 0h.1"/></svg>"#;
        action_button(
            "share-start",
            move || tr("Generate pairing code", "生成配对码"),
            QR_ICON,
            194.0,
            true,
            move || self.start(store),
        )
    }

    fn cancel_button(self) -> impl IntoElement {
        action_button(
            "share-stop",
            move || tr("Cancel", "取消"),
            "",
            90.0,
            false,
            move || self.stop(),
        )
    }

    fn status_text(self, store: Store) -> impl IntoElement {
        text(move || self.status(store))
            .test_id("share-status")
            .text_sm()
            .line_height(px(21.0))
            .text_color(move || theme().muted_foreground)
    }

    fn scan_panel(self, store: Store) -> impl IntoElement {
        const COPY_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10 8h9q2 0 2 2v9q0 2-2 2h-9q-2 0-2-2v-9q0-2 2-2ZM15 4q0-2-2-2H5Q3 2 3 4v10q0 2 2 2"/></svg>"#;
        let scan_label = move || match self.phase.get() {
            Phase::Copied => tr("Pairing code copied", "配对码已复制"),
            Phase::CopyFailed => tr("Copy blocked", "复制被拦截"),
            _ => tr("Waiting for scan", "等待手机扫码"),
        };
        let scan_color = move || match self.phase.get() {
            Phase::Copied => palette::success_color(),
            Phase::CopyFailed => theme().destructive,
            _ => theme().foreground,
        };
        view()
            .w_full()
            .min_h(px(192.0))
            .flex_row()
            .items_center()
            .gap_6()
            .child(dynamic(move || {
                let _ = self.invitation_received.get();
                qr::panel(&self.ticket.get(), "share-qr")
            }))
            .child(
                view()
                    .flex_1()
                    .min_w_0()
                    .gap(px(18.0))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .text_color(scan_color)
                            .child(control_icon(palette::signal_icon(), 19.0))
                            .child(
                                text(scan_label)
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD),
                            ),
                    )
                    .child(self.status_text(store))
                    .child(
                        view()
                            .mt_3()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(action_button(
                                "share-copy",
                                move || {
                                    if self.phase.get() == Phase::Copied {
                                        tr("Copied", "已复制")
                                    } else {
                                        tr("Copy pairing code", "复制配对码")
                                    }
                                },
                                COPY_ICON,
                                170.0,
                                true,
                                move || self.copy_invitation(),
                            ))
                            .child(self.cancel_button()),
                    ),
            )
    }

    fn verify_panel(self, store: Store) -> impl IntoElement {
        const LOCK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M6 10h12q2 0 2 2v7q0 2-2 2H6q-2 0-2-2v-7q0-2 2-2ZM7 10V7a5 5 0 0 1 10 0v3m-5 4v3"/></svg>"#;
        view()
            .w_full()
            .min_h(px(192.0))
            .justify_center()
            .gap_4()
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .text_color(move || theme().foreground)
                    .child(control_icon(LOCK_ICON, 19.0))
                    .child(section_title(
                        "Compare with your phone",
                        "请与手机上的验证码核对",
                    )),
            )
            .child(
                text(move || match self.phase.get() {
                    Phase::Verify(code) => code,
                    _ => String::new(),
                })
                .test_id("share-code")
                .font_family("monospace")
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(33.0))
                .text_color(move || theme().foreground),
            )
            .child(self.status_text(store))
            .child(
                view()
                    .flex_row()
                    .gap(px(10.0))
                    .child(action_button(
                        "share-allow",
                        move || tr("Codes match · Allow", "验证码一致，允许访问"),
                        CHECK_ICON,
                        190.0,
                        true,
                        move || self.confirm(),
                    ))
                    .child(self.cancel_button()),
            )
    }

    fn device_row(
        self,
        store: Store,
        device: ReadSignal<DeviceInfo>,
        index: ReadSignal<usize>,
    ) -> impl IntoElement {
        let link_id = device.with_untracked(|device| device.link_id);
        let name = computed(move || device.with(|device| phone_display_name(device, index.get())));
        let detail = computed(move || {
            device.with(|device| device_detail_line(device, &name.get(), self.now_ms.get()))
        });
        let action_label = move |en, zh| format!("{} {}", tr(en, zh), name.get());
        let editing = signal(false);
        let draft = signal(String::new());
        let owner = Owner::current();
        view()
            .test_id(&format!("share-device-{link_id}"))
            .w_full()
            .min_h(px(68.0))
            .py_3()
            .flex_row()
            .items_center()
            .gap(px(14.0))
            .border_b_1()
            .border_b_color(move || theme().border)
            .bg(palette::settings_nav_bg)
            .child(
                view()
                    .w(px(30.0))
                    .items_center()
                    .text_color(move || theme().foreground)
                    .child(control_icon(PHONE_ICON, 21.0)),
            )
            .child(
                view()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(when(
                        move || !editing.get(),
                        move || {
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    view()
                                        .test_id(&format!("share-device-name-{link_id}"))
                                        .min_w_0()
                                        .flex_shrink(1.0)
                                        .child(
                                            text(move || name.get())
                                                .text_size(px(15.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(move || theme().foreground)
                                                .truncate(),
                                        ),
                                )
                                .child(
                                    IconButton::new(
                                        format!("share-device-alias-{link_id}"),
                                        move || action_label("Set alias", "设置别名"),
                                        control_icon(PENCIL_ICON, 14.0),
                                    )
                                    .size(ControlSize::Sm)
                                    .on_press(move || {
                                        draft.set(name.get_untracked());
                                        editing.set(true);
                                    })
                                    .into_element(),
                                )
                        },
                    ))
                    .child(when(
                        move || editing.get(),
                        move || {
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    settings_input(
                                        &format!("share-device-alias-input-{link_id}"),
                                        move || tr("Phone alias", "手机别名"),
                                    )
                                    .flex_1()
                                    .value(draft)
                                    .auto_focus(true)
                                    .select_text_on_focus(true)
                                    .max_length(crate::state::DEVICE_NAME_MAX_CHARS as u32)
                                    .on_change(move |text: &str| draft.set(text.to_owned()))
                                    .on_submit(move |text: &str| {
                                        self.set_alias(link_id, text);
                                        editing.set(false);
                                    })
                                    .on_key_press(
                                        move |key: &str| {
                                            if key == "Escape" {
                                                editing.set(false);
                                            }
                                        },
                                    ),
                                )
                                .child(
                                    Button::tr("Save", "保存")
                                        .size(ControlSize::Sm)
                                        .tone(ButtonTone::Primary)
                                        .on_press(move || {
                                            self.set_alias(link_id, &draft.get_untracked());
                                            editing.set(false);
                                        })
                                        .into_element(),
                                )
                                .child(
                                    Button::tr("Cancel", "取消")
                                        .size(ControlSize::Sm)
                                        .on_press(move || editing.set(false))
                                        .into_element(),
                                )
                        },
                    ))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                view()
                                    .flex_none()
                                    .w(px(7.0))
                                    .h(px(7.0))
                                    .rounded_full()
                                    .bg(move || device.with(device_status_color)),
                            )
                            .child(
                                view()
                                    .test_id(&format!("share-device-status-{link_id}"))
                                    .flex_1()
                                    .min_w_0()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .child(
                                        text(move || {
                                            device.with(|device| {
                                                device_status_text(device, self.now_ms.get())
                                            })
                                        })
                                        .text_size(px(13.0))
                                        .text_color(move || device.with(device_status_color)),
                                    )
                                    .child(when(
                                        move || {
                                            device.with(|device| {
                                                device_latency_text(device, self.now_ms.get())
                                                    .is_some()
                                            })
                                        },
                                        move || {
                                            text(move || {
                                                device
                                                    .with(|device| {
                                                        device_latency_text(
                                                            device,
                                                            self.now_ms.get(),
                                                        )
                                                    })
                                                    .map(|latency| format!(" · {latency}"))
                                                    .unwrap_or_default()
                                            })
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(move || {
                                                device
                                                    .with(|device| {
                                                        device_latency_color(
                                                            device,
                                                            self.now_ms.get(),
                                                        )
                                                    })
                                                    .unwrap_or_else(|| theme().muted_foreground)
                                            })
                                        },
                                    )),
                            ),
                    )
                    .child(when(
                        move || !detail.get().is_empty(),
                        move || {
                            view()
                                .test_id(&format!("share-device-detail-{link_id}"))
                                .child(
                                    text(move || detail.get())
                                        .text_xs()
                                        .text_color(move || theme().muted_foreground)
                                        .truncate(),
                                )
                        },
                    )),
            )
            .child(when(
                move || device.with(device_phase) == DevicePhase::AuthFailed,
                move || {
                    Button::tr("Re-pair", "重新配对")
                        .size(ControlSize::Sm)
                        .tone(ButtonTone::Outline)
                        .test_id(format!("share-device-repair-{link_id}"))
                        .accessibility_label(move || action_label("Re-pair", "重新配对"))
                        .disabled(move || self.busy())
                        .on_press(move || self.start(store))
                        .into_element()
                },
            ))
            .child(when(
                move || {
                    matches!(
                        device.with(device_phase),
                        DevicePhase::Unreachable | DevicePhase::Retrying
                    )
                },
                move || {
                    Button::tr("Retry", "重试")
                        .size(ControlSize::Sm)
                        .tone(ButtonTone::Outline)
                        .test_id(format!("share-device-retry-{link_id}"))
                        .accessibility_label(move || action_label("Retry", "重试"))
                        .on_press(move || self.retry_device(link_id))
                        .into_element()
                },
            ))
            .child(
                Button::tr("Unpair", "解除配对")
                    .size(ControlSize::Sm)
                    .tone(ButtonTone::Outline)
                    .test_id(format!("share-device-disconnect-{link_id}"))
                    .accessibility_label(move || action_label("Unpair", "解除配对"))
                    .on_press(move || {
                        let pairing_id = device.with_untracked(|device| device.pairing_id.clone());
                        let name = name.get_untracked();
                        owner.run(|| self.confirm_disconnect_device(link_id, pairing_id, name));
                    })
                    .into_element(),
            )
    }

    fn failure_panel(self, store: Store) -> impl IntoElement {
        const WARNING: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M10.4 4a1.8 1.8 0 0 1 3.2 0l8 14a2 2 0 0 1-1.6 3H4a2 2 0 0 1-1.6-3ZM12 9v5m0 3v.2"/></svg>"#;
        view()
            .w_full()
            .min_h(px(192.0))
            .justify_center()
            .gap_6()
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .text_color(move || theme().destructive)
                    .child(control_icon(WARNING, 24.0))
                    .child(
                        text(move || match self.phase.get() {
                            Phase::Failed(Failure::Timeout) => {
                                tr("Pairing code expired", "配对码已过期")
                            }
                            _ => tr("Connection failed", "连接失败"),
                        })
                        .text_size(px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                    ),
            )
            .child(self.status_text(store))
            .child(view().flex_row().child(self.start_button(store)))
    }

    fn pending_panel(self, store: Store) -> impl IntoElement {
        let spin = motion();
        effect(move || {
            if reduce_motion() {
                spin.reset();
            } else {
                spin.play(MotionPreset::Spin);
            }
        });
        view()
            .w_full()
            .min_h(px(84.0))
            .flex_row()
            .items_center()
            .gap_3()
            .child(
                view()
                    .text_color(move || theme().foreground)
                    .bind_motion(&spin)
                    .child(control_icon(palette::signal_icon(), 19.0)),
            )
            .child(view().flex_1().min_w_0().child(self.status_text(store)))
            .child(self.cancel_button())
    }

    pub(super) fn card(self, store: Store) -> impl IntoElement {
        let has_devices = move || self.devices.with(|devices| !devices.is_empty());
        let idle = move || matches!(self.phase.get(), Phase::Off);
        view()
            .w_full()
            .gap(px(18.0))
            .child(section_title("Pair a phone", "配对手机"))
            .child(
                when(
                    move || idle() && !has_devices(),
                    move || {
                        view()
                            .flex_row()
                            .min_h(px(44.0))
                            .items_center()
                            .justify_between()
                            .gap_6()
                            .mb_4()
                            .child(
                                view()
                                    .flex_1()
                                    .min_w_0()
                                    .max_w(px(368.0))
                                    .child(self.status_text(store)),
                            )
                            .child(self.start_button(store))
                    },
                )
                .otherwise(move || {
                    view()
                        .w_full()
                        .p(px(19.0))
                        .gap_5()
                        .rounded(px(CARD_RADIUS))
                        .border_curve(BorderCurve::Continuous)
                        .border_1()
                        .border_color(move || theme().border)
                        .bg(palette::settings_nav_bg)
                        .child(when(
                            move || self.scan_phase(),
                            move || self.scan_panel(store),
                        ))
                        .child(when(
                            move || matches!(self.phase.get(), Phase::Verify(_)),
                            move || self.verify_panel(store),
                        ))
                        .child(when(
                            move || matches!(self.phase.get(), Phase::Failed(_)),
                            move || self.failure_panel(store),
                        ))
                        .child(when(
                            move || {
                                matches!(self.phase.get(), Phase::Connecting | Phase::Confirmed)
                            },
                            move || self.pending_panel(store),
                        ))
                        .child(when(has_devices, move || {
                            view().test_id("share-devices").w_full().child(each(
                                self.devices,
                                |device: &DeviceInfo| device.pairing_id.clone(),
                                move |device, index| self.device_row(store, device, index),
                            ))
                        }))
                        .child(when(idle, move || {
                            view()
                                .flex_row()
                                .items_center()
                                .gap_6()
                                .child(view().flex_1().min_w_0().child(self.status_text(store)))
                                .child(self.start_button(store))
                        }))
                }),
            )
    }
}

#[cfg(test)]
mod tests;
