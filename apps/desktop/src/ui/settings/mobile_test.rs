//! Mobile sharing settings: device identity, connection routes, invitations and LAN access.
use nsh_base::theme;
use nsh_core::element::{ImageSrc, input, svg};
use nsh_core::prelude::*;

use super::{Button, ButtonTone, ControlSize, section_description, settings_card, switch_control};
use crate::i18n::tr;
use crate::state::{
    DEVICE_NAME_MAX_CHARS, ROUTE_NAME_MAX_CHARS, RelayLine, RelaySelection, RouteInputError,
};
use crate::ui::controls::{IconButton, modal_dialog, modal_header};

const APP_MANIFEST: &str = include_str!("../../../nsh.json");

const DEVICE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/></svg>"#;
const LINK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/></svg>"#;
const PENCIL_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21.17 6.81a2.83 2.83 0 0 0-4-4L3.84 16.17a2 2 0 0 0-.5.83l-1.32 4.35a.5.5 0 0 0 .62.62l4.35-1.32a2 2 0 0 0 .83-.5z"/><path d="m15 5 4 4"/></svg>"#;
const TRASH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/><line x1="10" x2="10" y1="11" y2="17"/><line x1="14" x2="14" y1="11" y2="17"/></svg>"#;

#[derive(Clone, PartialEq)]
struct RouteForm {
    editing_id: Option<String>,
    name: String,
    address: String,
    error: Option<RouteInputError>,
}

pub(super) fn panel(store: crate::state::Store, share: super::Share) -> impl IntoElement {
    let route_form = signal(Option::<RouteForm>::None);
    let editing_name = signal(false);
    let name_draft = signal(String::new());
    view()
        .w_full()
        .flex_col()
        .gap(px(18.0))
        .child(section_description(
            "Choose the route used for remote connections. LAN access is independent and provides a direct path when enabled. The selected route is embedded in the pairing code and is not shown on the phone.",
            "选择远程连接使用的线路。局域网访问独立生效，开启后会同时提供直连路径。所选线路会包含在配对码中，手机端不会显示。"))
        .child(device_card(store, share, editing_name, name_draft))
        .child(route_card(share, route_form))
        .child(share.card(store))
        .child(lan_access_card(store))
        .child(keep_awake_card(store))
        .child(when(
            move || route_form.get().is_some(),
            move || route_dialog(share, route_form),
        ))
}

fn svg_icon(markup: &'static str, size: f32) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .flex_none()
        .w(px(size))
        .h(px(size))
}

fn manifest_version() -> Option<String> {
    let value = serde_json::from_str::<serde_json::Value>(APP_MANIFEST).ok()?;
    value
        .get("version")
        .and_then(|version| version.as_str())
        .map(str::to_owned)
}

fn device_info_line(share: super::Share, version: Option<String>) -> String {
    let info = share.host_info.with(|info| info.clone());
    let mut parts = vec![info.os_label];
    if let Some(version) = version.as_deref() {
        parts.push(format!("Peno {version}"));
    }
    if let Some(model) = info.model_label {
        parts.push(model);
    }
    if let Some(memory) = info.memory_label {
        parts.push(memory);
    }
    parts.push(share.device_status_label());
    parts.join(" · ")
}

fn device_card(
    store: crate::state::Store,
    share: super::Share,
    editing: Signal<bool>,
    draft: Signal<String>,
) -> impl IntoElement {
    let version = store.current_version().or_else(manifest_version);
    settings_card(
        view()
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(16.0))
            .px(px(20.0))
            .py(px(18.0))
            .child(
                view()
                    .flex_none()
                    .w(px(48.0))
                    .h(px(48.0))
                    .rounded(px(13.0))
                    .border_curve(BorderCurve::Continuous)
                    .border_1()
                    .border_color(move || theme().border)
                    .bg(move || theme().background)
                    .items_center()
                    .justify_center()
                    .text_color(move || theme().foreground)
                    .child(svg_icon(DEVICE_ICON, 22.0)),
            )
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_col()
                    .gap(px(4.0))
                    .child(when(
                        move || !editing.get(),
                        move || {
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    text(move || share.display_device_name())
                                        .test_id("mobile-device-name")
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .text_size(px(15.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || theme().foreground)
                                        .truncate(),
                                )
                                .child(
                                    IconButton::new(
                                        "mobile-device-name-edit",
                                        move || tr("Edit device name", "编辑设备名称"),
                                        svg_icon(PENCIL_ICON, 13.0),
                                    )
                                    .size(ControlSize::Sm)
                                    .on_press(move || {
                                        draft.set(share.display_device_name());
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
                                    input()
                                        .test_id("mobile-device-name-input")
                                        .accessible(true)
                                        .role(AccessibilityRole::Textbox)
                                        .label(move || tr("Device name", "设备名称"))
                                        .value(move || draft.get())
                                        .auto_focus(true)
                                        .select_text_on_focus(true)
                                        .max_length(DEVICE_NAME_MAX_CHARS as u32)
                                        .auto_capitalize(AutoCapitalize::None)
                                        .auto_correct(false)
                                        .text_size(px(13.5))
                                        .text_color(move || theme().foreground)
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .h(px(32.0))
                                        .px(px(8.0))
                                        .rounded(px(8.0))
                                        .bg(move || theme().background)
                                        .border_1()
                                        .border_color(move || crate::ui::theme::accent_line())
                                        .on_change(move |text: &str| draft.set(text.to_owned()))
                                        .on_submit(move |text: &str| {
                                            share.set_device_name(text);
                                            editing.set(false);
                                        })
                                        .on_key_press(move |key: &str| {
                                            if key == "Escape" {
                                                editing.set(false);
                                            }
                                        }),
                                )
                                .child(
                                    Button::tr("Save", "保存")
                                        .size(ControlSize::Sm)
                                        .tone(ButtonTone::Primary)
                                        .test_id("mobile-device-name-save")
                                        .on_press(move || {
                                            share.set_device_name(&draft.get_untracked());
                                            editing.set(false);
                                        })
                                        .into_element(),
                                )
                                .child(
                                    Button::tr("Cancel", "取消")
                                        .size(ControlSize::Sm)
                                        .test_id("mobile-device-name-cancel")
                                        .on_press(move || editing.set(false))
                                        .into_element(),
                                )
                        },
                    ))
                    .child(
                        text(move || device_info_line(share, version.clone()))
                            .test_id("mobile-device-info")
                            .text_size(px(12.0))
                            .text_color(move || theme().muted_foreground)
                            .truncate(),
                    ),
            ),
    )
}

fn route_card(share: super::Share, route_form: Signal<Option<RouteForm>>) -> impl IntoElement {
    settings_card(
        view()
            .w_full()
            .flex_col()
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .px(px(20.0))
                    .pt(px(18.0))
                    .pb(px(10.0))
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                text(move || tr("Connection route", "连接线路"))
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().card_foreground),
                            )
                            .child(
                                text(move || {
                                    tr(
                                        "Device remote connections are forwarded through this route.",
                                        "设备之间的远程连接经由这条线路转发。",
                                    )
                                })
                                .text_size(px(12.0))
                                .text_color(move || theme().muted_foreground),
                            ),
                    )
                    .child(
                        Button::tr("Add route", "添加线路")
                            .size(ControlSize::Sm)
                            .tone(ButtonTone::Outline)
                            .test_id("route-add")
                            .disabled(move || share.busy())
                            .on_press(move || {
                                if share.busy() {
                                    return;
                                }
                                route_form.set(Some(RouteForm {
                                    editing_id: None,
                                    name: String::new(),
                                    address: String::new(),
                                    error: None,
                                }));
                            })
                            .into_element(),
                    ),
            )
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .pb(px(8.0))
                    .child(official_route_row(share))
                    .child(each(
                        move || share.relay_lines.get(),
                        |line: &RelayLine| line.id.clone(),
                        move |line, _| custom_route_row(share, line, route_form),
                    )),
            ),
    )
}

fn selection_marker<F>(selected: F) -> impl IntoElement
where
    F: Fn() -> bool + Clone + 'static,
{
    let inner = selected.clone();
    view()
        .flex_none()
        .w(px(16.0))
        .h(px(16.0))
        .rounded_full()
        .border_1()
        .border_color(move || {
            if selected() {
                crate::ui::theme::accent_line()
            } else {
                theme().border
            }
        })
        .items_center()
        .justify_center()
        .child(when(
            move || inner(),
            move || {
                view()
                    .w(px(8.0))
                    .h(px(8.0))
                    .rounded_full()
                    .bg(move || crate::ui::theme::accent_line())
            },
        ))
}

#[allow(clippy::too_many_arguments)]
fn route_row_row<T, H, D, S>(
    test_id: String,
    selected: impl Fn() -> bool + Clone + 'static,
    icon: &'static str,
    title: T,
    title_tag: impl IntoElement,
    hint: H,
    hint_mono: bool,
    disabled: D,
    on_select: S,
    side: impl IntoElement,
) -> impl IntoElement
where
    T: Fn() -> String + 'static,
    H: Fn() -> String + 'static,
    D: Fn() -> bool + 'static,
    S: Fn() + 'static,
{
    let hint_text = text(hint)
        .text_size(px(12.0))
        .text_color(move || theme().muted_foreground)
        .truncate();
    let hint_text = if hint_mono {
        hint_text.font_family("monospace")
    } else {
        hint_text
    };
    view()
        .test_id(&test_id)
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(12.0))
        .py(px(6.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .px(px(8.0))
                .py(px(8.0))
                .rounded(px(9.0))
                .cursor_pointer()
                .hover(move |s| s.bg(move || theme().foreground.opacity(0.05)))
                .active(|s| s.opacity(0.75))
                .transition_colors()
                .on_press(move || {
                    if !disabled() {
                        on_select();
                    }
                })
                .child(selection_marker(selected))
                .child(when(
                    move || !icon.is_empty(),
                    move || {
                        view()
                            .flex_none()
                            .text_color(move || theme().muted_foreground)
                            .child(svg_icon(icon, 16.0))
                    },
                ))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    text(title)
                                        .flex_shrink(1.0)
                                        .min_w(px(0.0))
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(move || theme().foreground)
                                        .truncate(),
                                )
                                .child(view().flex_none().child(title_tag)),
                        )
                        .child(hint_text),
                ),
        )
        .child(
            view()
                .flex_none()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .child(side),
        )
}

fn route_tag<F>(label: F) -> impl IntoElement
where
    F: Fn() -> String + 'static,
{
    view()
        .px(px(7.0))
        .py(px(1.5))
        .rounded(px(6.0))
        .bg(move || theme().muted)
        .child(
            text(label)
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().muted_foreground),
        )
}

fn official_route_row(share: super::Share) -> impl IntoElement {
    let selected = move || {
        share
            .selected_relay
            .with(|selection| matches!(selection, RelaySelection::Official))
    };
    let tag_selected = selected;
    route_row_row(
        "route-official".to_owned(),
        selected,
        "",
        move || tr("Peno official relay", "Peno 官方中转"),
        when(tag_selected, move || {
            route_tag(move || tr("Default", "默认"))
        }),
        move || {
            tr(
                "No setup required; all features available.",
                "无需设置，所有功能可用。",
            )
        },
        false,
        move || share.busy(),
        move || share.select_relay(RelaySelection::Official),
        view(),
    )
}

fn custom_route_row(
    share: super::Share,
    line: ReadSignal<RelayLine>,
    route_form: Signal<Option<RouteForm>>,
) -> impl IntoElement {
    let id = line.with_untracked(|line| line.id.clone());
    let selected = {
        let id = id.clone();
        move || {
            share.selected_relay.with(|selection| {
                matches!(selection, RelaySelection::Custom { id: selected } if selected == &id)
            })
        }
    };
    let select_id = id.clone();
    let edit_id = id.clone();
    let delete_id = id.clone();
    let edit_test_id = format!("route-edit-{id}");
    let delete_test_id = format!("route-delete-{id}");
    route_row_row(
        format!("route-item-{id}"),
        selected,
        LINK_ICON,
        move || line.with(|line| line.name.clone()),
        view().flex_none(),
        move || line.with(|line| line.url.clone()),
        true,
        move || share.busy(),
        move || {
            share.select_relay(RelaySelection::Custom {
                id: select_id.clone(),
            })
        },
        view()
            .child(
                IconButton::new(
                    edit_test_id,
                    move || tr("Edit route", "编辑线路"),
                    svg_icon(PENCIL_ICON, 13.0),
                )
                .size(ControlSize::Sm)
                .disabled(move || share.busy())
                .on_press(move || {
                    if share.busy() {
                        return;
                    }
                    let Some(line) = share.relay_lines.with_untracked(|lines| {
                        lines.iter().find(|line| line.id == edit_id).cloned()
                    }) else {
                        return;
                    };
                    route_form.set(Some(RouteForm {
                        editing_id: Some(line.id),
                        name: line.name,
                        address: line.url,
                        error: None,
                    }));
                })
                .into_element(),
            )
            .child(
                IconButton::new(
                    delete_test_id,
                    move || tr("Delete route", "删除线路"),
                    svg_icon(TRASH_ICON, 13.0),
                )
                .size(ControlSize::Sm)
                .disabled(move || share.busy())
                .on_press(move || {
                    if share.busy() {
                        return;
                    }
                    share.remove_relay_line(&delete_id);
                })
                .into_element(),
            ),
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

fn save_route_form(share: super::Share, route_form: Signal<Option<RouteForm>>) {
    let Some(form) = route_form.with_untracked(|form| form.clone()) else {
        return;
    };
    match share.save_relay_line(form.editing_id, &form.name, &form.address) {
        Ok(_) => route_form.set(None),
        Err(error) => route_form.update(|form| {
            if let Some(form) = form {
                form.error = Some(error);
            }
        }),
    }
}

fn route_dialog_title(route_form: Signal<Option<RouteForm>>) -> String {
    if route_form.with(|form| form.as_ref().is_some_and(|form| form.editing_id.is_some())) {
        tr("Edit route", "编辑线路")
    } else {
        tr("Add route", "添加线路")
    }
}

fn route_dialog(share: super::Share, route_form: Signal<Option<RouteForm>>) -> impl IntoElement {
    let close = move || route_form.set(None);
    let card = view()
        .test_id("route-dialog")
        .w(px(480.0))
        .max_w(relative(0.92))
        .rounded(px(16.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.5))
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .shadow_md()
        .flex_col()
        .overflow_hidden()
        .child(modal_header(
            move || route_dialog_title(route_form),
            "route-dialog-dismiss",
            close,
        ))
        .child(
            view()
                .w_full()
                .px(px(20.0))
                .py(px(18.0))
                .flex_col()
                .gap(px(14.0))
                .child(
                    view()
                        .w_full()
                        .flex_col()
                        .gap(px(5.0))
                        .child(
                            text(move || tr("Name", "名称"))
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            input()
                                .test_id("route-name-input")
                                .accessible(true)
                                .role(AccessibilityRole::Textbox)
                                .label(move || tr("Route name", "线路名称"))
                                .value(move || {
                                    route_form.with(|form| {
                                        form.as_ref()
                                            .map(|form| form.name.clone())
                                            .unwrap_or_default()
                                    })
                                })
                                .placeholder(move || tr("e.g. Home relay", "例如：家里的中继"))
                                .placeholder_color(move || {
                                    nsh_core::element::color(theme().muted_foreground)
                                })
                                .max_length(ROUTE_NAME_MAX_CHARS as u32)
                                .auto_correct(false)
                                .auto_capitalize(AutoCapitalize::None)
                                .text_size(px(13.0))
                                .text_color(move || theme().foreground)
                                .w_full()
                                .h(px(36.0))
                                .px(px(10.0))
                                .rounded(px(8.0))
                                .bg(move || theme().card)
                                .border_1()
                                .border_color(move || theme().border)
                                .focus(|s| s.border_color(move || crate::ui::theme::accent_line()))
                                .on_change(move |text: &str| {
                                    route_form.update(|form| {
                                        if let Some(form) = form {
                                            form.name = text.to_owned();
                                            form.error = None;
                                        }
                                    });
                                })
                                .on_submit(move |_: &str| save_route_form(share, route_form)),
                        ),
                )
                .child(
                    view()
                        .w_full()
                        .flex_col()
                        .gap(px(5.0))
                        .child(
                            text(move || tr("Address", "地址"))
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            input()
                                .test_id("route-address-input")
                                .accessible(true)
                                .role(AccessibilityRole::Textbox)
                                .label(move || tr("Route address", "线路地址"))
                                .value(move || {
                                    route_form.with(|form| {
                                        form.as_ref()
                                            .map(|form| form.address.clone())
                                            .unwrap_or_default()
                                    })
                                })
                                .placeholder(move || "wss://relay.example.com/v2/ws".to_owned())
                                .placeholder_color(move || {
                                    nsh_core::element::color(theme().muted_foreground)
                                })
                                .font_family("monospace")
                                .auto_correct(false)
                                .auto_capitalize(AutoCapitalize::None)
                                .text_size(px(13.0))
                                .text_color(move || theme().foreground)
                                .w_full()
                                .h(px(36.0))
                                .px(px(10.0))
                                .rounded(px(8.0))
                                .bg(move || theme().card)
                                .border_1()
                                .border_color(move || theme().border)
                                .focus(|s| s.border_color(move || crate::ui::theme::accent_line()))
                                .on_change(move |text: &str| {
                                    route_form.update(|form| {
                                        if let Some(form) = form {
                                            form.address = text.to_owned();
                                            form.error = None;
                                        }
                                    });
                                })
                                .on_submit(move |_: &str| save_route_form(share, route_form)),
                        ),
                )
                .child(when(
                    move || {
                        route_form
                            .with(|form| form.as_ref().is_some_and(|form| form.error.is_some()))
                    },
                    move || {
                        text(move || {
                            route_form.with(|form| {
                                form.as_ref()
                                    .and_then(|form| form.error)
                                    .map(route_error_text)
                                    .unwrap_or_default()
                            })
                        })
                        .test_id("route-form-error")
                        .text_size(px(12.0))
                        .text_color(move || theme().destructive)
                    },
                )),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .justify_end()
                .gap(px(8.0))
                .px(px(20.0))
                .pb(px(18.0))
                .child(
                    Button::tr("Cancel", "取消")
                        .size(ControlSize::Md)
                        .test_id("route-cancel")
                        .on_press(move || route_form.set(None))
                        .into_element(),
                )
                .child(
                    Button::tr("Save", "保存")
                        .size(ControlSize::Md)
                        .tone(ButtonTone::Primary)
                        .test_id("route-save")
                        .on_press(move || save_route_form(share, route_form))
                        .into_element(),
                ),
        );
    modal_dialog(
        "route-dialog-overlay",
        move || route_dialog_title(route_form),
        close,
        card,
    )
}

fn lan_access_card(store: crate::state::Store) -> impl IntoElement {
    let enabled = move || store.lan_access_signal().get();
    settings_card(
        view()
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(16.0))
            .px(px(20.0))
            .py(px(18.0))
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        text(move || tr("LAN access", "局域网访问"))
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().card_foreground),
                    )
                    .child(
                        text(move || {
                            tr(
                                "Off by default. Lets paired phones connect directly on this network and advertises the host via mDNS while on. Pairing codes include local endpoints in addition to the selected route.",
                                "默认关闭。开启后允许已配对手机在当前局域网直连，并在开启期间通过 mDNS 广播主机。配对码除所选线路外还会包含本地地址。",
                            )
                        })
                        .text_size(px(12.5))
                        .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(
                switch_control(
                    "setting-lan-access",
                    enabled,
                    move |next: &bool| store.set_lan_access(*next),
                    move || {
                        Some(SharedString::from(format!(
                            "{}: {}",
                            tr("LAN access", "局域网访问"),
                            if enabled() { tr("On", "已开启") } else { tr("Off", "已关闭") }
                        )))
                    },
                )
                .flex_none(),
            ),
    )
}

fn keep_awake_card(store: crate::state::Store) -> impl IntoElement {
    let enabled = move || store.prevent_sleep_signal().get();
    settings_card(
        view()
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(16.0))
            .px(px(20.0))
            .py(px(18.0))
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        text(move || tr("Keep computer awake", "保持电脑唤醒"))
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().card_foreground),
                    )
                    .child(
                        text(move || {
                            tr(
                                "Prevents idle sleep so remote control from your phone keeps working. The screen can still turn off and lock; keep the laptop lid open.",
                                "防止电脑空闲休眠，保证手机远程控制可用；屏幕仍可熄灭并锁定；笔记本请保持开盖。",
                            )
                        })
                        .text_size(px(12.5))
                        .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(
                switch_control(
                    "setting-prevent-sleep",
                    enabled,
                    move |next: &bool| store.set_prevent_sleep(*next),
                    move || {
                        Some(SharedString::from(format!(
                            "{}: {}",
                            tr("Keep computer awake", "保持电脑唤醒"),
                            if enabled() { tr("On", "已开启") } else { tr("Off", "已关闭") }
                        )))
                    },
                )
                .flex_none(),
            ),
    )
}
