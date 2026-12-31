//! Main-window remote connection page. Share outlives the page so switching
//! destinations never cancels an invitation or an established connection.

mod qr;
mod share;
pub(super) use share::Share;

use super::controls::{
    IconButton, control_icon, feedback_ms, modal_dialog, modal_header, switch_control,
};
use super::settings::{
    CARD_RADIUS, action_button, field_label, section_description, section_title, settings_input,
};
use super::theme as palette;
use crate::i18n::tr;
use crate::state::{
    DEVICE_NAME_MAX_CHARS, ROUTE_NAME_MAX_CHARS, RelayLine, RelaySelection, RouteInputError, Store,
};
use nsh_base::{radio, radio_group, theme};
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

const DEVICE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 3h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V5q0-2 2-2ZM12 17v4m-4 0h8"/></svg>"#;
const PENCIL_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m4 16-1 5 5-1L21 7l-4-4ZM14 6l4 4"/></svg>"#;
const TRASH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7"/></svg>"#;
const PLUS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M12 5v14M5 12h14"/></svg>"#;

#[derive(Clone, PartialEq)]
enum Editor {
    Rename,
    AddRoute,
    EditRoute(RelayLine),
}

pub(super) const PHONE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><rect x="5" y="2" width="14" height="20" rx="3"/><path d="M11 18h2"/></svg>"#;

pub(super) fn page(store: Store, share: Share) -> impl IntoElement {
    view()
        .test_id("remote-page")
        .flex_1()
        .w_full()
        .min_w_0()
        .child(super::usage::panel::header(PHONE_ICON, || {
            tr("Remote connection", "远程连接")
        }))
        .child(
            scroll()
                .test_id("remote-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .child(super::chat_column().pb_8().child(panel(store, share))),
        )
}

fn panel(store: Store, share: Share) -> impl IntoElement {
    let editor = signal(None::<Editor>);
    view()
        .w_full()
        .pt(px(31.0))
        .child(device_row(store, share, editor))
        .child(view().mt(px(37.0)).child(share.card(store)))
        .child(view().mt(px(32.0)).child(routes(share, editor)))
        .child(
            view()
                .mt(px(40.0))
                .gap(px(40.0))
                .child(remote_option(
                    "setting-lan-access",
                    ("LAN access", "局域网访问"),
                    (
                        "Allow paired phones to connect directly on this network. When on, Peno advertises this computer via mDNS and includes local addresses in new pairing codes.",
                        "允许已配对的手机在当前网络内直连这台电脑。开启后，Peno 会通过 mDNS 广播这台电脑，并在新配对码中加入本地地址。",
                    ),
                    store.lan_access_signal(),
                    move |next| store.set_lan_access(next),
                ))
                .child(remote_option(
                    "setting-prevent-sleep",
                    ("Keep computer awake", "保持电脑唤醒"),
                    (
                        "Keep sessions reachable even when the display is off.",
                        "即使屏幕关闭也能远程访问会话。",
                    ),
                    store.prevent_sleep_signal(),
                    move |next| store.set_prevent_sleep(next),
                )),
        )
        .child(dynamic(move || {
            let close = move || editor.set(None);
            match editor.get() {
                Some(Editor::Rename) => untracked(|| rename_dialog(share, close).into_element()),
                Some(Editor::AddRoute) => route_dialog(share, None, close).into_element(),
                Some(Editor::EditRoute(line)) => {
                    route_dialog(share, Some(line), close).into_element()
                }
                None => view().into_element(),
            }
        }))
}

fn device_row(store: Store, share: Share, editor: Signal<Option<Editor>>) -> impl IntoElement {
    let (version, _) = crate::update::app_version(store.current_version());
    view()
        .w_full()
        .flex_row()
        .items_center()
        .gap_5()
        .child(
            view()
                .size_12()
                .flex_none()
                .rounded(px(13.0))
                .bg(move || theme().muted)
                .text_color(move || theme().foreground)
                .items_center()
                .justify_center()
                .child(control_icon(DEVICE_ICON, 27.0)),
        )
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap(px(6.0))
                .child(
                    text(move || share.display_device_name())
                        .test_id("mobile-device-name")
                        .text_size(px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground)
                        .truncate(),
                )
                .child(
                    text(move || {
                        let host = share.host_info.get();
                        let mut parts = vec![host.os_label];
                        if let Some(version) = version.as_deref() {
                            parts.push(format!("Peno {version}"));
                        }
                        parts.extend(host.model_label);
                        parts.extend(host.memory_label);
                        parts.push(share.device_status_label());
                        parts.join("  ·  ")
                    })
                    .test_id("mobile-device-info")
                    .text_size(px(13.0))
                    .text_color(move || theme().muted_foreground)
                    .truncate(),
                ),
        )
        .child(action_button(
            "mobile-device-name-edit",
            move || tr("Rename…", "重命名…"),
            PENCIL_ICON,
            118.0,
            false,
            move || editor.set(Some(Editor::Rename)),
        ))
}

fn remote_option(
    test_id: &'static str,
    label: (&'static str, &'static str),
    help: (&'static str, &'static str),
    enabled: Signal<bool>,
    update: impl Fn(bool) + 'static,
) -> impl IntoElement {
    view()
        .w_full()
        .flex_row()
        .items_center()
        .gap_4()
        .pr_1()
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    text(move || tr(label.0, label.1))
                        .text_size(px(15.0))
                        .line_height(px(22.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().foreground),
                )
                .child(section_description(help.0, help.1)),
        )
        .child(switch_control(
            test_id,
            move || enabled.get(),
            move |next| update(*next),
            move || Some(tr(label.0, label.1).into()),
        ))
}

fn routes(share: Share, editor: Signal<Option<Editor>>) -> impl IntoElement {
    view()
        .w_full()
        .gap_4()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(section_title("Connection route", "连接线路"))
                .child(
                    action_button(
                        "route-add",
                        move || tr("Add route…", "添加线路…"),
                        PLUS_ICON,
                        133.0,
                        false,
                        move || editor.set(Some(Editor::AddRoute)),
                    )
                    .disabled(move || share.busy()),
                ),
        )
        .child(section_description(
            "New pairing codes include the selected route. LAN access works independently.",
            "新配对码会包含所选线路。局域网访问独立生效。",
        ))
        .child(
            radio_group()
                .axis(Axis::Vertical)
                .accessibility_label(move || Some(tr("Connection route", "连接线路").into()))
                .w_full()
                .flex_col()
                .child(route_row(share, None, editor))
                .child(each(
                    share.relay_lines,
                    |line: &RelayLine| line.id.clone(),
                    move |line, _| route_row(share, Some(line), editor),
                )),
        )
}

fn route_row(
    share: Share,
    line: Option<ReadSignal<RelayLine>>,
    editor: Signal<Option<Editor>>,
) -> impl IntoElement {
    let id = line.map(|line| line.with_untracked(|line| line.id.clone()));
    let test_id = id
        .as_ref()
        .map(|id| format!("route-item-{id}"))
        .unwrap_or_else(|| "route-official".to_owned());
    let selection = stored(match id {
        Some(id) => RelaySelection::Custom { id },
        None => RelaySelection::Official,
    });
    let selected = move || {
        share
            .selected_relay
            .with(|active| selection.with(|target| active == target))
    };
    let name = move || match line {
        Some(line) => line.with(|line| line.name.clone()),
        None => tr("Peno official relay", "Peno 官方中转"),
    };
    let detail = move || match line {
        Some(line) => line.with(|line| line.url.clone()),
        None => tr("Default", "默认"),
    };
    view()
        .w_full()
        .min_h(px(55.0))
        .flex_row()
        .items_center()
        .gap_2()
        .border_b_1()
        .border_b_color(move || theme().border)
        .child(
            radio()
                .test_id(&test_id)
                .accessibility_label(move || Some(name().into()))
                .checked(selected)
                .disabled(move || share.busy())
                .on_change(move |checked: &bool| {
                    if *checked {
                        share.select_relay(selection.get());
                    }
                })
                .flex_1()
                .min_w_0()
                .min_h_10()
                .flex_row()
                .items_center()
                .pl(px(3.0))
                .gap(px(14.0))
                .rounded_lg()
                .hover(|s| s.bg(move || theme().muted))
                .active(|s| s.bg(move || theme().accent))
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .transition_colors()
                .duration(feedback_ms)
                .child(
                    view()
                        .size_4()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border(px(1.5))
                        .border_color(move || {
                            if selected() {
                                theme().ring
                            } else {
                                theme().input
                            }
                        })
                        .child(
                            view()
                                .size_2()
                                .rounded_full()
                                .bg(move || theme().ring)
                                .opacity(move || if selected() { 1.0_f32 } else { 0.0_f32 })
                                .transition_opacity()
                                .duration(feedback_ms),
                        ),
                )
                .child(
                    text(name)
                        .w(px(179.0))
                        .max_w(relative(0.4))
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().foreground)
                        .truncate(),
                )
                .child(
                    text(detail)
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground)
                        .when(line.is_some(), |t| t.font_family("monospace"))
                        .truncate(),
                ),
        )
        .child(line.map(move |line| {
            let id = line.with_untracked(|line| line.id.clone());
            view()
                .flex_none()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    IconButton::new(
                        format!("route-edit-{id}"),
                        move || format!("{} {}", tr("Edit route", "编辑线路"), name()),
                        control_icon(PENCIL_ICON, 16.0),
                    )
                    .disabled(move || share.busy())
                    .on_press(move || editor.set(Some(Editor::EditRoute(line.get_untracked()))))
                    .into_element(),
                )
                .child(
                    IconButton::new(
                        format!("route-delete-{id}"),
                        move || format!("{} {}", tr("Delete route", "删除线路"), name()),
                        control_icon(TRASH_ICON, 16.0),
                    )
                    .disabled(move || share.busy())
                    .on_press(move || share.remove_relay_line(&id))
                    .into_element(),
                )
        }))
}

fn dialog_card(id: &'static str, width: f32, height: f32) -> View {
    view()
        .test_id(id)
        .w(px(width))
        .max_w(relative(0.92))
        .min_h(px(height))
        .rounded(px(CARD_RADIUS))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .text_color(move || theme().foreground)
        .shadow_lg()
}

fn dialog_actions(
    cancel_id: &'static str,
    save_id: &'static str,
    close: impl Fn() + 'static,
    save: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .w_full()
        .flex_row()
        .justify_end()
        .gap(px(10.0))
        .px_7()
        .pb_7()
        .child(action_button(
            cancel_id,
            move || tr("Cancel", "取消"),
            "",
            90.0,
            false,
            close,
        ))
        .child(action_button(
            save_id,
            move || tr("Save", "保存"),
            "",
            90.0,
            true,
            save,
        ))
}

fn rename_dialog(share: Share, close: impl Fn() + Copy + 'static) -> impl IntoElement {
    let draft = signal(share.display_device_name());
    let save = move || {
        share.set_device_name(&draft.get_untracked());
        close();
    };
    let title = move || tr("Rename this computer", "重命名这台电脑");
    modal_dialog(
        "mobile-device-name-overlay",
        title,
        close,
        dialog_card("mobile-device-name-dialog", 484.0, 236.0)
            .child(modal_header(title, "mobile-device-name-dismiss", close))
            .child(
                view()
                    .px_7()
                    .pt(px(10.0))
                    .pb_8()
                    .gap(px(9.0))
                    .child(field_label("Device name", "设备名称"))
                    .child(
                        settings_input("mobile-device-name-input", move || {
                            tr("Device name", "设备名称")
                        })
                        .auto_focus(true)
                        .select_text_on_focus(true)
                        .value(draft)
                        .max_length(DEVICE_NAME_MAX_CHARS as u32)
                        .on_change(move |value: &str| draft.set(value.to_owned()))
                        .on_submit(move |_: &str| save()),
                    ),
            )
            .child(dialog_actions(
                "mobile-device-name-cancel",
                "mobile-device-name-save",
                close,
                save,
            )),
    )
}

fn route_dialog(
    share: Share,
    line: Option<RelayLine>,
    close: impl Fn() + Copy + 'static,
) -> impl IntoElement {
    let editing = line.is_some();
    let title = move || {
        if editing {
            tr("Edit route", "编辑线路")
        } else {
            tr("Add route", "添加线路")
        }
    };
    let (id, name, address) = match line {
        Some(line) => (Some(line.id), line.name, line.url),
        None => (None, String::new(), String::new()),
    };
    let id = stored(id);
    let name = signal(name);
    let address = signal(address);
    let error = signal(None::<RouteInputError>);
    let save = move || match share.save_relay_line(
        id.get(),
        &name.get_untracked(),
        &address.get_untracked(),
    ) {
        Ok(_) => close(),
        Err(reason) => error.set(Some(reason)),
    };
    let address_input = element_ref();
    modal_dialog(
        "route-dialog-overlay",
        title,
        close,
        dialog_card("route-dialog", 504.0, 358.0)
            .child(modal_header(title, "route-dialog-dismiss", close))
            .child(
                view()
                    .px_7()
                    .pt_4()
                    .gap(px(11.0))
                    .child(field_label("Name", "名称"))
                    .child(
                        settings_input("route-name-input", move || tr("Route name", "线路名称"))
                            .value(name)
                            .auto_focus(true)
                            .max_length(ROUTE_NAME_MAX_CHARS as u32)
                            .placeholder(move || tr("e.g. Home relay", "例如：家里的中继"))
                            .border_color(move || {
                                if error.get() == Some(RouteInputError::Name) {
                                    theme().destructive
                                } else {
                                    theme().input
                                }
                            })
                            .on_change(move |value: &str| {
                                name.set(value.to_owned());
                                error.set(None);
                            })
                            .on_submit(move |_: &str| address_input.focus()),
                    )
                    .child(view().pt_3().child(field_label("Address", "地址")))
                    .child(
                        settings_input("route-address-input", move || {
                            tr("Route address", "线路地址")
                        })
                        .element_ref(&address_input)
                        .value(address)
                        .font_family("monospace")
                        .placeholder("wss://relay.example.com/v2/ws")
                        .border_color(move || match error.get() {
                            Some(RouteInputError::Address | RouteInputError::Duplicate) => {
                                theme().destructive
                            }
                            _ => theme().input,
                        })
                        .on_change(move |value: &str| {
                            address.set(value.to_owned());
                            error.set(None);
                        })
                        .on_submit(move |_: &str| save()),
                    )
                    .child(
                        when(
                            move || error.get().is_some(),
                            move || {
                                text(move || error.get().map(route_error_text).unwrap_or_default())
                                    .test_id("route-form-error")
                                    .text_size(px(13.0))
                                    .line_height(px(20.0))
                                    .text_color(move || theme().destructive)
                            },
                        )
                        .otherwise(move || {
                            text(move || {
                                tr(
                                    "Use the secure WebSocket address of your relay.",
                                    "请使用中继服务器的安全 WebSocket 地址。",
                                )
                            })
                            .text_size(px(13.0))
                            .line_height(px(20.0))
                            .text_color(move || theme().muted_foreground)
                        }),
                    ),
            )
            .child(view().min_h_5().flex_grow(1.0))
            .child(dialog_actions("route-cancel", "route-save", close, save)),
    )
}

fn route_error_text(error: RouteInputError) -> String {
    match error {
        RouteInputError::Name => tr("Enter a name for this route.", "请填写线路名称。"),
        RouteInputError::Address => tr(
            "Enter a valid wss://host/v2/ws relay address.",
            "请填写有效的 wss://主机/v2/ws 中继地址。",
        ),
        RouteInputError::Duplicate => tr(
            "This relay address is already in the list.",
            "该中继地址已存在于线路列表中。",
        ),
    }
}
