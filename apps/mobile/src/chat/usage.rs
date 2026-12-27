//! Compact Home usage meters and per-provider details. Quota updates never replace the directory.
use super::*;
use crate::ui::usage as ui;
use probe::app::{ProviderQuota, QuotaError, QuotaStatus, QuotaWindow};

/// Mirror the daemon's 20s refresh timeout with a 2s grace window for its timeout push.
const USAGE_LOADING_TIMEOUT: Duration = Duration::from_secs(22);

fn now_ms() -> u64 {
    chrono::Utc::now().timestamp_millis().max(0) as u64
}

fn percent(window: &QuotaWindow) -> Option<u8> {
    window
        .used_percent
        .filter(|v| v.is_finite())
        .map(|v| v.round().clamp(0., 100.) as u8)
}

fn window_amount(window: &QuotaWindow) -> Option<String> {
    window
        .remaining
        .map(|remaining| i18n::usage_amount(remaining, window.limit, window.unit.as_deref()))
}

/// Prefer the most constrained window, falling back to a balance for metered plans.
fn chip_reading(quota: &ProviderQuota) -> Option<ui::Reading> {
    quota
        .windows
        .iter()
        .filter_map(percent)
        .max()
        .map(ui::Reading::Percent)
        .or_else(|| {
            quota
                .windows
                .iter()
                .find_map(window_amount)
                .map(ui::Reading::Balance)
        })
}

/// The daemon owns account discovery. The session picker lists launchable CLIs,
/// which need not match the accounts that can report usage.
pub(super) fn visible_quotas(
    quotas: Signal<Vec<ProviderQuota>>,
    pending_usage: Signal<Vec<String>>,
) -> Memo<Vec<ProviderQuota>> {
    computed(move || {
        let mut visible = quotas.get();
        // Show feedback immediately, before the host acknowledges the refresh.
        pending_usage.with(|ids| {
            for card in &mut visible {
                if ids.contains(&card.provider) {
                    card.status = QuotaStatus::Loading;
                }
            }
        });
        visible
    })
}

impl Chat {
    pub(super) fn apply_quotas(self, mut quotas: Vec<ProviderQuota>) {
        // A loading placeholder isn't a new measurement. Only carry readings
        // across snapshots of the same provider and account, never a removal.
        self.quotas.with_untracked(|previous| {
            for card in &mut quotas {
                if card.status == QuotaStatus::Loading
                    && card.windows.is_empty()
                    && let Some(old) = previous.iter().find(|q| q.provider == card.provider)
                    && (card.account.is_none() || card.account == old.account)
                {
                    card.windows.clone_from(&old.windows);
                    card.updated_at_ms = card.updated_at_ms.or(old.updated_at_ms);
                    card.plan = card.plan.take().or_else(|| old.plan.clone());
                    card.account.clone_from(&old.account);
                }
            }
        });
        self.quotas.set(quotas);
        self.sync_usage_timeout();
    }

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

    /// Keep prior windows and offer a retry if the host never completes its refresh.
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

    fn refresh_quotas(self, provider: Option<String>) {
        if self.pending.get_untracked() {
            return;
        }
        self.request(Command::RefreshQuotas {
            provider: provider.clone(),
        });
        if self.pending.get_untracked() {
            self.pending_usage.set(match provider {
                Some(id) => vec![id],
                None => self
                    .visible_quotas
                    .with_untracked(|cards| cards.iter().map(|q| q.provider.clone()).collect()),
            });
        }
    }

    fn quota_icon(self, provider: &str) -> Memo<Option<ImageSrc>> {
        let id = provider.to_owned();
        computed(move || {
            self.provider_icons.with(|icons| {
                icons
                    .get(&id)
                    .filter(|svg| nsh_core::svg::size(svg.as_bytes()).is_ok())
                    .map(|svg| ImageSrc::svg_markup(svg))
            })
        })
    }

    pub(super) fn usage_carousel(self) -> impl IntoElement {
        let refreshing = move || {
            self.visible_quotas
                .with(|items| items.iter().any(|q| q.status == QuotaStatus::Loading))
        };
        scroll()
            .test_id("usage-carousel")
            .horizontal()
            .scrollbar(false)
            .keyboard_taps(KeyboardTaps::Handled)
            .w_full()
            .mt_3()
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(each(
                        self.visible_quotas,
                        |q: &ProviderQuota| q.provider.clone(),
                        move |row, _| {
                            let provider = row.with_untracked(|q| q.provider.clone());
                            let source = self.quota_icon(&provider);
                            let reading = computed(move || row.with(chip_reading));
                            ui::usage_chip(
                                &format!("usage-chip-{provider}"),
                                move || {
                                    row.with(|q| {
                                        let name = i18n::provider_display_name(&q.provider);
                                        let mut parts = vec![name.clone()];
                                        match reading.get() {
                                            Some(ui::Reading::Percent(pct)) => {
                                                parts.push(i18n::usage_percent_text(pct));
                                            }
                                            Some(ui::Reading::Balance(amount)) => {
                                                parts.push(amount)
                                            }
                                            None => {}
                                        }
                                        match q.status {
                                            QuotaStatus::Loading => {
                                                parts.push(i18n::usage_loading_chip().into())
                                            }
                                            QuotaStatus::Error => parts.push(
                                                i18n::usage_error_detail(&name, q.error.as_ref()),
                                            ),
                                            QuotaStatus::Ready => {}
                                        }
                                        parts.join(" · ")
                                    })
                                },
                                i18n::provider_short_name(&provider),
                                move || source.get(),
                                reading,
                                move || row.with(|q| q.status),
                                move || {
                                    dismiss_keyboard();
                                    self.usage_sheet.set(Some(provider.clone()));
                                },
                            )
                        },
                    ))
                    // Keep refresh-all reachable beyond the last provider without taking a meter slot.
                    .child(ui::refresh_all(refreshing, self.pending, move || {
                        self.refresh_quotas(None)
                    })),
            )
    }

    pub(super) fn usage_detail_sheet(self) -> impl IntoElement {
        sheet()
            .open(move || self.usage_sheet.with(|s| Some(s.is_some())))
            .on_open_change(move |event: &SheetEvent| {
                if let SheetEvent::OpenChange(false, _) = event {
                    self.usage_sheet.set(None);
                }
            })
            .close_on_swipe(true)
            .accessibility_label(i18n::usage_title())
            .backdrop_style(|s| s.bg(VIEWER.opacity(0.46)))
            .child(when(
                move || self.usage_sheet.with(Option::is_some),
                move || self.usage_detail_content(),
            ))
    }

    fn usage_detail_content(self) -> impl IntoElement {
        let clock = signal(now_ms());
        set_interval(Duration::from_secs(30), move || clock.set(now_ms()));
        let current = computed(move || {
            let provider = self.usage_sheet.get()?;
            self.visible_quotas
                .with(|items| items.iter().find(|q| q.provider == provider).cloned())
        });
        view()
            .test_id("usage-sheet")
            .w_full()
            .min_h(|| px((window().height.0 - safe_area().top.0 - 12.).clamp(0., 514.)))
            .max_h(|| px((window().height.0 - safe_area().top.0 - 12.).max(0.)))
            .pl_safe_area_plus(px(22.))
            .pr_safe_area_plus(px(22.))
            .pt(px(10.))
            .pb_safe_area_plus(px(10.))
            .rounded_t(px(26.))
            .bg(PAPER)
            .gap_3()
            .child(ui::heading(move || self.usage_sheet.set(None)))
            .child(each(
                move || current.get().into_iter().collect::<Vec<_>>(),
                |q: &ProviderQuota| q.provider.clone(),
                move |quota, _| self.provider_details(quota, clock),
            ))
            .child(when(
                move || current.with(Option::is_none),
                || {
                    text(|| tr("Usage unavailable", "用量不可用"))
                        .text_sm()
                        .text_color(MUTED)
                },
            ))
    }

    fn provider_details(
        self,
        quota: ReadSignal<ProviderQuota>,
        clock: Signal<u64>,
    ) -> impl IntoElement {
        let provider = quota.with_untracked(|q| q.provider.clone());
        let name = i18n::provider_display_name(&provider);
        let source = self.quota_icon(&provider);
        let status = move || quota.with(|q| q.status);
        let account = computed(move || quota.with(|q| q.account.clone().filter(|s| !s.is_empty())));
        let metadata = computed(move || {
            quota.with(|q| {
                let updated = q.updated_at_ms.map(|time| {
                    let age = clock.get().saturating_sub(time) / 1000;
                    format!(
                        "{} {}",
                        i18n::usage_updated_label(),
                        i18n::usage_ago_label(age)
                    )
                });
                [q.plan.clone().filter(|s| !s.is_empty()), updated]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join("  ·  ")
            })
        });
        let identity = view()
            .w_full()
            .flex_row()
            .items_center()
            .gap_3()
            .child(ui::provider_icon(move || source.get(), &name, 34.))
            .child(
                view()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        text(name.clone())
                            .text_size(px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(INK),
                    )
                    .child(when(
                        move || !metadata.with(String::is_empty),
                        move || text(move || metadata.get()).text_sm().text_color(MUTED),
                    ))
                    .child(when(
                        move || account.with(Option::is_some),
                        move || {
                            text(move || account.get().unwrap_or_default())
                                .text_sm()
                                .text_color(MUTED)
                        },
                    )),
            );
        let error_id = format!("usage-error-{provider}");
        let window_provider = provider.clone();
        let action_id = provider.clone();
        let windows = view()
            .w_full()
            .px(px(2.))
            .py_2()
            .gap_6()
            .child(identity)
            .child(each(
                move || quota.with(|q| q.windows.clone()),
                |w: &QuotaWindow| w.id.clone(),
                move |window, _| {
                    let id = format!(
                        "usage-window-{window_provider}-{}",
                        window.with_untracked(|w| w.id.clone())
                    );
                    window_row(&id, window, clock)
                },
            ))
            .child(when(
                move || quota.with(|q| q.windows.is_empty() && q.status != QuotaStatus::Error),
                move || {
                    text(move || match status() {
                        QuotaStatus::Loading => tr("Loading usage…", "正在读取用量…"),
                        _ => tr(
                            "No usage limits reported for this plan.",
                            "此套餐未返回用量限额。",
                        ),
                    })
                    .text_sm()
                    .text_color(MUTED)
                },
            ))
            .child(when(
                move || status() == QuotaStatus::Error,
                move || {
                    let name = name.clone();
                    text(move || {
                        quota.with(|q| {
                            if matches!(q.error, Some(QuotaError::Timeout)) && !q.windows.is_empty()
                            {
                                i18n::usage_refresh_timeout().to_owned()
                            } else {
                                i18n::usage_error_detail(&name, q.error.as_ref())
                            }
                        })
                    })
                    .test_id(&error_id)
                    .text_sm()
                    .text_color(RED)
                    .accessibility_live_region(|| nsh_core::LiveRegion::Polite)
                },
            ));
        view()
            .test_id(&format!("usage-detail-{provider}"))
            .w_full()
            .min_h_0()
            .flex_grow(1.)
            .flex_shrink(1.)
            .gap_4()
            .child(
                scroll()
                    .test_id("usage-windows")
                    .w_full()
                    .flex_grow(1.)
                    .flex_shrink(1.)
                    .min_h_0()
                    .child(windows),
            )
            .child(ui::refresh_provider(
                &provider,
                status,
                self.pending,
                move || self.refresh_quotas(Some(action_id.clone())),
            ))
    }
}

fn window_row(
    id: &str,
    row: ReadSignal<QuotaWindow>,
    clock: Signal<u64>,
) -> nsh_core::element::View {
    let label = move || row.with(|w| i18n::usage_window_label(&w.id, w.label.as_deref()));
    let value = move || row.with(percent);
    let reset = move || i18n::usage_reset(clock.get(), row.with(|w| w.resets_at_ms));
    let stack = move || font_scale() > 1.3 || value().is_none();
    view()
        .test_id(id)
        .w_full()
        .gap_3()
        .py_1()
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap_2()
                .style_when(stack, |s| s.flex_col().items_start())
                .child(
                    text(label)
                        .min_w_0()
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(INK)
                        .style_when(move || !stack(), |s| s.flex_1())
                        .style_when(stack, |s| s.w_full()),
                )
                .child(
                    text(move || {
                        value()
                            .map(|v| format!("{v}%"))
                            .or_else(|| row.with(window_amount))
                            .unwrap_or_else(|| "—".into())
                    })
                    .tabular_nums()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(INK),
                ),
        )
        .child(dynamic(move || {
            value().map(|v| {
                ui::usage_bar(
                    v,
                    false,
                    format!("{}: {}", label(), i18n::usage_percent_text(v)),
                )
            })
        }))
        .child(when(
            move || reset().is_some(),
            move || {
                text(move || reset().unwrap_or_default())
                    .text_sm()
                    .text_color(MUTED)
            },
        ))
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

    fn agents(ids: &[&str]) -> Vec<AgentOption> {
        ids.iter()
            .map(|id| AgentOption {
                id: (*id).into(),
                name: i18n::provider_display_name(id),
            })
            .collect()
    }

    fn usage(quotas: Vec<ProviderQuota>) -> View {
        View::Usage {
            quotas,
            provider_icons: BTreeMap::new(),
            capabilities: usage_caps(),
        }
    }

    #[component]
    fn ChipFixture() -> impl IntoElement {
        let routes = signal(vec![Route::Home]);
        let chat = Chat::new(routes);
        chat.phase.set(Phase::Online);
        chat.transport.set(Some(probe::link::Transport::Direct));
        chat.capabilities.set(usage_caps());
        chat.agents.set(agents(&["claude", "codex", "dsh"]));
        chat.quotas.set(sample_quotas());
        chat.provider_icons.set(BTreeMap::from([(
            "claude".into(),
            crate::ui::ICON_MONITOR.into(),
        )]));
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
                if let Command::RefreshQuotas { provider } = command {
                    batch(|| {
                        chat.pending.set(false);
                        chat.apply(usage(sample_quotas()), false);
                        sent.update(|s| s.push(format!("refresh:{provider:?}")));
                    });
                }
            }
        });
        view()
            .flex_1()
            .child(nav_stack().w_full().flex_1().child(chat.home_page(routes)))
            .child(text(move || sent.with(|items| items.join("|"))).test_id("usage-sent"))
    }

    #[test]
    fn home_shows_compact_meters_between_desktop_and_directory_and_opens_detail_sheet()
    -> Result<(), String> {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<ChipFixture>());
        config.viewport = Size::new(px(390.), px(844.));
        config.environment.reduce_motion = true;
        let mut app = Headless::start(config).unwrap();

        app.wait_for("id:usage-chip-claude")?;
        app.wait_for("id:usage-chip-codex")?;
        app.wait_for("id:usage-chip-dsh")?;
        app.wait_for("id:chat-open-9")?;
        app.wait_for("id:chat-online-status >> text:Connected  ·  Local network")?;
        let bounds = |s| app.screen().layout(s).unwrap().unwrap().bounds;
        let desktop = bounds("id:chat-online-status");
        let chip = bounds("id:usage-chip-claude");
        let carousel = bounds("id:usage-carousel");
        let bar = bounds("id:usage-chip-claude >> id:usage-meter");
        assert!(desktop.bottom() <= carousel.origin.y);
        assert_eq!(desktop.origin.x, carousel.origin.x);
        assert!(carousel.bottom() <= bounds("id:workspace-1").origin.y);
        assert!(
            carousel.size.height <= px(64.),
            "strip stays slim: {carousel:?}"
        );
        assert_eq!(chip.size.height, px(54.));
        assert_eq!(bar.size.height, px(3.));
        assert!(bar.origin.y >= bounds("id:usage-chip-claude >> text:Claude").bottom());
        assert!(chip.right() <= bounds("id:usage-chip-codex").origin.x);
        assert!(app.screen().matches("text:92%")?);
        assert!(app.screen().matches("text:21%")?);
        assert!(app.screen().matches("text:DeepSeek")?);
        assert!(!app.screen().matches("text:74%")?);

        app.press("id:usage-chip-claude")?;
        app.wait_for("id:usage-detail-claude")?;
        app.wait_for("text:74%")?;
        app.wait_for("text:/Max 5x.*Updated/")?;
        app.wait_for("text:dev@example.com")?;
        app.wait_for("id:usage-close")?;
        let bounds = |s| app.screen().layout(s).unwrap().unwrap().bounds;
        let progress = bounds("id:usage-window-claude-five_hour >> id:usage-progress");
        assert_eq!(progress.size.height, px(7.));
        assert!(
            progress.bottom()
                <= bounds("id:usage-window-claude-five_hour >> text:/Resets in/")
                    .origin
                    .y
        );
        let bar = app
            .screen()
            .accessibility(Some("id:usage-window-claude-five_hour"))?
            .unwrap();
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
        app.wait_for("text:/refresh:Some.*refresh:Some/")?;
        app.wait_for("id:usage-detail-claude")?;
        assert!(app.screen().matches("id:chat-open-9")?);

        app.back()?;
        app.wait_for_gone("id:usage-detail-claude", Duration::from_secs(2))?;
        app.wait_for("id:usage-chip-claude")?;
        app.press("id:chat-search-open")?;
        app.type_text("id:chat-search", "one")?;
        app.press("id:usage-chip-codex")?;
        app.wait_for("id:usage-detail-codex")?;
        app.press("id:usage-close")?;
        app.wait_for_gone("id:usage-detail-codex", Duration::from_secs(2))?;
        assert_eq!(app.screen().input_text("id:chat-search")?, Some("one"));
        app.wait_for("id:chat-open-9")
    }

    #[component]
    fn RefreshFixture() -> impl IntoElement {
        let routes = signal(vec![Route::Home]);
        let chat = Chat::new(routes);
        chat.phase.set(Phase::Online);
        // Only DSH is launchable, but the daemon has a Claude account and later
        // discovers Codex. The session picker must not determine quota membership.
        chat.agents.set(agents(&["dsh"]));
        chat.apply(usage(vec![sample_quotas().remove(0)]), false);
        let (tx, mut rx) = mpsc::channel(1);
        chat.commands.replace(Some(tx));
        spawn(async move {
            assert_eq!(
                rx.recv().await,
                Some(Command::RefreshQuotas { provider: None })
            );
            let mut loading = sample_quotas();
            loading.truncate(2);
            for card in &mut loading {
                card.status = QuotaStatus::Loading;
                card.windows.clear();
                card.account = None;
                card.plan = None;
                card.updated_at_ms = None;
                card.error = None;
            }
            batch(|| {
                chat.pending.set(false);
                chat.apply(usage(loading), false);
            });
        });
        view()
            .flex_1()
            .child(nav_stack().w_full().flex_1().child(chat.home_page(routes)))
            .child(button().child(text("Result")).on_press(move || {
                let mut fresh = sample_quotas();
                fresh[0].windows[1].used_percent = Some(95.);
                chat.apply(usage(fresh), false);
            }))
            .child(button().child(text("Sign out")).on_press(move || {
                chat.apply(usage(Vec::new()), false);
            }))
    }

    #[test]
    fn refresh_all_follows_daemon_accounts_not_launchable_agents() -> Result<(), String> {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<RefreshFixture>());
        config.environment.color_scheme = nsh_engine::ColorScheme::Dark;
        config.environment.reduce_motion = true;
        config.viewport = Size::new(px(440.), px(740.));
        let mut app = Headless::start(config).unwrap();
        app.wait_for("id:usage-chip-claude >> text:92%")?;
        assert!(!app.screen().matches("id:usage-chip-dsh")?);
        let value = app.screen().layout("text:92%")?.unwrap().bounds;
        app.press("id:usage-refresh-all")?;
        app.wait_for("id:usage-chip-codex >> id:usage-loading")?;
        assert!(!app.screen().matches("id:usage-chip-dsh")?);
        assert!(
            !app.screen()
                .matches("id:usage-chip-codex >> id:usage-meter")?
        );
        assert!(!app.shows("…") && !app.shows("—"));
        assert!(
            app.screen()
                .matches("id:usage-chip-claude >> id:usage-loading")?
        );
        assert!(
            app.screen()
                .matches("id:usage-chip-claude >> id:usage-meter")?
        );
        assert_eq!(app.screen().layout("text:92%")?.unwrap().bounds, value);
        let chip = app
            .screen()
            .accessibility(Some("id:usage-chip-claude"))?
            .unwrap();
        assert!(chip.busy && chip.name.contains("92%") && chip.name.contains("Loading"));
        assert!(!app.screen().enabled("id:usage-refresh-all")?);
        app.press("id:usage-chip-claude")?;
        app.wait_for("id:usage-detail-claude >> text:74%")?;
        app.wait_for("text:dev@example.com")?;
        app.wait_for("text:/Max 5x.*Updated/")?;
        app.press("id:usage-close")?;
        app.wait_for_gone("id:usage-sheet", Duration::from_secs(2))?;
        app.press("Result")?;
        app.wait_for("id:usage-chip-claude >> text:95%")?;
        app.wait_for("id:usage-chip-codex >> text:21%")?;
        assert!(!app.screen().matches("id:usage-loading")? && !app.shows("92%"));
        assert!(app.screen().enabled("id:usage-refresh-all")?);
        app.press("id:usage-chip-dsh")?;
        app.wait_for("id:usage-error-dsh")?;
        app.wait_for("id:usage-retry-dsh")?;
        app.press("id:usage-close")?;
        app.wait_for_gone("id:usage-sheet", Duration::from_secs(2))?;
        app.press("Sign out")?;
        app.wait_for_gone("id:usage-carousel", Duration::from_secs(2))
    }

    #[test]
    fn single_refresh_keeps_balance_and_only_marks_the_requested_agent() -> Result<(), String> {
        #[component]
        fn BalanceFixture() -> impl IntoElement {
            let chat = Chat::new(signal(vec![Route::Home]));
            chat.agents.set(agents(&["codex", "dsh"]));
            let mut cards = sample_quotas();
            let mut balance = cards[1].windows[0].clone();
            balance.used_percent = None;
            balance.remaining = Some(12.);
            balance.unit = Some("cny".into());
            cards[2].windows = vec![balance];
            cards[2].status = QuotaStatus::Ready;
            cards[2].error = None;
            chat.apply(usage(cards), false);
            let (tx, mut rx) = mpsc::channel(1);
            chat.commands.replace(Some(tx));
            spawn(async move {
                // Hold the acknowledgement so the test observes local feedback.
                assert_eq!(
                    rx.recv().await,
                    Some(Command::RefreshQuotas {
                        provider: Some("dsh".into())
                    })
                );
            });
            view()
                .flex_1()
                .child(chat.usage_carousel())
                .child(chat.usage_detail_sheet())
                .child(button().child(text("Finish")).on_press(move || {
                    let mut cards = chat.quotas.get_untracked();
                    cards[2].windows[0].remaining = Some(10.);
                    chat.pending.set(false);
                    chat.apply(usage(cards), false);
                }))
        }
        let mut app = Headless::start(EngineConfig::new(nsh_testing::windowed_root::<
            BalanceFixture,
        >()))
        .unwrap();
        app.wait_for("id:usage-chip-dsh >> text:¥12")?;
        assert!(app.screen().matches("id:usage-chip-claude")?);
        app.press("id:usage-chip-dsh")?;
        app.press("id:usage-refresh-dsh")?;
        app.wait_for("Refreshing…")?;
        app.wait_for("id:usage-detail-dsh >> text:¥12")?;
        app.press("id:usage-close")?;
        app.wait_for_gone("id:usage-sheet", Duration::from_secs(2))?;
        app.wait_for("id:usage-chip-dsh >> id:usage-loading")?;
        assert!(app.shows("¥12") && app.shows("21%"));
        assert_eq!(app.screen().count("id:usage-loading")?, 1);
        assert!(
            !app.screen()
                .matches("id:usage-chip-dsh >> id:usage-meter")?
        );
        app.press("Finish")?;
        app.wait_for("id:usage-chip-dsh >> text:¥10")?;
        assert!(!app.screen().matches("id:usage-loading")?);
        Ok(())
    }

    #[component]
    fn LoadingFixture() -> impl IntoElement {
        let routes = signal(vec![Route::Home]);
        let chat = Chat::new(routes);
        chat.phase.set(Phase::Online);
        chat.agents.set(agents(&["claude", "codex"]));
        let mut loading = sample_quotas();
        loading[0].status = QuotaStatus::Loading;
        loading[0].error = None;
        loading[1].status = QuotaStatus::Loading;
        loading[1].windows.clear();
        loading[1].updated_at_ms = None;
        chat.apply(usage(loading), false);
        chat.usage_sheet.set(Some("codex".into()));
        view().flex_1().child(chat.usage_detail_sheet())
    }

    #[test]
    fn refresh_timeout_preserves_previous_values_and_a_reachable_retry() -> Result<(), String> {
        #[component]
        fn Refreshing() -> impl IntoElement {
            let chat = Chat::new(signal(vec![Route::Home]));
            chat.phase.set(Phase::Online);
            chat.agents.set(agents(&["claude"]));
            let mut quotas = sample_quotas();
            quotas[0].status = QuotaStatus::Loading;
            chat.quotas.set(quotas);
            chat.sync_usage_timeout();
            chat.usage_sheet.set(Some("claude".into()));
            view().flex_1().child(chat.usage_detail_sheet())
        }
        let mut cfg = EngineConfig::new(nsh_testing::windowed_root::<Refreshing>());
        cfg.clock = nsh_engine::Clock::manual(std::time::SystemTime::UNIX_EPOCH);
        cfg.environment.os = nsh_core::platform::Os::Android;
        cfg.environment.reduce_motion = true;
        cfg.environment.safe_area.bottom = px(24.);
        cfg.viewport = Size::new(px(360.), px(640.));
        let mut app = Headless::start(cfg).unwrap();
        let action = "id:usage-refresh-claude";
        app.wait_for("Refreshing…")?;
        let before = app.screen().layout(action)?.unwrap().bounds;
        assert!(!app.screen().enabled(action)?);
        app.run_for(USAGE_LOADING_TIMEOUT + Duration::from_secs(1))?;
        app.wait_for("Refresh timed out. Previous values are shown.")?;
        assert!(app.shows("74%") && app.shows("92%"));
        assert!(app.screen().enabled(action)?);
        let retry = app.screen().layout(action)?.unwrap();
        assert!(!retry.clipped && retry.bounds.bottom() <= px(616.));
        assert_eq!(before, retry.bounds);
        Ok(())
    }

    #[test]
    fn stuck_loading_quota_times_out_on_client_deadline() -> Result<(), String> {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<LoadingFixture>());
        config.clock = nsh_engine::Clock::manual(std::time::SystemTime::UNIX_EPOCH);
        config.environment.reduce_motion = true;
        config.viewport = Size::new(px(390.), px(844.));
        let mut app = Headless::start(config).unwrap();

        app.wait_for("id:usage-detail-codex")?;
        app.wait_for("Refreshing…")?;
        assert!(!app.screen().enabled("id:usage-refresh-codex")?);
        assert!(
            !app.screen()
                .matches("text:Usage check timed out. Try again.")?
        );
        app.run_for(USAGE_LOADING_TIMEOUT + Duration::from_secs(1))?;
        app.wait_for("text:Usage check timed out. Try again.")?;
        app.wait_for("id:usage-retry-codex")?;
        app.wait_for("Retry")?;
        app.press("id:usage-refresh-codex")?;
        Ok(())
    }
}
