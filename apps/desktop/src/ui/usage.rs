//! Usage pane: compare the quota windows reported by signed-in agents.

use std::time::{SystemTime, UNIX_EPOCH};

use nsh_base::{
    PopoverEvent, popover, progress, table, table_body, table_cell, table_head, table_header,
    table_row, theme,
};
use nsh_core::prelude::*;
use peno_daemon::quota::{
    ADD_ON_CREDITS_WINDOW, CREDITS_WINDOW, EXTRA_CREDITS_WINDOW, FIVE_HOUR_WINDOW, MONTHLY_WINDOW,
    PREPAID_CREDITS_WINDOW, ProviderQuota, QuotaError, QuotaStatus, QuotaWindow,
    SHARED_CREDITS_WINDOW, SUPPORTED_PROVIDERS, TOTAL_CREDITS_WINDOW, WEEKLY_WINDOW,
};

use super::controls::{
    Button, ButtonTone, CLOSE_ICON, ControlSize, IconButton, USAGE_ICON, agent_icon_tile,
    control_icon, provider_icon_view, switch_control,
};
use super::theme as ui_theme;
use crate::agent::provider::ProviderKind;
use crate::i18n::tr;
use crate::state::Store;

const REFRESH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 10a9 9 0 0 0-15-5L3 8m0-5v5h5m-5 6a9 9 0 0 0 15 5l3-3m0 5v-5h-5"/></svg>"#;
const PROVIDERS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M4 6h6m4 0h6M4 12h10m4 0h2M4 18h2m4 0h10M10 4v4m8 2v4M6 16v4"/></svg>"#;
const INFO_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M12 11v6m0-10v.3"/></svg>"#;

/// Shared shell for management panes, including the native title-bar inset.
pub(super) mod panel {
    use nsh_base::{ButtonElement, button, theme};
    use nsh_core::element::{ImageSrc, color, svg};
    use nsh_core::prelude::*;
    use std::fmt::Write;

    use super::{control_icon, ui_theme};
    use crate::ui::controls::{BUTTON_ACTIVE_OPACITY, BUTTON_DISABLED_OPACITY, feedback_ms};

    pub(crate) const WARNING_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10.4 4a1.8 1.8 0 0 1 3.2 0l8 14a2 2 0 0 1-1.6 3H4a2 2 0 0 1-1.6-3ZM12 9v5m0 3v.2"/></svg>"#;

    pub(crate) fn compact_header(width: Points, breakpoint: f32) -> bool {
        width - nsh_core::element::desktop::title_bar().right < px(breakpoint * font_scale())
    }

    pub(crate) fn header(icon: &'static str, title: impl Fn() -> String + 'static) -> View {
        view()
            .w_full()
            .min_h(px(66.0))
            .flex_none()
            .pl_6()
            .pr(move || px(20.0) + nsh_core::element::desktop::title_bar().right)
            .flex_row()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_b_color(move || theme().border)
            .window_drag(true)
            .child(control_icon(icon, 20.0))
            .child(
                text(title)
                    .role(AccessibilityRole::Header)
                    .accessibility_level(1)
                    .min_w(px(0.0))
                    .flex_1()
                    .text_base()
                    .font_weight(FontWeight::MEDIUM)
                    .truncate(),
            )
    }

    pub(crate) fn heading(
        title: impl Fn() -> String + 'static,
        detail: impl Fn() -> String + 'static,
    ) -> View {
        view()
            .w_full()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                text(title)
                    .role(AccessibilityRole::Header)
                    .accessibility_level(2)
                    .text_size(px(26.0))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                text(detail)
                    .text_sm()
                    .text_color(move || theme().muted_foreground),
            )
    }

    // Toolbar actions have a leading icon and can collapse to that icon without
    // changing the accessible label or replacing the control that has focus.
    pub(crate) fn action(
        id: &str,
        icon: impl IntoElement,
        label: impl Fn() -> String + Copy + 'static,
        compact: impl Fn() -> bool + 'static,
    ) -> ButtonElement {
        button()
            .test_id(id)
            .accessibility_label(move || Some(label().into()))
            .min_h(px(34.0))
            .px_3()
            .flex_row()
            .items_center()
            .justify_center()
            .gap_2()
            .rounded(px(crate::ui::controls::FIELD_RADIUS))
            .border_curve(BorderCurve::Continuous)
            .border_1()
            .border_color(move || theme().input)
            .bg(move || theme().card)
            .text_color(move || theme().foreground)
            .hover(|s| s.bg(move || theme().muted))
            .active(|s| s.opacity(BUTTON_ACTIVE_OPACITY))
            .disabled_style(|s| s.bg(move || theme().muted).opacity(BUTTON_DISABLED_OPACITY))
            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
            .transition_colors()
            .duration(feedback_ms)
            .child(icon)
            .child(
                text(label)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .style_when(compact, |s| s.hidden()),
            )
    }

    pub(crate) fn empty(
        icon_id: &'static str,
        icon: &'static str,
        title: impl Fn() -> String + 'static,
        description: impl Fn() -> String + 'static,
    ) -> View {
        view().w_full().max_w(px(480.0)).self_center()
            .min_h(move || px((window().height.0 - 130.0).max(0.0)))
            .py_8().items_center().justify_center().gap_4()
            .child(view().test_id(icon_id)
                .w(px(280.0)).max_w(relative(1.0)).aspect_ratio(256.0 / 144.0)
                .items_center().justify_center()
                .child(svg(move || {
                    let outline = color(theme().input).to_hex();
                    let orange = color(ui_theme::brand_accent()).to_hex();
                    let surface = color(theme().card).to_hex();
                    let paper = color(theme().background).to_hex();
                    let mut dots = String::new();
                    for i in -6..=6 {
                        for j in -3..=3 {
                            if i * i + 3 * j * j < 42 {
                                let _ = write!(dots, r#"<circle cx="{}" cy="{}" r="1.15"/>"#, i * 20, j * 20);
                            }
                        }
                    }
                    ImageSrc::svg_markup(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 144"><g transform="translate(128 72)"><g fill="{outline}">{dots}</g><path d="M-66 38C-113 32-101-30-38-45S79-45 84-16" stroke="{outline}" fill="none" stroke-width="1.4" stroke-dasharray="3 5"/><circle cx="-85" cy="-22" r="5" fill="{orange}" stroke="{paper}" stroke-width="1.5"/><rect x="-45" y="-41" width="90" height="82" rx="20" fill="{surface}" stroke="{outline}" stroke-width="1.5"/><circle cx="77" cy="-37" r="9" fill="{orange}" stroke="{paper}" stroke-width="3"/></g></svg>"#))
                }).absolute().inset_0().w_full().h_full().accessible(false))
                .child(control_icon(icon, 48.0)))
            .child(text(title).role(AccessibilityRole::Header).accessibility_level(2)
                .text_size(px(27.0)).font_weight(FontWeight::SEMIBOLD).text_center())
            .child(text(description).text_base().text_center().text_color(move || theme().muted_foreground))
    }
}

pub(super) fn usage_window(
    store: Store,
    selected: nsh_core::element::LinkedSignal<Option<ProviderKind>>,
) -> impl IntoElement {
    let providers_open = signal(false);
    let width = signal(Points::ZERO);
    let compact = computed(move || panel::compact_header(width.get(), 440.0));
    let quotas = store.quotas_signal();
    let content = element_ref();
    effect(move || {
        let _ = selected.get();
        content.scroll_to(Point::default(), false);
    });
    view()
        .test_id("usage-window")
        .flex_1()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width))
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(header(store, providers_open, compact))
        .child(
            scroll().element_ref(&content).flex_1().w_full().child(
                crate::ui::chat_column().child(
                    when(
                        move || quotas.with(Vec::is_empty),
                        move || {
                            when(store.quota_refreshing_signal(), || {
                                text(crate::i18n::loading_usage)
                                    .test_id("usage-discovering")
                                    .role(AccessibilityRole::Status)
                                    .pt_10()
                                    .text_sm()
                                    .text_color(move || theme().muted_foreground)
                            })
                            .otherwise(move || empty_state(store, providers_open))
                        },
                    )
                    .otherwise(move || quota_table(store, selected)),
                ),
            ),
        )
}

fn spinning_icon(loading: impl Fn() -> bool + 'static) -> impl IntoElement {
    let spin = motion();
    effect(move || {
        if loading() && !reduce_motion() {
            spin.play(MotionPreset::Spin);
        } else {
            spin.reset();
        }
    });
    view()
        .bind_motion(&spin)
        .child(control_icon(REFRESH_ICON, 16.0))
}

fn header(store: Store, open: Signal<bool>, compact: Memo<bool>) -> impl IntoElement {
    let quotas = store.quotas_signal();
    let checking = store.quota_refreshing_signal();
    let refreshing = move || {
        checking.get() || quotas.with(|list| list.iter().any(|q| q.status == QuotaStatus::Loading))
    };
    let global = computed(move || {
        refreshing() && quotas.with(|list| list.iter().all(|q| q.status == QuotaStatus::Loading))
    });
    let count = move || store.quota_enabled_providers_signal().with(Vec::len);
    let trigger = panel::action(
        "usage-providers",
        control_icon(PROVIDERS_ICON, 16.0),
        move || tr("Providers", "智能体"),
        move || compact.get(),
    )
    .accessibility_label(move || {
        Some(
            format!(
                "{} ({}/{})",
                tr("Usage providers", "用量智能体"),
                count(),
                SUPPORTED_PROVIDERS.len()
            )
            .into(),
        )
    })
    .expanded(move || Some(open.get()))
    .style_when(open, |s| {
        s.bg(move || theme().accent)
            .border_color(AdaptiveColor::TRANSPARENT)
            .text_color(ui_theme::accent_ink)
    });
    panel::header(USAGE_ICON, move || tr("Usage", "用量")).child(
        view()
            .window_drag(false)
            .flex_row()
            .items_center()
            .gap_3()
            .child(
                popover()
                    .open(move || Some(open.get()))
                    .on_open_change(move |event: &PopoverEvent| {
                        if let PopoverEvent::OpenChange(next, _) = event {
                            open.set(*next);
                        }
                    })
                    .placement(Placement::Bottom)
                    .align(Align::End)
                    .offset(px(8.0))
                    .margin(px(8.0))
                    .test_id("usage-providers-popover")
                    .trigger(trigger)
                    .child(providers_panel(store, open)),
            )
            .child(
                panel::action(
                    "usage-refresh",
                    spinning_icon(move || global.get()),
                    move || tr("Refresh all", "全部刷新"),
                    move || compact.get(),
                )
                .accessibility_label(move || Some(tr("Refresh all usage", "刷新全部用量").into()))
                .busy(refreshing)
                .disabled(refreshing)
                .on_press(move || store.refresh_quotas()),
            ),
    )
}

fn providers_panel(store: Store, open: Signal<bool>) -> impl IntoElement {
    let enabled = store.quota_enabled_providers_signal();
    view()
        .test_id("usage-providers-panel")
        .w(px(326.0))
        .max_w(move || px((window().width.0 - 24.0).max(0.0)))
        .p_5()
        .rounded_2xl()
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().popover)
        .shadow_lg()
        .text_color(move || theme().foreground)
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    text(move || tr("Usage providers", "用量智能体"))
                        .role(AccessibilityRole::Header)
                        .flex_1()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    text(move || {
                        format!("{}/{}", enabled.with(Vec::len), SUPPORTED_PROVIDERS.len())
                    })
                    .test_id("usage-providers-count")
                    .text_xs()
                    .tabular_nums()
                    .text_color(move || theme().muted_foreground),
                )
                .child(
                    IconButton::new(
                        "usage-providers-close",
                        move || tr("Close", "关闭"),
                        control_icon(CLOSE_ICON, 17.0),
                    )
                    .on_press(move || open.set(false))
                    .into_element(),
                ),
        )
        .child(
            text(move || {
                tr(
                    "Show limits for signed-in agents.",
                    "显示已登录智能体的用量限额。",
                )
            })
            .mt_1()
            .mb_3()
            .text_sm()
            .text_color(move || theme().muted_foreground),
        )
        .child(
            scroll()
                .w_full()
                .max_h(move || px((window().height.0 - 180.0).max(64.0)))
                .children(
                    SUPPORTED_PROVIDERS
                        .iter()
                        .enumerate()
                        .map(|(i, &provider)| {
                            let checked = move || enabled.with(|list| list.contains(&provider));
                            let name = provider.display_name();
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap_4()
                                .child(provider_icon_view(provider, 20.0))
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .min_h(px(47.0))
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .when(i != 0, |row| {
                                            row.border_t_1().border_t_color(move || theme().border)
                                        })
                                        .child(
                                            text(name)
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .text_sm()
                                                .font_weight(FontWeight::MEDIUM),
                                        )
                                        .child(
                                            switch_control(
                                                &format!(
                                                    "usage-provider-toggle-{}",
                                                    provider.as_str()
                                                ),
                                                checked,
                                                move |next: &bool| {
                                                    if *next != checked() {
                                                        store.set_quota_provider_enabled(
                                                            provider, *next,
                                                        );
                                                    }
                                                },
                                                move || {
                                                    Some(
                                                        format!(
                                                            "{} {}",
                                                            name,
                                                            if checked() {
                                                                tr("On", "已开启")
                                                            } else {
                                                                tr("Off", "已关闭")
                                                            }
                                                        )
                                                        .into(),
                                                    )
                                                },
                                            )
                                            .flex_none(),
                                        ),
                                )
                        }),
                ),
        )
}

// The provider and limit columns share the same proportions in every row. A
// narrow pane gets one provider heading above its windows instead of squeezing
// account, meter and reset date into a single line.
const PROVIDER_SHARE: f32 = 0.28;
const LIMIT_SHARE: f32 = 0.21;
const ACTION_WIDTH: f32 = 54.0;
const RESET_SHARE: f32 = 0.15;

fn quota_table(
    store: Store,
    selected: nsh_core::element::LinkedSignal<Option<ProviderKind>>,
) -> impl IntoElement {
    let quotas = computed(move || {
        let selected = selected.get();
        store.quotas_signal().with(|rows| {
            rows.iter()
                .filter(|q| selected.is_none_or(|provider| q.provider == provider))
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    let width = signal(Points::ZERO);
    let narrow = computed(move || width.get().0 < 640.0 * font_scale());
    let clock = store.clock_signal();
    let last_update =
        computed(move || quotas.with(|list| list.iter().filter_map(|q| q.updated_at_ms).max()));
    let heading = |label: fn() -> String| {
        text(label)
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(move || theme().muted_foreground)
    };
    view()
        .test_id("usage-content")
        .w_full()
        .pt_10()
        .pb_8()
        .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width))
        .child(panel::heading(
            move || tr("Plan usage", "套餐用量"),
            move || {
                let _ = clock.get();
                last_update.get().map(updated_label).unwrap_or_default()
            },
        ))
        .child(
            table()
                .test_id("usage-table")
                .w_full()
                .mt_6()
                .accessibility_label(move || Some(tr("Plan usage", "套餐用量").into()))
                .child(
                    table_header()
                        .border_b_1()
                        .border_b_color(move || theme().border)
                        .child(when(
                            move || !narrow.get(),
                            move || {
                                table_row()
                                    .w_full()
                                    .min_h(px(46.0))
                                    .items_center()
                                    .child(
                                        table_head()
                                            .w(relative(PROVIDER_SHARE))
                                            .child(heading(|| tr("Provider", "智能体"))),
                                    )
                                    .child(
                                        table_head()
                                            .w(relative(LIMIT_SHARE))
                                            .child(heading(|| tr("Limit", "限额"))),
                                    )
                                    .child(
                                        table_head().flex_1().child(heading(|| tr("Used", "已用"))),
                                    )
                                    .child(
                                        table_head()
                                            .w(relative(RESET_SHARE))
                                            .items_end()
                                            .child(heading(|| tr("Resets in", "距离重置"))),
                                    )
                                    .child(table_head().w(px(ACTION_WIDTH)))
                            },
                        )),
                )
                .child(each(
                    quotas,
                    |quota| quota.provider,
                    move |quota, _| provider_group(store, quota, narrow),
                )),
        )
        .child(
            view()
                .mt_8()
                .flex_row()
                .items_center()
                .gap_3()
                .text_color(move || theme().muted_foreground)
                .child(control_icon(INFO_ICON, 16.0))
                .child(
                    text(move || {
                        tr(
                            "Usage refreshes every five minutes for the agents you select.",
                            "后台每 5 分钟自动刷新一次所选智能体的用量。",
                        )
                    })
                    .flex_1()
                    .text_sm(),
                ),
        )
}

fn provider_group(
    store: Store,
    quota: ReadSignal<ProviderQuota>,
    narrow: Memo<bool>,
) -> impl IntoElement {
    let provider = quota.with_untracked(|q| q.provider);
    let loading = computed(move || quota.with(|q| q.status == QuotaStatus::Loading));
    let no_windows = move || quota.with(|q| q.windows.is_empty());
    let refresh = move || {
        IconButton::new(
            format!("usage-card-refresh-{}", provider.as_str()),
            move || {
                format!(
                    "{} {} {}",
                    tr("Refresh", "刷新"),
                    provider.display_name(),
                    tr("usage", "用量")
                )
            },
            spinning_icon(move || loading.get()),
        )
        .size(ControlSize::Lg)
        .disabled(move || loading.get())
        .on_press(move || store.refresh_provider_quota(provider))
        .into_element()
    };
    let identity = move || {
        let clock = store.clock_signal();
        view()
            .flex_row()
            .items_start()
            .gap_3()
            .pr_3()
            .child(agent_icon_tile(provider, 40.0))
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap_1()
                    .child(
                        text(provider.display_name())
                            .text_size(px(15.0))
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(when(
                        move || quota.with(|q| q.plan.is_some()),
                        move || {
                            text(move || quota.with(|q| q.plan.clone().unwrap_or_default()))
                                .test_id("usage-plan")
                                .text_size(px(13.0))
                                .text_color(move || theme().muted_foreground)
                                .truncate()
                        },
                    ))
                    .child(when(
                        move || {
                            quota.with(|q| {
                                q.account.is_some()
                                    || q.status == QuotaStatus::Error && q.updated_at_ms.is_some()
                            })
                        },
                        move || {
                            text(move || {
                                let _ = clock.get();
                                quota.with(|q| {
                                    [
                                        q.account.clone().filter(|s| !s.is_empty()),
                                        q.updated_at_ms.map(updated_label),
                                    ]
                                    .into_iter()
                                    .flatten()
                                    .collect::<Vec<_>>()
                                    .join(" · ")
                                })
                            })
                            .text_xs()
                            .text_color(move || theme().muted_foreground)
                            .truncate()
                        },
                    )),
            )
    };
    let provider_header = move || no_windows() || narrow.get();
    table_body()
        .test_id(&format!("usage-card-{}", provider.as_str()))
        .w_full()
        .py_6()
        .border_b_1()
        .border_b_color(move || theme().border)
        .child(when(provider_header, move || {
            table_row()
                .w_full()
                .items_center()
                .pb_2()
                .child(table_cell().flex_1().min_w(px(0.0)).child(identity()))
                .child(
                    table_cell()
                        .w(px(ACTION_WIDTH))
                        .items_end()
                        .child(refresh()),
                )
        }))
        .child(each(
            move || quota.with(|q| q.windows.clone()),
            |window| window.id.clone(),
            move |window, index| {
                let id = window.with_untracked(|w| w.id.clone());
                view()
                    .test_id(&format!("usage-window-{}-{id}", provider.as_str()))
                    .w_full()
                    .child(
                        when(
                            move || narrow.get(),
                            move || {
                                view()
                                    .w_full()
                                    .py_2()
                                    .gap_1()
                                    .child(
                                        view()
                                            .w_full()
                                            .flex_row()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                text(move || window.with(window_label))
                                                    .text_sm()
                                                    .font_weight(FontWeight::MEDIUM),
                                            )
                                            .child(view().flex_1())
                                            .child(
                                                text(move || {
                                                    let _ = store.clock_signal().get();
                                                    let reset = window.with(|w| w.resets_at_ms);
                                                    reset_label(now_unix_ms(), reset, true)
                                                })
                                                .text_sm()
                                                .tabular_nums()
                                                .text_right()
                                                .text_color(move || theme().muted_foreground),
                                            ),
                                    )
                                    .child(window_usage(provider, window))
                            },
                        )
                        .otherwise(move || {
                            let first = move || index.get() == 0;
                            table_row()
                                .w_full()
                                .min_h(px(45.0))
                                .items_center()
                                .py_1()
                                .child(
                                    table_cell()
                                        .w(relative(PROVIDER_SHARE))
                                        .child(when(first, identity)),
                                )
                                .child(
                                    table_cell()
                                        .w(relative(LIMIT_SHARE))
                                        .pr_3()
                                        .child(text(move || window.with(window_label)).text_sm()),
                                )
                                .child(
                                    table_cell()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .child(window_usage(provider, window)),
                                )
                                .child(
                                    table_cell().w(relative(RESET_SHARE)).pl_2().child(
                                        text(move || {
                                            let _ = store.clock_signal().get();
                                            let reset = window.with(|w| w.resets_at_ms);
                                            reset_label(now_unix_ms(), reset, false)
                                        })
                                        .text_sm()
                                        .tabular_nums()
                                        .text_right()
                                        .text_color(move || theme().muted_foreground),
                                    ),
                                )
                                .child(
                                    table_cell()
                                        .w(px(ACTION_WIDTH))
                                        .items_end()
                                        .child(when(first, refresh)),
                                )
                        }),
                    )
            },
        ))
        .child(when(
            move || no_windows() && quota.with(|q| q.status != QuotaStatus::Error),
            move || {
                table_row().child(
                    table_cell().flex_1().child(
                        when(
                            move || loading.get(),
                            move || {
                                text(crate::i18n::loading_usage)
                                    .test_id("usage-loading")
                                    .text_sm()
                                    .text_color(move || theme().muted_foreground)
                            },
                        )
                        .otherwise(move || {
                            text(move || {
                                tr(
                                    "No usage limits are reported for this plan.",
                                    "此套餐未返回用量限额。",
                                )
                            })
                            .text_sm()
                            .text_color(move || theme().muted_foreground)
                        }),
                    ),
                )
            },
        ))
        .child(when(
            move || quota.with(|q| q.status == QuotaStatus::Error),
            move || {
                table_row()
                    .test_id("usage-error")
                    .w_full()
                    .items_center()
                    .gap_2()
                    .pt_2()
                    .style_when(
                        move || !provider_header(),
                        |s| s.pl(relative(PROVIDER_SHARE)).pr(px(ACTION_WIDTH)),
                    )
                    .child(
                        table_cell()
                            .text_color(move || theme().destructive)
                            .child(control_icon(panel::WARNING_ICON, 16.0)),
                    )
                    .child(
                        table_cell()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(
                                text(move || {
                                    quota.with(|q| error_message(provider, q.error.as_ref()))
                                })
                                .role(AccessibilityRole::Alert)
                                .text_size(px(13.0))
                                .text_color(move || theme().destructive),
                            )
                            .child(when(
                                move || !no_windows(),
                                move || {
                                    text(move || {
                                        tr("Showing the last known values.", "显示上次获取的用量。")
                                    })
                                    .text_xs()
                                    .text_color(move || theme().muted_foreground)
                                },
                            )),
                    )
                    .child(
                        table_cell().child(
                            Button::tr("Retry", "重试")
                                .tone(ButtonTone::Ghost)
                                .test_id("usage-retry")
                                .on_press(move || store.refresh_provider_quota(provider))
                                .into_element(),
                        ),
                    )
            },
        ))
}

fn window_usage(provider: ProviderKind, window: ReadSignal<QuotaWindow>) -> impl IntoElement {
    let pct = computed(move || {
        window.with(|w| w.used_percent.filter(|p| p.is_finite()).map(percent_int))
    });
    let amount = computed(move || window.with(amount_label));
    let warning = move || pct.get().is_some_and(|p| p >= 70);
    view()
        .w_full()
        .gap_1()
        .child(when(
            move || pct.get().is_some(),
            move || {
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(
                        progress()
                            .flex_1()
                            .min_w(px(0.0))
                            .accessibility_label(move || {
                                Some(
                                    format!(
                                        "{} · {}",
                                        provider.display_name(),
                                        window.with(window_label)
                                    )
                                    .into(),
                                )
                            })
                            .value(move || {
                                window.with(|w| w.used_percent.unwrap_or_default() as f32)
                            })
                            .track_style(|s| s.h(px(6.0)).rounded_full().bg(move || theme().muted))
                            .indicator_style(move |s| {
                                s.h_full().rounded_full().bg(move || {
                                    if warning() {
                                        ui_theme::brand_accent()
                                    } else {
                                        theme().primary
                                    }
                                })
                            }),
                    )
                    .child(
                        text(move || format!("{}%", pct.get().unwrap_or_default()))
                            .min_w(px(44.0))
                            .text_right()
                            .font_family("monospace")
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || {
                                if warning() {
                                    ui_theme::accent_ink()
                                } else {
                                    theme().foreground
                                }
                            }),
                    )
            },
        ))
        .child(when(
            move || amount.with(Option::is_some) || pct.get().is_none(),
            move || {
                text(move || {
                    amount
                        .get()
                        .unwrap_or_else(|| tr("Usage unknown", "用量未知"))
                })
                .tabular_nums()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .style_when(
                    move || pct.get().is_some(),
                    |s| s.text_xs().text_color(move || theme().muted_foreground),
                )
            },
        ))
}

fn empty_state(store: Store, open: Signal<bool>) -> impl IntoElement {
    let no_providers = move || store.quota_enabled_providers_signal().with(Vec::is_empty);
    panel::empty("usage-empty-icon", USAGE_ICON, move || tr("No usage data", "暂无用量数据"), move || {
        if no_providers() {
            tr("No agents are selected for usage.", "未选择需要展示用量的智能体。")
        } else {
            tr("Choose which signed-in agents to track. Your credentials stay on this computer.", "选择需要查看用量的已登录智能体。登录凭据仅保存在本机。")
        }
    }).child(view().mt_4().flex_row().flex_wrap().justify_center().gap_3()
        .child(panel::action("usage-empty-choose", control_icon(PROVIDERS_ICON, 16.0), move || tr("Choose agents…", "选择智能体…"), || false)
            .min_h(px(40.0)).px_6().bg(move || theme().primary).text_color(move || theme().primary_foreground)
            .border_color(AdaptiveColor::TRANSPARENT).hover(|s| s.bg(move || theme().primary.opacity(0.9)))
            .on_press(move || open.set(true)))
        .child(when(move || !no_providers(), move || Button::tr("Refresh", "刷新").size(ControlSize::Lg)
            .tone(ButtonTone::Outline).test_id("usage-empty-refresh").on_press(move || store.refresh_quotas()).into_element())))
}

fn updated_label(ms: u64) -> String {
    format!(
        "{} {}",
        tr("Updated", "更新于"),
        ago_label(now_unix_ms().saturating_sub(ms) / 1000)
    )
}

fn window_label(window: &QuotaWindow) -> String {
    match window.id.as_str() {
        FIVE_HOUR_WINDOW => tr("5-hour limit", "5 小时限额"),
        WEEKLY_WINDOW => tr("Weekly limit", "每周限额"),
        MONTHLY_WINDOW => tr("Monthly limit", "每月限额"),
        CREDITS_WINDOW => tr("Credits", "额度"),
        ADD_ON_CREDITS_WINDOW => tr("Add-on credits", "附加额度"),
        SHARED_CREDITS_WINDOW => tr("Shared credits", "共享额度"),
        TOTAL_CREDITS_WINDOW => tr("Total credits", "总额度"),
        EXTRA_CREDITS_WINDOW => tr("Extra credits", "额外额度"),
        PREPAID_CREDITS_WINDOW => tr("Prepaid credits", "预付费额度"),
        "extra_usage" => tr("Extra usage", "额外用量"),
        "fable_weekly" => tr("Fable weekly", "Fable 每周限额"),
        _ => window.label.clone().unwrap_or_else(|| window.id.clone()),
    }
}

fn amount_label(window: &QuotaWindow) -> Option<String> {
    let remaining = window.remaining?;
    let unit = window.unit.as_deref()?;
    if let Some(limit) = window.limit {
        return Some(match unit {
            "credits" => format!(
                "{} / {} credits",
                format_amount(remaining),
                format_amount(limit)
            ),
            "usd" => format!("${} / ${}", format_amount(remaining), format_amount(limit)),
            "cny" => format!("¥{} / ¥{}", format_amount(remaining), format_amount(limit)),
            other => format!(
                "{} / {} {other}",
                format_amount(remaining),
                format_amount(limit)
            ),
        });
    }
    Some(match unit {
        "credits" => format!("{} credits", format_amount(remaining)),
        "usd" => format!("${}", format_amount(remaining)),
        "cny" => format!("¥{}", format_amount(remaining)),
        "eur" => format!("€{}", format_amount(remaining)),
        other => format!(
            "{} {}",
            format_amount(remaining),
            other.to_ascii_uppercase()
        ),
    })
}

fn error_message(provider: ProviderKind, error: Option<&QuotaError>) -> String {
    let chinese = crate::i18n::chinese();
    let name = provider.display_name();
    match error {
        Some(QuotaError::NotSignedIn) => {
            if chinese {
                format!("本机尚未登录 {name}。请先使用 {name} CLI 登录，然后刷新。")
            } else {
                format!(
                    "{name} is not signed in on this machine. Sign in with the {name} CLI, then refresh."
                )
            }
        }
        Some(QuotaError::Unauthorized) => {
            if chinese {
                format!("{name} 拒绝了已保存的登录状态，请重新通过 CLI 登录后刷新。")
            } else {
                format!(
                    "{name} rejected the saved sign-in. Sign in again with the CLI, then refresh."
                )
            }
        }
        Some(QuotaError::NoSubscription) => {
            if chinese {
                format!("未找到此账号有效的 {name} 订阅。")
            } else {
                format!("No active {name} subscription was found for this account.")
            }
        }
        Some(QuotaError::UnsupportedPlan { plan_id }) => {
            if chinese {
                format!("暂不支持此 {name} 套餐（{plan_id}）。")
            } else {
                format!("This {name} plan ({plan_id}) isn't supported yet.")
            }
        }
        Some(QuotaError::RateLimited { .. }) => {
            if chinese {
                format!("{name} 暂时限制了用量查询，请稍后重试。")
            } else {
                format!("{name} is rate limiting usage checks. Try again shortly.")
            }
        }
        Some(QuotaError::Http { status }) => {
            if chinese {
                format!("{name} 返回错误（HTTP {status}），请稍后重试。")
            } else {
                format!("{name} returned an error (HTTP {status}). Try again later.")
            }
        }
        Some(QuotaError::Timeout) => tr(
            "Usage check timed out. Try again.",
            "用量查询超时，请重试。",
        )
        .to_owned(),
        Some(QuotaError::Network) => {
            if chinese {
                format!("无法连接 {name}，请检查网络后重试。")
            } else {
                format!("Couldn't reach {name}. Check your connection and try again.")
            }
        }
        Some(QuotaError::InvalidResponse) => {
            if chinese {
                format!("{name} 返回了无法识别的用量数据。")
            } else {
                format!("{name} returned an unexpected usage response.")
            }
        }
        None => tr("Couldn't refresh usage.", "无法刷新用量。").to_owned(),
    }
}

fn percent_int(value: f64) -> u8 {
    if !value.is_finite() {
        return 0;
    }
    value.round().clamp(0.0, 100.0) as u8
}

fn format_amount(value: f64) -> String {
    if !value.is_finite() {
        return "—".to_owned();
    }
    let rounded = (value * 10_000.0).round() / 10_000.0;
    if (rounded - rounded.round()).abs() < 1e-9 {
        return format!("{}", rounded.round() as i64);
    }
    let mut text = format!("{rounded:.4}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

fn reset_label(now_ms: u64, resets_at_ms: Option<u64>, include_label: bool) -> String {
    let Some(reset) = resets_at_ms else {
        return String::new();
    };
    if reset <= now_ms {
        return tr("Resets soon", "即将重置");
    }
    let seconds = (reset - now_ms) / 1000;
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;
    let span = if days > 0 {
        if crate::i18n::chinese() {
            format!("{days} 天 {hours} 小时")
        } else {
            format!("{days}d {hours}h")
        }
    } else if hours > 0 {
        if crate::i18n::chinese() {
            format!("{hours} 小时 {minutes} 分钟")
        } else {
            format!("{hours}h {minutes}m")
        }
    } else if crate::i18n::chinese() {
        format!("{} 分钟", minutes.max(1))
    } else {
        format!("{}m", minutes.max(1))
    };
    if include_label {
        format!("{} {span}", tr("Resets in", "距离重置"))
    } else {
        span
    }
}

fn ago_label(seconds: u64) -> String {
    if seconds < 60 {
        return tr("just now", "刚刚");
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return if crate::i18n::chinese() {
            format!("{minutes} 分钟前")
        } else {
            format!("{minutes}m ago")
        };
    }
    let hours = minutes / 60;
    if hours < 24 {
        return if crate::i18n::chinese() {
            format!("{hours} 小时前")
        } else {
            format!("{hours}h ago")
        };
    }
    let days = hours / 24;
    if crate::i18n::chinese() {
        format!("{days} 天前")
    } else {
        format!("{days}d ago")
    }
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}
