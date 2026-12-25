//! Usage window: provider subscription quota cards.

use std::time::{SystemTime, UNIX_EPOCH};

use nsh_base::theme;
use nsh_base::{PopoverEvent, button, popover};
use nsh_core::prelude::*;

use peno_daemon::quota::{
    ADD_ON_CREDITS_WINDOW, CREDITS_WINDOW, EXTRA_CREDITS_WINDOW, FIVE_HOUR_WINDOW, MONTHLY_WINDOW,
    PREPAID_CREDITS_WINDOW, ProviderQuota, QuotaError, QuotaStatus, QuotaWindow,
    SHARED_CREDITS_WINDOW, SUPPORTED_PROVIDERS, TOTAL_CREDITS_WINDOW, WEEKLY_WINDOW,
};

use super::controls::{
    Button, ControlSize, IconButton, agent_icon_tile, control_icon, switch_control,
};
use crate::agent::provider::ProviderKind;
use crate::i18n::tr;
use crate::state::Store;

const USAGE_WARNING_COLOR: AdaptiveColor = AdaptiveColor::rgb(0xb7791f, 0xe0a84f);
const USAGE_CRITICAL_COLOR: AdaptiveColor = AdaptiveColor::rgb(0xc05a52, 0xe39b93);

const REFRESH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/></svg>"#;
const PROVIDERS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="21" x2="14" y1="4" y2="4"/><line x1="10" x2="3" y1="4" y2="4"/><line x1="21" x2="12" y1="12" y2="12"/><line x1="8" x2="3" y1="12" y2="12"/><line x1="21" x2="16" y1="20" y2="20"/><line x1="12" x2="3" y1="20" y2="20"/><line x1="14" x2="14" y1="2" y2="6"/><line x1="8" x2="8" y1="10" y2="14"/><line x1="16" x2="16" y1="18" y2="22"/></svg>"#;

pub(crate) fn usage_tone(pct: Option<u8>, normal: AdaptiveColor) -> AdaptiveColor {
    match pct {
        Some(pct) if pct >= 90 => USAGE_CRITICAL_COLOR,
        Some(pct) if pct >= 70 => USAGE_WARNING_COLOR,
        _ => normal,
    }
}

pub(crate) fn usage_window(store: Store) -> impl IntoElement {
    let providers_open = signal(false);
    view()
        .test_id("usage-window")
        .flex_1()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .flex_col()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(header(store, providers_open))
        .child(
            scroll().flex_1().w_full().child(
                view()
                    .w_full()
                    .max_w(px(1360.0))
                    .px(px(24.0))
                    .py(px(18.0))
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        text(move || {
                            tr(
                                "Subscription usage and quota windows from the sign-ins on this machine. Usage refreshes in the background every 5 minutes.",
                                "查看本机已登录服务的套餐用量与额度窗口。后台每 5 分钟自动刷新一次。",
                            )
                        })
                        .text_size(px(12.5))
                        .text_color(move || theme().muted_foreground),
                    )
                    .child(when(
                        move || store.quotas_signal().get().is_empty(),
                        move || empty_state(store, providers_open),
                    ))
                    .child(
                        view()
                            .w_full()
                            .grid()
                            .grid_template_columns("repeat(auto-fill, minmax(330px, 1fr))")
                            .gap(px(14.0))
                            .items_stretch()
                            .child(each(
                                move || store.quotas_signal().get(),
                                |quota| quota.provider.as_str(),
                                move |quota, _| {
                                    let spin = motion();
                                    effect(move || {
                                        if quota.get().status != QuotaStatus::Loading {
                                            spin.reset();
                                        }
                                    });
                                    dynamic(move || quota_card(store, quota.get(), spin).into_element())
                                },
                            )),
                    ),
            ),
        )
}

fn header(store: Store, providers_open: Signal<bool>) -> impl IntoElement {
    let refreshing = move || {
        store
            .quotas_signal()
            .get()
            .iter()
            .any(|quota| quota.status == QuotaStatus::Loading)
    };
    let spin = motion();
    effect(move || {
        let quotas = store.quotas_signal().get();
        let global = !quotas.is_empty()
            && quotas
                .iter()
                .all(|quota| quota.status == QuotaStatus::Loading);
        if global && !reduce_motion() {
            spin.play(MotionPreset::Spin);
        } else {
            spin.reset();
        }
    });
    view()
        .w_full()
        .h(px(48.0))
        .flex_none()
        .px(px(24.0))
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .window_drag(true)
        .child(
            text(move || tr("Usage", "用量"))
                .role(AccessibilityRole::Header)
                .accessibility_level(1)
                .text_size(px(14.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground)
                .truncate(),
        )
        .child(view().flex_1())
        .child(providers_picker(store, providers_open))
        .child(
            IconButton::new(
                "usage-refresh",
                move || tr("Refresh all usage", "刷新全部用量").to_owned(),
                view()
                    .bind_motion(&spin)
                    .child(control_icon(REFRESH_ICON, 15.0)),
            )
            .size(ControlSize::Md)
            .disabled(refreshing)
            .on_press(move || store.refresh_quotas())
            .into_element(),
        )
}

fn providers_picker(store: Store, open: Signal<bool>) -> impl IntoElement {
    popover()
        .open(move || Some(open.get()))
        .on_open_change(move |event: &PopoverEvent| {
            if let PopoverEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .placement(Placement::Bottom)
        .align(Align::End)
        .offset(Points(8.0))
        .margin(Points(8.0))
        .test_id("usage-providers-popover")
        .trigger(providers_trigger(store, open))
        .child(providers_panel(store))
}

fn providers_trigger(store: Store, open: Signal<bool>) -> impl IntoElement {
    let count = move || store.quota_enabled_providers_signal().get().len();
    button()
        .test_id("usage-providers")
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{} ({}/{})",
                tr("Usage providers", "用量智能体"),
                count(),
                SUPPORTED_PROVIDERS.len()
            )))
        })
        .expanded(move || Some(open.get()))
        .w(px(28.0))
        .h(px(28.0))
        .rounded(px(8.0))
        .border_curve(BorderCurve::Continuous)
        .flex_row()
        .items_center()
        .justify_center()
        .bg(move || {
            if open.get() {
                theme().foreground.opacity(0.10)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(move || theme().foreground.opacity(0.08)))
        .active(|s| s.opacity(0.65))
        .transition_colors()
        .cursor_pointer()
        .text_color(move || theme().muted_foreground)
        .child(control_icon(PROVIDERS_ICON, 15.0))
}

fn providers_panel(store: Store) -> impl IntoElement {
    let enabled = store.quota_enabled_providers_signal();
    let count = move || enabled.get().len();
    view()
        .test_id("usage-providers-panel")
        .w(px(300.0))
        .p(px(8.0))
        .rounded(px(14.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.45))
        .bg(move || theme().card)
        .shadow_md()
        .flex_col()
        .child(
            view()
                .w_full()
                .px(px(8.0))
                .pt(px(6.0))
                .pb(px(8.0))
                .flex_col()
                .gap(px(4.0))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(move || tr("Usage providers", "用量智能体"))
                                .flex_1()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(move || format!("{}/{}", count(), SUPPORTED_PROVIDERS.len()))
                                .test_id("usage-providers-count")
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(
                    text(move || {
                        tr(
                            "Only enabled agents are fetched by default. Choose which agents include usage.",
                            "默认只获取并展示已启用智能体的用量，可在这里单独调整。",
                        )
                    })
                    .text_size(px(11.5))
                    .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            view()
                .w_full()
                .flex_col()
                .child(each(
                    move || SUPPORTED_PROVIDERS.to_vec(),
                    |provider| provider.as_str(),
                    move |provider, _| provider_row(store, provider.get(), enabled),
                )),
        )
}

fn provider_row(
    store: Store,
    provider: ProviderKind,
    enabled: Signal<Vec<ProviderKind>>,
) -> impl IntoElement {
    let checked = move || enabled.get().contains(&provider);
    let toggle_id = format!("usage-provider-toggle-{}", provider.as_str());
    let name = provider.display_name();
    view()
        .w_full()
        .h(px(34.0))
        .flex_row()
        .items_center()
        .gap(px(9.0))
        .px(px(8.0))
        .rounded(px(8.0))
        .hover(|s| s.bg(move || theme().foreground.opacity(0.05)))
        .child(agent_icon_tile(provider, 22.0))
        .child(
            text(move || name.to_owned())
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().foreground)
                .truncate(),
        )
        .child(
            switch_control(
                &toggle_id,
                checked,
                move |next: &bool| {
                    if *next != checked() {
                        store.set_quota_provider_enabled(provider, *next);
                    }
                },
                move || {
                    Some(SharedString::from(format!(
                        "{} {}",
                        name,
                        if checked() {
                            tr("On", "已开启")
                        } else {
                            tr("Off", "已关闭")
                        }
                    )))
                },
            )
            .flex_none(),
        )
}

fn quota_card(store: Store, quota: ProviderQuota, spin: Motion) -> impl IntoElement {
    let provider = quota.provider;
    let has_windows = !quota.windows.is_empty();
    let loading = quota.status == QuotaStatus::Loading;
    let status = quota.status;
    let test_id = format!("usage-card-{}", provider.as_str());
    view()
        .test_id(&test_id)
        .w_full()
        .rounded(px(18.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.45))
        .bg(move || theme().card.opacity(0.82))
        .overflow_hidden()
        .child(
            view()
                .w_full()
                .p(px(18.0))
                .flex_col()
                .gap(px(14.0))
                .child(card_header(store, &quota, spin))
                .child(if has_windows {
                    windows_block(store, &quota, spin).into_element()
                } else if loading {
                    loading_state().into_element()
                } else if status == QuotaStatus::Error {
                    error_state(store, &quota, spin).into_element()
                } else {
                    no_limits_state().into_element()
                }),
        )
}

fn card_header(store: Store, quota: &ProviderQuota, spin: Motion) -> impl IntoElement {
    let provider = quota.provider;
    let plan = quota.plan.clone();
    let has_plan = plan.is_some();
    let plan_for_badge = plan.clone();
    let account = quota.account.clone();
    let updated = quota.updated_at_ms;
    let has_meta = account.is_some() || updated.is_some();
    let loading = quota.status == QuotaStatus::Loading;
    view()
        .w_full()
        .flex_row()
        .items_start()
        .gap(px(10.0))
        .child(agent_icon_tile(provider, 36.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .gap(px(4.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .flex_wrap()
                        .child(
                            text(move || provider.display_name().to_owned())
                                .text_size(px(14.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(when(
                            move || has_plan,
                            move || plan_badge(plan_for_badge.clone().unwrap_or_default()),
                        )),
                )
                .child(when(
                    move || has_meta,
                    move || meta_line(store, account.clone(), updated),
                )),
        )
        .child(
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
                view()
                    .bind_motion(&spin)
                    .child(control_icon(REFRESH_ICON, 14.0)),
            )
            .size(ControlSize::Md)
            .disabled(move || loading)
            .on_press(move || refresh_provider(store, provider, spin))
            .into_element(),
        )
}

fn refresh_provider(store: Store, provider: ProviderKind, spin: Motion) {
    if !reduce_motion() {
        spin.play(MotionPreset::Spin);
    }
    store.refresh_provider_quota(provider);
    let loading = store.quotas_signal().with_untracked(|quotas| {
        quotas
            .iter()
            .any(|quota| quota.provider == provider && quota.status == QuotaStatus::Loading)
    });
    if !loading {
        spin.reset();
    }
}

fn plan_badge(plan: String) -> impl IntoElement {
    view()
        .test_id("usage-plan")
        .px(px(8.0))
        .h(px(20.0))
        .flex_row()
        .items_center()
        .rounded(px(6.0))
        .border_1()
        .border_color(move || theme().primary.opacity(0.25))
        .bg(move || theme().primary.opacity(0.08))
        .child(
            text(move || plan.clone())
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().primary),
        )
}

fn meta_line(
    store: Store,
    account: Option<String>,
    updated_at_ms: Option<u64>,
) -> impl IntoElement {
    let clock = store.clock_signal();
    text(move || {
        let mut parts = Vec::new();
        if let Some(account) = account.clone().filter(|account| !account.is_empty()) {
            parts.push(account);
        }
        if let Some(updated_at_ms) = updated_at_ms {
            let _ = clock.get();
            parts.push(format!(
                "{} {}",
                tr("Updated", "更新于"),
                ago_label(now_unix_ms().saturating_sub(updated_at_ms) / 1000)
            ));
        }
        parts.join(" · ")
    })
    .text_size(px(11.5))
    .text_color(move || theme().muted_foreground)
    .truncate()
}

fn windows_block(store: Store, quota: &ProviderQuota, spin: Motion) -> impl IntoElement {
    let mut block = view().w_full().flex_col().gap(px(14.0));
    if quota.status == QuotaStatus::Error {
        block = block.child(error_banner(
            store,
            quota.provider,
            quota.error.as_ref(),
            spin,
        ));
    }
    let mut rows = view().w_full().flex_col().gap(px(12.0));
    for window in quota.windows.clone() {
        rows = rows.child(window_row(store, quota.provider, window));
    }
    block.child(rows)
}

fn window_row(store: Store, provider: ProviderKind, window: QuotaWindow) -> impl IntoElement {
    let id = window.id.clone();
    let label = window_label(&window);
    let pct = window.used_percent.map(percent_int);
    let resets_at = window.resets_at_ms;
    let amount = amount_label(&window);
    let balance_amount = amount.clone();
    let has_amount = amount.is_some();
    let balance_only = window.used_percent.is_none()
        && window.used.is_none()
        && window.limit.is_none()
        && window.remaining.is_some();
    let used_fraction = (window.used_percent.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32;
    let tone = move || usage_tone(pct, theme().primary);
    let clock = store.clock_signal();
    let row_test_id = format!("usage-window-{}-{id}", provider.as_str());
    let mut row = view()
        .test_id(&row_test_id)
        .w_full()
        .flex_col()
        .gap(px(7.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    text(move || label.clone())
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().foreground)
                        .truncate(),
                )
                .child(when(
                    move || !balance_only && resets_at.is_some(),
                    move || {
                        text(move || {
                            let _ = clock.get();
                            reset_label(now_unix_ms(), resets_at)
                        })
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground)
                    },
                ))
                .child(when(
                    move || balance_only && has_amount,
                    move || {
                        let value = balance_amount.clone();
                        text(move || value.clone().unwrap_or_default())
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || theme().foreground)
                    },
                )),
        );
    if !balance_only {
        row = row.child(progress_bar(used_fraction, tone)).child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    text(move || match pct {
                        Some(used) => {
                            let remaining = 100u8.saturating_sub(used);
                            if crate::i18n::chinese() {
                                format!("已用 {used}% · 剩余 {remaining}%")
                            } else {
                                format!("{used}% used · {remaining}% remaining")
                            }
                        }
                        None => tr("Usage unknown", "用量未知"),
                    })
                    .text_size(px(11.5))
                    .text_color(move || theme().muted_foreground),
                )
                .child(view().flex_1())
                .child(when(
                    move || has_amount,
                    move || {
                        let value = amount.clone();
                        text(move || value.clone().unwrap_or_default())
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || theme().foreground)
                    },
                )),
        );
    }
    row
}

fn progress_bar(fraction: f32, color: impl Fn() -> AdaptiveColor + 'static) -> impl IntoElement {
    let mut track = view()
        .w_full()
        .h(px(6.0))
        .rounded_full()
        .overflow_hidden()
        .flex_row()
        .bg(move || theme().muted.opacity(0.75));
    if fraction > 0.0 {
        track = track.child(
            view()
                .flex_none()
                .h_full()
                .w(relative(fraction.min(1.0)))
                .rounded_full()
                .bg(color),
        );
    }
    track
}

fn loading_state() -> impl IntoElement {
    view()
        .test_id("usage-loading")
        .w_full()
        .flex_col()
        .gap(px(10.0))
        .child(
            text(move || tr("Loading usage…", "正在读取用量…"))
                .text_size(px(12.5))
                .text_color(move || theme().muted_foreground),
        )
        .child(skeleton_bar())
        .child(skeleton_bar())
        .child(skeleton_bar())
}

fn skeleton_bar() -> impl IntoElement {
    view()
        .w_full()
        .h(px(42.0))
        .rounded(px(11.0))
        .bg(move || theme().muted.opacity(0.45))
}

fn error_state(store: Store, quota: &ProviderQuota, spin: Motion) -> impl IntoElement {
    error_banner(store, quota.provider, quota.error.as_ref(), spin)
}

fn error_banner(
    store: Store,
    provider: ProviderKind,
    error: Option<&QuotaError>,
    spin: Motion,
) -> impl IntoElement {
    let message = error_message(provider, error);
    view()
        .test_id("usage-error")
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(12.0))
        .py(px(10.0))
        .rounded(px(11.0))
        .border_1()
        .border_color(move || theme().destructive.opacity(0.45))
        .bg(move || theme().destructive.opacity(0.10))
        .child(
            text(move || message.clone())
                .flex_1()
                .text_size(px(12.5))
                .text_color(move || theme().destructive),
        )
        .child(
            Button::tr("Retry", "重试")
                .size(ControlSize::Md)
                .test_id("usage-retry")
                .on_press(move || refresh_provider(store, provider, spin))
                .into_element(),
        )
}

fn no_limits_state() -> impl IntoElement {
    text(move || {
        tr(
            "No usage limits are reported for this plan.",
            "此套餐未返回用量限额。",
        )
    })
    .text_size(px(12.5))
    .text_color(move || theme().muted_foreground)
}

fn empty_state(store: Store, providers_open: Signal<bool>) -> impl IntoElement {
    let no_providers = move || store.quota_enabled_providers_signal().get().is_empty();
    view()
        .w_full()
        .max_w(px(520.0))
        .rounded(px(18.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.45))
        .bg(move || theme().card.opacity(0.82))
        .p(px(20.0))
        .flex_col()
        .gap(px(10.0))
        .child(
            text(move || {
                if no_providers() {
                    tr(
                        "No agents are selected for usage.",
                        "未选择需要展示用量的智能体。",
                    )
                } else {
                    tr("Usage data isn't available yet.", "暂未获取到用量数据。")
                }
            })
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(move || theme().foreground),
        )
        .child(when(no_providers, move || {
            Button::tr("Choose agents", "选择智能体")
                .size(ControlSize::Md)
                .test_id("usage-empty-choose")
                .on_press(move || providers_open.set(true))
                .into_element()
        }))
        .child(when(
            move || !no_providers(),
            move || {
                Button::tr("Refresh", "刷新")
                    .size(ControlSize::Md)
                    .test_id("usage-empty-refresh")
                    .on_press(move || store.refresh_quotas())
                    .into_element()
            },
        ))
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

fn reset_label(now_ms: u64, resets_at_ms: Option<u64>) -> String {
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
    format!("{} {span}", tr("Resets in", "距离重置"))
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
