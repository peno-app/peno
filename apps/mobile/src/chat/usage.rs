//! Subtle inline usage strip on Home plus a per-provider detail bottom sheet.
//! Quota state only updates `quotas`, `provider_icons` and `usage_sheet`; session views stay untouched.

use super::*;
use crate::ui::usage as ui;
use probe::app::{ProviderQuota, QuotaError, QuotaStatus, QuotaWindow};

/// Client-side ceiling on how long Home quota cards may stay `Loading` without a
/// non-loading `View::Usage` update. Mirrors the daemon's 20s refresh timeout,
/// giving the host's `timeout` push a 2s grace window to arrive first.
const USAGE_LOADING_TIMEOUT: Duration = Duration::from_secs(22);

fn now_ms() -> u64 {
    chrono::Utc::now().timestamp_millis().max(0) as u64
}

fn percent_int(value: f64) -> u8 {
    if value.is_finite() {
        value.round().clamp(0.0, 100.0) as u8
    } else {
        0
    }
}

fn is_balance_only(window: &QuotaWindow) -> bool {
    window.used_percent.is_none()
        && window.used.is_none()
        && window.limit.is_none()
        && window.remaining.is_some()
}

fn window_amount(window: &QuotaWindow) -> Option<String> {
    window
        .remaining
        .map(|remaining| i18n::usage_amount(remaining, window.limit, window.unit.as_deref()))
}

/// Most constrained window share for the glanceable chip summary.
fn peak_used(quota: &ProviderQuota) -> Option<u8> {
    quota
        .windows
        .iter()
        .filter_map(|w| w.used_percent)
        .map(percent_int)
        .max()
}

impl Chat {
    pub(super) fn clear_usage_timeout(self) {
        if let Some(task) = self.usage_timeout_task.replace(None) {
            task.cancel();
        }
    }

    pub(super) fn sync_usage_timeout(self) {
        self.clear_usage_timeout();
        if !self
            .quotas
            .with_untracked(|items| items.iter().any(|q| q.status == QuotaStatus::Loading))
        {
            return;
        }
        self.usage_timeout_task
            .replace(Some(set_timeout(USAGE_LOADING_TIMEOUT, move || {
                self.expire_loading_quotas()
            })));
    }

    /// Stop a stuck refresh spinner locally, keeping any prior windows and
    /// marking unfinished cards as `Timeout` so the detail sheet offers retry.
    fn expire_loading_quotas(self) {
        self.usage_timeout_task.replace(None);
        self.quotas.update(|items| {
            for item in items.iter_mut() {
                if item.status == QuotaStatus::Loading {
                    item.status = QuotaStatus::Error;
                    item.error = Some(QuotaError::Timeout);
                }
            }
        });
    }

    pub(super) fn refresh_all_quotas(self) {
        self.refresh_quotas_with_timeout(Command::RefreshQuotas { provider: None });
    }

    pub(super) fn refresh_provider_quota(self, provider: &str) {
        self.refresh_quotas_with_timeout(Command::RefreshQuotas {
            provider: Some(provider.to_owned()),
        });
    }

    fn refresh_quotas_with_timeout(self, command: Command) {
        self.request(command);
        self.sync_usage_timeout();
    }

    pub(super) fn usage_carousel(self) -> impl IntoElement {
        let refreshing_all = computed(move || {
            self.quotas
                .with(|items| items.iter().any(|q| q.status == QuotaStatus::Loading))
        });
        let provider_icons = computed(move || {
            self.provider_icons.with(|icons| {
                icons
                    .iter()
                    .filter(|(_, markup)| nsh_core::svg::size(markup.as_bytes()).is_ok())
                    .map(|(id, markup)| (id.clone(), ImageSrc::svg_markup(markup)))
                    .collect::<BTreeMap<_, _>>()
            })
        });
        view()
            .w_full()
            .flex_row()
            .items_center()
            .gap_1()
            .pl_4()
            .pr_2()
            .py_1()
            .border_b_1()
            .border_color(MUTED.opacity(0.12))
            .child(
                text(i18n::usage_title)
                    .flex_none()
                    .text_xs()
                    .text_color(MUTED),
            )
            .child(
                scroll()
                    .test_id("usage-carousel")
                    .horizontal()
                    .scrollbar(false)
                    .flex_1()
                    .min_w_0()
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .child(when(
                                move || self.quotas.with(Vec::is_empty),
                                move || {
                                    text(i18n::usage_loading_chip)
                                        .flex_none()
                                        .text_xs()
                                        .text_color(MUTED)
                                        .px_2()
                                },
                            ))
                            .child(each(
                                move || self.quotas.get(),
                                |quota: &ProviderQuota| quota.provider.clone(),
                                move |quota, _| {
                                    dynamic(move || usage_chip(quota, provider_icons, self))
                                },
                            )),
                    ),
            )
            .child(ui::refresh_icon_button(
                "usage-refresh-all",
                || i18n::usage_refresh_all().to_owned(),
                move || refreshing_all.get(),
                move || self.refresh_all_quotas(),
            ))
    }

    /// Mounts the detail sheet once on Home; its open state follows `usage_sheet`.
    pub(super) fn usage_detail_sheet(self) -> impl IntoElement {
        let sheet_open = move || self.usage_sheet.with(|s| Some(s.is_some()));
        view().child(
            sheet()
                .open(sheet_open)
                .on_open_change(move |event: &SheetEvent| {
                    if let SheetEvent::OpenChange(open, _) = event
                        && !*open
                    {
                        self.usage_sheet.set(None);
                    }
                })
                .close_on_swipe(true)
                .accessibility_label(i18n::usage_title())
                .backdrop_style(|s| s.bg(INK.opacity(0.32)))
                .child(when(
                    move || self.usage_sheet.with(|s| s.is_some()),
                    move || self.usage_detail_content(),
                )),
        )
    }

    fn usage_detail_content(self) -> impl IntoElement {
        let clock = signal(now_ms());
        set_interval(Duration::from_secs(30), move || clock.set(now_ms()));
        let provider_icons = computed(move || {
            self.provider_icons.with(|icons| {
                icons
                    .iter()
                    .filter(|(_, markup)| nsh_core::svg::size(markup.as_bytes()).is_ok())
                    .map(|(id, markup)| (id.clone(), ImageSrc::svg_markup(markup)))
                    .collect::<BTreeMap<_, _>>()
            })
        });
        view()
            .w_full()
            .pl_safe_area_plus(px(20.))
            .pr_safe_area_plus(px(20.))
            .pt_2()
            .pb_safe_area_plus(px(20.))
            .rounded_t(px(28.))
            .bg(PAPER)
            .flex_col()
            .gap_4()
            .child(
                view()
                    .w_full()
                    .items_center()
                    .accessibility_elements_hidden(true)
                    .child(
                        view()
                            .w(px(36.))
                            .h(px(5.))
                            .rounded_full()
                            .bg(MUTED.opacity(0.28)),
                    ),
            )
            .child(dynamic(move || {
                let Some(provider_id) = self.usage_sheet.get() else {
                    return view().w_full().into_element();
                };
                let found = self
                    .quotas
                    .with(|items| items.iter().find(|q| q.provider == provider_id).cloned());
                let Some(item) = found else {
                    return text(i18n::usage_loading_chip)
                        .text_sm()
                        .text_color(MUTED)
                        .into_element();
                };
                detail_card(provider_id, item, provider_icons, clock, self).into_element()
            }))
    }
}

fn usage_chip(
    row: ReadSignal<ProviderQuota>,
    provider_icons: Memo<BTreeMap<String, ImageSrc>>,
    chat: Chat,
) -> impl IntoElement {
    let provider_id = row.get_untracked().provider.clone();
    let icon_key = provider_id.clone();
    let source = computed(move || provider_icons.with(|icons| icons.get(&icon_key).cloned()));
    let chip_id = provider_id.clone();
    ui::usage_chip(
        format!("usage-chip-{provider_id}"),
        move || {
            row.with(|q| {
                let name = i18n::provider_display_name(&q.provider);
                match peak_used(q) {
                    Some(pct) => format!("{name}: {}", i18n::usage_percent_text(pct)),
                    None => name,
                }
            })
        },
        move || chat.usage_sheet.set(Some(chip_id.clone())),
        view()
            .flex_row()
            .items_center()
            .gap_1()
            .child(dynamic(move || match source.get() {
                Some(src) => svg(src)
                    .size(px(15.))
                    .flex_none()
                    .text_color(MUTED)
                    .into_element(),
                None => view()
                    .w(px(4.))
                    .h(px(4.))
                    .rounded_full()
                    .bg(MUTED)
                    .into_element(),
            }))
            .child(
                text(move || {
                    i18n::provider_short_name(&row.with_untracked(|q| q.provider.clone()))
                })
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(INK),
            )
            .child(dynamic(move || {
                let item = row.get();
                if item.status == QuotaStatus::Loading && item.windows.is_empty() {
                    return text("…").text_xs().text_color(MUTED).into_element();
                }
                if item.status == QuotaStatus::Error && item.windows.is_empty() {
                    return text("!")
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(RED)
                        .into_element();
                }
                match peak_used(&item) {
                    Some(pct) => view()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .child(
                            view()
                                .size(px(5.))
                                .rounded_full()
                                .flex_none()
                                .bg(ui::percent_color(pct)),
                        )
                        .child(text(format!("{pct}%")).tabular_nums().text_xs().text_color(
                            if pct >= 90 {
                                ui::percent_color(pct)
                            } else {
                                MUTED
                            },
                        ))
                        .into_element(),
                    None => text("—").text_xs().text_color(MUTED).into_element(),
                }
            })),
    )
}

fn detail_card(
    provider: String,
    item: ProviderQuota,
    provider_icons: Memo<BTreeMap<String, ImageSrc>>,
    clock: Signal<u64>,
    chat: Chat,
) -> impl IntoElement {
    let name = i18n::provider_display_name(&provider);
    let src = provider_icons.with_untracked(|icons| icons.get(&provider).cloned());
    let windows = item.windows.clone();
    let has_windows = !windows.is_empty();
    let loading = item.status == QuotaStatus::Loading;
    let status = item.status;
    let error = item.error.clone();
    let updated = item.updated_at_ms;
    let account = item.account.clone();
    let plan = item.plan.clone();
    let icon_fallback = name.chars().next().unwrap_or('?');
    let name_for_refresh = name.clone();
    let provider_refresh = provider.clone();
    let error_provider = provider.clone();
    view()
        .test_id(&format!("usage-detail-{provider}"))
        .w_full()
        .flex_col()
        .gap_3()
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap_3()
                .accessibility_elements_hidden(false)
                .child(match src {
                    Some(src) => view()
                        .size(px(44.))
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(13.))
                        .bg(PANEL)
                        .border_1()
                        .border_color(MUTED.opacity(0.14))
                        .child(svg(src).size(px(24.)).text_color(INK))
                        .into_element(),
                    None => view()
                        .size(px(44.))
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(13.))
                        .bg(ACCENT_TINT)
                        .child(
                            text(icon_fallback.to_string())
                                .text_base()
                                .font_weight(FontWeight::BOLD)
                                .text_color(BLUE),
                        )
                        .into_element(),
                })
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            text(name.clone())
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(INK),
                        )
                        .child(when(
                            {
                                let has_plan = plan.is_some();
                                move || has_plan
                            },
                            {
                                let plan_for_badge = plan.clone();
                                move || ui::plan_badge(plan_for_badge.clone().unwrap_or_default())
                            },
                        )),
                )
                .child(ui::refresh_icon_button(
                    &format!("usage-refresh-{provider_refresh}"),
                    move || {
                        format!(
                            "{} {} {}",
                            i18n::usage_refresh(),
                            name_for_refresh,
                            i18n::usage_title()
                        )
                    },
                    move || loading,
                    move || chat.refresh_provider_quota(&provider_refresh),
                )),
        )
        .child(when(
            {
                let has_account = account.as_ref().is_some_and(|a| !a.is_empty());
                move || updated.is_some() || has_account
            },
            {
                let account_for_label = account.clone();
                move || {
                    let mut parts = Vec::new();
                    if let Some(a) = account_for_label.clone().filter(|a| !a.is_empty()) {
                        parts.push(a);
                    }
                    if let Some(updated) = updated {
                        parts.push(format!(
                            "{} {}",
                            i18n::usage_updated_label(),
                            i18n::usage_ago_label(now_ms().saturating_sub(updated) / 1000)
                        ));
                    }
                    text(parts.join(" · ")).text_xs().text_color(MUTED)
                }
            },
        ))
        .when(has_windows, |v| {
            let mut rows = view().w_full().flex_col().gap_3();
            for window in windows {
                rows = rows.child(window_row(&error_provider, window, clock));
            }
            let banner = if status == QuotaStatus::Error {
                Some(error_row(&error_provider, &name, error.as_ref(), chat))
            } else {
                None
            };
            v.when(banner.is_some(), move |v| v.child(banner.unwrap()))
                .child(rows)
        })
        .when(!has_windows && loading, |v| {
            v.child(
                text(|| tr("Loading usage…", "正在读取用量…"))
                    .text_sm()
                    .text_color(MUTED),
            )
        })
        .when(!has_windows && status == QuotaStatus::Error, |v| {
            v.child(error_row(&error_provider, &name, error.as_ref(), chat))
        })
        .when(has_windows, move |v| {
            let refresh_provider = provider.clone();
            v.child(
                button()
                    .test_id(&format!("usage-refresh-detail-{refresh_provider}"))
                    .w_full()
                    .h(px(48.))
                    .rounded(px(14.))
                    .items_center()
                    .justify_center()
                    .transition_colors()
                    .duration(120.)
                    .bg(BLUE_BUTTON)
                    .active(|s| s.opacity(0.8))
                    .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
                    .disabled(move || loading)
                    .disabled_style(|s| s.opacity(0.55))
                    .accessibility_label(move || {
                        Some(SharedString::from(i18n::usage_refresh_all()))
                    })
                    .on_press(move || chat.refresh_provider_quota(&provider))
                    .child(
                        text(i18n::usage_refresh())
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(BUTTON_TEXT),
                    ),
            )
        })
        .when(!has_windows && status == QuotaStatus::Ready, |v| {
            v.child(
                text(|| {
                    tr(
                        "No usage limits reported for this plan.",
                        "此套餐未返回用量限额。",
                    )
                })
                .text_sm()
                .text_color(MUTED),
            )
        })
}

fn error_row(
    provider: &str,
    name: &str,
    error: Option<&QuotaError>,
    chat: Chat,
) -> impl IntoElement {
    let provider_id = provider.to_owned();
    let name_owned = name.to_owned();
    view()
        .test_id(&format!("usage-error-{provider}"))
        .w_full()
        .flex_row()
        .items_center()
        .gap_3()
        .p_3()
        .rounded_xl()
        .bg(RED.opacity(0.08))
        .child(
            text(i18n::usage_error_detail(name, error))
                .flex_1()
                .min_w_0()
                .text_sm()
                .text_color(RED),
        )
        .child(
            button()
                .test_id(&format!("usage-retry-{provider_id}"))
                .min_h_11()
                .px_3()
                .items_center()
                .justify_center()
                .rounded_lg()
                .accessibility_label(format!("{} {}", i18n::usage_refresh(), name_owned))
                .on_press(move || chat.refresh_provider_quota(&provider_id))
                .child(
                    text(i18n::usage_refresh)
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(BLUE),
                ),
        )
}

fn window_row(provider: &str, window: QuotaWindow, clock: Signal<u64>) -> impl IntoElement {
    let balance_only = is_balance_only(&window);
    let pct = window.used_percent.map(percent_int);
    let label = i18n::usage_window_label(&window.id, window.label.as_deref());
    let label_for_a11y = label.clone();
    let resets_at = window.resets_at_ms;
    let amount_text = window_amount(&window).unwrap_or_default();
    let provider_id = provider.to_owned();
    let window_id = window.id.clone();
    let tone = ui::percent_color(pct.unwrap_or(0));
    let reset_text = i18n::usage_reset(now_ms(), resets_at);
    view()
        .test_id(&format!("usage-window-{provider_id}-{window_id}"))
        .w_full()
        .flex_col()
        .gap_2()
        .p(px(14.))
        .rounded(px(16.))
        .bg(PANEL)
        .border_1()
        .border_color(MUTED.opacity(0.12))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    text(label)
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(INK),
                )
                .child(when(
                    move || !balance_only && reset_text.is_some(),
                    move || {
                        let _ = clock.get();
                        text(i18n::usage_reset(now_ms(), resets_at).unwrap_or_default())
                            .flex_none()
                            .text_xs()
                            .text_color(MUTED)
                    },
                ))
                .child(
                    text(move || {
                        if balance_only {
                            amount_text.clone()
                        } else {
                            pct.map(|v| format!("{v}%")).unwrap_or_else(|| "—".into())
                        }
                    })
                    .flex_none()
                    .tabular_nums()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if balance_only { INK } else { tone }),
                ),
        )
        .when(!balance_only, |v| {
            v.child(ui::usage_bar(
                pct.unwrap_or(0) as f32,
                tone,
                format!(
                    "{}: {}",
                    label_for_a11y,
                    i18n::usage_percent_text(pct.unwrap_or(0))
                ),
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::AccessibilityRole;
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;
    use probe::app::Workspace;

    fn sample_quotas() -> Vec<ProviderQuota> {
        vec![
            ProviderQuota {
                provider: "claude".into(),
                account: Some("dev@example.com".into()),
                plan: Some("Max 5x".into()),
                status: QuotaStatus::Ready,
                windows: vec![
                    QuotaWindow {
                        id: "five_hour".into(),
                        label: None,
                        used_percent: Some(74.0),
                        used: None,
                        limit: None,
                        remaining: None,
                        unit: None,
                        resets_at_ms: Some(now_ms() + 3_600_000),
                    },
                    QuotaWindow {
                        id: "weekly".into(),
                        label: None,
                        used_percent: Some(92.0),
                        used: None,
                        limit: None,
                        remaining: None,
                        unit: None,
                        resets_at_ms: Some(now_ms() + 86_400_000),
                    },
                ],
                error: None,
                updated_at_ms: Some(now_ms() - 30_000),
                retry_after_ms: None,
            },
            ProviderQuota {
                provider: "codex".into(),
                account: None,
                plan: Some("Plus".into()),
                status: QuotaStatus::Ready,
                windows: vec![QuotaWindow {
                    id: "weekly".into(),
                    label: None,
                    used_percent: Some(21.0),
                    used: None,
                    limit: None,
                    remaining: None,
                    unit: None,
                    resets_at_ms: Some(now_ms() + 86_400_000),
                }],
                error: None,
                updated_at_ms: Some(now_ms()),
                retry_after_ms: None,
            },
            ProviderQuota {
                provider: "dsh".into(),
                account: None,
                plan: None,
                status: QuotaStatus::Error,
                windows: Vec::new(),
                error: Some(QuotaError::RateLimited {
                    retry_after_ms: Some(30_000),
                }),
                updated_at_ms: None,
                retry_after_ms: Some(30_000),
            },
        ]
    }

    fn usage_caps() -> Capabilities {
        Capabilities {
            quotas: true,
            ..Default::default()
        }
    }

    #[component]
    fn ChipFixture() -> impl IntoElement {
        let routes = signal(vec![Route::Home]);
        let chat = Chat::new(routes);
        chat.phase.set(Phase::Online);
        chat.capabilities.set(usage_caps());
        chat.quotas.set(sample_quotas());
        chat.workspaces.set(vec![Workspace {
            id: 1,
            name: "Demo".into(),
            collapsed: false,
            sessions: vec![Session {
                id: 9,
                title: "Session One".into(),
                agent: "Claude Code".into(),
                agent_id: Some("claude".into()),
                last_message: None,
                status: Status::Idle,
                writable: true,
                pinned: false,
                updated_at_ms: None,
            }],
            truncated: false,
        }]);
        chat.active_workspace.set(1);
        chat.workspace_expanded.set(HashSet::from([1]));
        let (tx, mut rx) = mpsc::channel(16);
        chat.commands.replace(Some(tx));
        let sent = signal(Vec::<String>::new());
        spawn(async move {
            while let Some(command) = rx.recv().await {
                chat.pending.set(false);
                if let Command::RefreshQuotas { provider } = command {
                    sent.update(|s| s.push(format!("refresh:{provider:?}")));
                }
            }
        });
        view()
            .flex_1()
            .child(nav_stack().w_full().flex_1().child(chat.home_page(routes)))
            .child(text(move || sent.with(|items| items.join("|"))).test_id("usage-sent"))
    }

    #[test]
    fn home_shows_compact_chips_first_and_opens_detail_sheet_on_tap() -> Result<(), String> {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<ChipFixture>());
        config.viewport = Size::new(px(390.), px(844.));
        config.environment.reduce_motion = true;
        let mut app = Headless::start(config).unwrap();

        app.wait_for("id:usage-chip-claude")?;
        app.wait_for("id:usage-chip-codex")?;
        app.wait_for("id:usage-chip-dsh")?;
        app.wait_for("id:chat-open-9")?;

        // Low visual weight: the entire strip is less than 60 pt tall.
        let chip = app.screen().layout("id:usage-chip-claude")?.unwrap().bounds;
        let carousel = app.screen().layout("id:usage-carousel")?.unwrap().bounds;
        assert!(
            carousel.size.height <= px(60.),
            "strip stays slim: {carousel:?}"
        );
        assert!(chip.size.height >= px(44.), "touch target >=44pt: {chip:?}");

        // The chip shows the peak (most constrained) percentage, not every window.
        assert!(app.screen().matches("text:92%")?);
        assert!(!app.screen().matches("text:74%")?);

        // Tapping a chip opens its detail sheet with full windows and plan.
        app.press("id:usage-chip-claude")?;
        app.wait_for("id:usage-detail-claude")?;
        app.wait_for("text:74%")?;
        app.wait_for("text:Max 5x")?;
        let bar = app
            .screen()
            .accessibility(Some("id:usage-window-claude-five_hour"))?;
        let bar = bar.unwrap();
        let mut stack = vec![&bar];
        let mut found = false;
        while let Some(node) = stack.pop() {
            if node.role == Some(AccessibilityRole::Progressbar) {
                found = true;
            }
            stack.extend(node.children.iter());
        }
        assert!(found, "Progressbar in detail sheet");

        app.press("id:usage-refresh-claude")?;
        app.wait_for("text:/refresh:Some/")?;
        app.press("id:usage-refresh-detail-claude")?;
        app.wait_for("id:usage-detail-claude")?;
        assert!(app.screen().matches("id:chat-open-9")?);

        app.back()?;
        app.wait_for_gone("id:usage-detail-claude", Duration::from_secs(2))?;
        app.wait_for("id:usage-chip-claude")?;
        Ok(())
    }

    #[component]
    fn LoadingFixture() -> impl IntoElement {
        let routes = signal(vec![Route::Home]);
        let chat = Chat::new(routes);
        chat.phase.set(Phase::Online);
        chat.capabilities.set(usage_caps());
        let mut loading = sample_quotas();
        loading[0].status = QuotaStatus::Loading;
        loading[0].error = None;
        loading[1].status = QuotaStatus::Loading;
        loading[1].windows.clear();
        loading[1].updated_at_ms = None;
        chat.apply(
            View::Usage {
                quotas: loading,
                provider_icons: BTreeMap::new(),
                capabilities: usage_caps(),
            },
            false,
        );
        chat.usage_sheet.set(Some("codex".into()));
        view().flex_1().child(chat.usage_detail_sheet())
    }

    #[test]
    fn stuck_loading_quota_times_out_on_client_deadline() -> Result<(), String> {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<LoadingFixture>());
        config.clock = nsh_engine::Clock::manual(std::time::SystemTime::UNIX_EPOCH);
        config.environment.reduce_motion = true;
        config.viewport = Size::new(px(390.), px(844.));
        let mut app = Headless::start(config).unwrap();

        app.wait_for("id:usage-detail-codex")?;
        assert!(
            !app.screen()
                .matches("text:Usage check timed out. Try again.")?
        );

        app.run_for(USAGE_LOADING_TIMEOUT + Duration::from_secs(1))?;
        app.wait_for("text:Usage check timed out. Try again.")?;
        app.wait_for("id:usage-retry-codex")?;

        // Retry button is enabled again once the card leaves Loading.
        app.press("id:usage-refresh-codex")?;
        Ok(())
    }
}
