//! Composer status strip: Git branch, context usage and token speed.

use super::*;

const GAUGE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/></svg>"#;

const TOOLTIP_WIDTH: f32 = 268.0;
const TOOLTIP_PAD_X: f32 = 14.0;
const TOOLTIP_INNER_WIDTH: f32 = TOOLTIP_WIDTH - TOOLTIP_PAD_X * 2.0;

pub(super) fn status_strip(
    session: SessionModel,
    workspace: Option<WorkspaceModel>,
    git: Option<Signal<Option<GitCheckout>>>,
) -> impl IntoElement {
    view()
        .test_id("composer-status-strip")
        .w_full()
        .px(px(16.0))
        .py(px(9.0))
        .border_t_1()
        .border_t_color(move || theme().border.opacity(0.25))
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(when(
                    move || workspace.is_some(),
                    move || workspace_chip(workspace.expect("checked by when")),
                ))
                .child(git_chip(git)),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(speed_chip(session))
                .child(context_chip(session)),
        )
}

/// Bottom-left workspace chip showing which workspace the session belongs to.
fn workspace_chip(workspace: WorkspaceModel) -> impl IntoElement {
    view()
        .test_id("composer-workspace")
        .accessible(true)
        .role(AccessibilityRole::Status)
        .label(move || {
            format!(
                "{}: {}",
                tr("Workspace", "工作区"),
                workspace_display_name(&workspace)
            )
        })
        .min_w(px(0.0))
        .max_w(px(200.0))
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .child(
            view()
                .flex_none()
                .text_color(move || theme().muted_foreground)
                .child(
                    svg(ImageSrc::svg_markup(FOLDER_ICON))
                        .flex_none()
                        .w(px(14.0))
                        .h(px(14.0)),
                ),
        )
        .child(
            text(move || workspace_display_name(&workspace))
                .min_w(px(0.0))
                .text_size(px(11.0))
                .text_color(move || theme().muted_foreground)
                .truncate(),
        )
}

/// Token generation speed from the session statistics.
fn speed_chip(session: SessionModel) -> impl IntoElement {
    let stats = session.stats;
    let meta = session.meta;
    when(
        move || {
            let snapshot = stats.get();
            snapshot.live_speed_tps.is_some() || snapshot.last_speed_tps.is_some()
        },
        move || {
            let live = move || stats.with(|snapshot| snapshot.live_speed_tps.is_some());
            view()
                .test_id("composer-token-speed")
                .accessible(true)
                .role(AccessibilityRole::Status)
                .label(move || token_speed_tooltip(&meta.get(), &stats.get()))
                .flex_none()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .text_color(move || {
                    if live() {
                        theme().primary
                    } else {
                        theme().muted_foreground
                    }
                })
                .tooltip(
                    tooltip()
                        .placement(Placement::Top)
                        .align(Align::End)
                        .offset(Points(8.0))
                        .margin(Points(8.0))
                        .delay(180.0)
                        .starting_class("transition-opacity duration-200 opacity-0")
                        .ending_class("transition-opacity duration-200 opacity-0")
                        .child(token_speed_tooltip_view(meta, stats)),
                )
                .child(
                    text(move || {
                        let snapshot = stats.get();
                        if let Some(tps) = snapshot.live_speed_tps {
                            format!("~{}", format_speed(tps))
                        } else if let Some(tps) = snapshot.last_speed_tps {
                            format_speed(tps)
                        } else {
                            String::new()
                        }
                    })
                    .text_size(px(11.0))
                    .text_color(move || {
                        if live() {
                            theme().primary
                        } else {
                            theme().muted_foreground
                        }
                    }),
                )
        },
    )
}

fn token_speed_tooltip(meta: &SessionMeta, stats: &SessionStats) -> String {
    let mut lines: Vec<String> = Vec::new();
    if let Some(tps) = stats.live_speed_tps {
        let tokens = stats.live_output_tokens.unwrap_or(0);
        lines.push(format!(
            "{}: ~{} · ~{} {}",
            tr("Generating", "生成中"),
            format_speed(tps),
            format_tokens(tokens),
            tr("tokens (estimated)", "tokens（估算）")
        ));
    } else if let Some(tps) = stats.last_speed_tps {
        let mut parts = vec![format_speed(tps)];
        if let Some(tokens) = stats.last_output_tokens {
            parts.push(format!(
                "{} {}",
                tokens,
                tr("output tokens", "输出 tokens")
            ));
        }
        if let Some(ms) = stats.last_generation_ms {
            parts.push(format!("{:.1}s", ms as f64 / 1000.0));
        }
        lines.push(format!(
            "{}: {}",
            tr("Last turn", "上一轮"),
            parts.join(" · ")
        ));
    }
    if let Some(avg) = stats.average_speed_tps() {
        lines.push(format!(
            "{}: {} · {} {}",
            tr("Average", "平均速度"),
            format_speed(avg),
            stats.turns,
            tr("turns", "轮")
        ));
    }
    if stats.total_tokens() > 0 {
        let mut detail = Vec::new();
        if stats.input_tokens > 0 {
            detail.push(format!(
                "{} {}",
                format_tokens(stats.input_tokens),
                tr("in", "输入")
            ));
        }
        if stats.output_tokens > 0 {
            detail.push(format!(
                "{} {}",
                format_tokens(stats.output_tokens),
                tr("out", "输出")
            ));
        }
        let cached = stats.cache_read_tokens + stats.cache_creation_tokens;
        if cached > 0 {
            detail.push(format!(
                "{} {}",
                format_tokens(cached),
                tr("cached", "缓存")
            ));
        }
        let mut session = format!(
            "{} {}",
            format_tokens(stats.total_tokens()),
            tr("total tokens", "总 tokens")
        );
        if !detail.is_empty() {
            session.push_str(&format!(" ({})", detail.join(" · ")));
        }
        lines.push(format!("{}: {}", tr("Session", "本会话"), session));
    }
    if let Some(peak) = stats.peak_speed_tps {
        lines.push(format!("{}: {}", tr("Peak", "峰值"), format_speed(peak)));
    }
    if let Some(cost) = meta.cost_usd {
        lines.push(format!("{}: ${:.3}", tr("Cost", "费用"), cost));
    }
    if lines.is_empty() {
        lines.push(tr(
            "No token speed data yet — send a message to see it.",
            "暂无 token 速度数据——发送消息后即可查看。",
        ));
    }
    lines.join("\n")
}

fn tooltip_icon(markup: &str, color: AdaptiveColor) -> AnyElement {
    view()
        .flex_none()
        .text_color(move || color)
        .child(svg(ImageSrc::svg_markup(markup)).w(px(14.0)).h(px(14.0)))
        .into_element()
}

fn tooltip_header(
    title: String,
    icon: AnyElement,
    accent: AdaptiveColor,
    badge: Option<(String, AdaptiveColor)>,
) -> impl IntoElement {
    let mut row = view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(
            view()
                .flex_none()
                .w(px(24.0))
                .h(px(24.0))
                .rounded(px(7.0))
                .items_center()
                .justify_center()
                .bg(move || accent.opacity(0.12))
                .child(icon),
        )
        .child(
            text(title)
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().muted_foreground)
                .truncate(),
        );
    if let Some((label, color)) = badge {
        row = row.child(
            view()
                .flex_none()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .px(px(6.0))
                .py(px(2.0))
                .rounded_full()
                .bg(move || color.opacity(0.12))
                .child(
                    view()
                        .flex_none()
                        .w(px(5.0))
                        .h(px(5.0))
                        .rounded_full()
                        .bg(move || color),
                )
                .child(
                    text(label)
                        .text_size(px(10.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || color),
                ),
        );
    }
    row
}

fn tooltip_card(
    test_id: &'static str,
    header: impl IntoElement,
    body: impl IntoElement,
) -> impl IntoElement {
    view()
        .test_id(test_id)
        .w(px(TOOLTIP_WIDTH))
        .p(px(TOOLTIP_PAD_X))
        .rounded(px(14.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.55))
        .bg(move || theme().popover)
        .shadow_md()
        .flex_col()
        .gap(px(10.0))
        .child(header)
        .child(body)
}

fn tooltip_hero(value: String, subtitle: String, accent: AdaptiveColor) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(3.0))
        .child(
            text(value)
                .text_size(px(22.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || accent),
        )
        .child(
            text(subtitle)
                .text_size(px(11.0))
                .text_color(move || theme().muted_foreground),
        )
}

fn tooltip_row(
    label: String,
    value: String,
    value_color: Option<AdaptiveColor>,
) -> impl IntoElement {
    let color = value_color.unwrap_or_else(|| theme().foreground);
    view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            text(label)
                .flex_none()
                .text_size(px(11.5))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(value)
                .min_w(px(0.0))
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || color)
                .truncate(),
        )
}

fn tooltip_divider() -> impl IntoElement {
    view()
        .w_full()
        .h(px(1.0))
        .bg(move || theme().border.opacity(0.35))
}

fn tooltip_caption(value: String) -> impl IntoElement {
    text(value)
        .w_full()
        .text_size(px(10.5))
        .text_color(move || theme().muted_foreground)
}

fn tooltip_progress_bar(pct: Option<u8>, color: AdaptiveColor) -> impl IntoElement {
    let width = pct
        .map(|pct| TOOLTIP_INNER_WIDTH * f32::from(pct.min(100)) / 100.0)
        .unwrap_or(0.0);
    let mut track = view()
        .w_full()
        .h(px(6.0))
        .rounded_full()
        .overflow_hidden()
        .flex_row()
        .bg(move || theme().muted);
    if width > 0.0 {
        track = track.child(
            view()
                .flex_none()
                .h_full()
                .w(px(width.max(3.0)))
                .rounded_full()
                .bg(move || color),
        );
    }
    track
}

fn token_breakdown_bar(input: u64, output: u64, cached: u64) -> impl IntoElement {
    let total = input.saturating_add(output).saturating_add(cached);
    let mut bar = view()
        .w_full()
        .h(px(6.0))
        .rounded_full()
        .overflow_hidden()
        .flex_row()
        .bg(move || theme().muted);
    if total == 0 {
        return bar;
    }
    for (amount, color) in [
        (input, theme().primary.opacity(0.40)),
        (output, theme().primary),
        (cached, theme().muted_foreground.opacity(0.45)),
    ] {
        if amount > 0 {
            let width = (amount as f32 / total as f32) * TOOLTIP_INNER_WIDTH;
            bar = bar.child(
                view()
                    .flex_none()
                    .h_full()
                    .w(px(width.max(2.0)))
                    .bg(move || color),
            );
        }
    }
    bar
}

fn token_legend_item(color: AdaptiveColor, label: String, value: String) -> impl IntoElement {
    view()
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .child(
            view()
                .flex_none()
                .w(px(6.0))
                .h(px(6.0))
                .rounded_full()
                .bg(move || color),
        )
        .child(
            text(label)
                .text_size(px(10.5))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(value)
                .text_size(px(10.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().foreground),
        )
}

fn token_speed_tooltip_view(
    meta: Signal<SessionMeta>,
    stats: Signal<SessionStats>,
) -> impl IntoElement {
    dynamic(move || {
        let meta = meta.get();
        let stats = stats.get();
        let live = stats.live_speed_tps.is_some();
        let accent = if live {
            theme().primary
        } else {
            theme().foreground
        };
        let (hero, subtitle) = if let Some(tps) = stats.live_speed_tps {
            let tokens = stats.live_output_tokens.unwrap_or(0);
            (
                format!("~{}", format_speed(tps)),
                format!(
                    "{} · ~{} {}",
                    tr("Generating", "生成中"),
                    format_tokens(tokens),
                    tr("tokens (estimated)", "tokens（估算）")
                ),
            )
        } else {
            let tps = stats.last_speed_tps.unwrap_or(0.0);
            let mut parts = Vec::new();
            if let Some(tokens) = stats.last_output_tokens {
                parts.push(format!(
                    "{} {}",
                    tokens,
                    tr("output tokens", "输出 tokens")
                ));
            }
            if let Some(ms) = stats.last_generation_ms {
                parts.push(format!("{:.1}s", ms as f64 / 1000.0));
            }
            let subtitle = if parts.is_empty() {
                tr("Last turn", "上一轮")
            } else {
                format!("{} · {}", tr("Last turn", "上一轮"), parts.join(" · "))
            };
            (format_speed(tps), subtitle)
        };
        let header = tooltip_header(
            tr("Token speed", "Token 速度"),
            tooltip_icon(GAUGE_ICON, accent),
            accent,
            live.then(|| (tr("Generating", "生成中"), theme().primary)),
        );
        let mut body = view()
            .w_full()
            .flex_col()
            .gap(px(10.0))
            .child(tooltip_hero(hero, subtitle, accent));
        let mut rows = view().w_full().flex_col().gap(px(6.0));
        let mut has_rows = false;
        if let Some(avg) = stats.average_speed_tps() {
            rows = rows.child(tooltip_row(
                tr("Average", "平均速度"),
                format!(
                    "{} · {} {}",
                    format_speed(avg),
                    stats.turns,
                    tr("turns", "轮")
                ),
                None,
            ));
            has_rows = true;
        }
        if let Some(peak) = stats.peak_speed_tps {
            rows = rows.child(tooltip_row(
                tr("Peak", "峰值"),
                format_speed(peak),
                None,
            ));
            has_rows = true;
        }
        if let Some(cost) = meta.cost_usd {
            rows = rows.child(tooltip_row(
                tr("Cost", "费用"),
                format!("${cost:.3}"),
                None,
            ));
            has_rows = true;
        }
        if has_rows {
            body = body.child(tooltip_divider()).child(rows);
        }
        let total = stats.total_tokens();
        if total > 0 {
            let input = stats.input_tokens;
            let output = stats.output_tokens;
            let cached = stats.cache_read_tokens + stats.cache_creation_tokens;
            let mut legend = view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .pt(px(1.0));
            if input > 0 {
                legend = legend.child(token_legend_item(
                    theme().primary.opacity(0.40),
                    tr("In", "输入"),
                    format_tokens(input),
                ));
            }
            if output > 0 {
                legend = legend.child(token_legend_item(
                    theme().primary,
                    tr("Out", "输出"),
                    format_tokens(output),
                ));
            }
            if cached > 0 {
                legend = legend.child(token_legend_item(
                    theme().muted_foreground.opacity(0.45),
                    tr("Cached", "缓存"),
                    format_tokens(cached),
                ));
            }
            body = body
                .child(tooltip_divider())
                .child(tooltip_row(
                    tr("Session", "本会话"),
                    format!(
                        "{} {}",
                        format_tokens(total),
                        tr("total tokens", "总 tokens")
                    ),
                    None,
                ))
                .child(token_breakdown_bar(input, output, cached))
                .child(legend);
        }
        tooltip_card("token-speed-tooltip", header, body.into_element())
    })
}

/// Bottom-left Git branch / detached commit chip. Copies the branch name on
/// click and briefly shows a check mark.
fn git_chip(git: Option<Signal<Option<GitCheckout>>>) -> impl IntoElement {
    let copied = signal(false);
    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .child(when(
            move || git.is_some_and(|signal| signal.get().is_some()),
            move || {
                let signal = git.expect("checked by when");
                button()
                    .test_id("composer-git-branch")
                    .accessibility_label(move || {
                        Some(SharedString::from(if copied.get() {
                            tr("Branch copied", "分支已复制")
                        } else {
                            match signal.get() {
                                Some(checkout) => format!(
                                    "{} — {}",
                                    checkout.description(),
                                    tr("copy to clipboard", "复制到剪贴板")
                                ),
                                None => tr("Git branch", "Git 分支"),
                            }
                        }))
                    })
                    .min_w(px(0.0))
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .cursor_pointer()
                    .active(|s| s.opacity(0.65))
                    .tooltip(tooltip().child(
                        view()
                            .px(px(9.0))
                            .py(px(6.0))
                            .rounded(px(7.0))
                            .border_1()
                            .border_color(move || theme().border)
                            .bg(move || theme().card)
                            .child(
                                text(move || match signal.get() {
                                    Some(checkout) => {
                                        format!(
                                            "{} · {}",
                                            checkout.description(),
                                            tr("Click to copy", "点击复制")
                                        )
                                    }
                                    None => String::new(),
                                })
                                .text_size(px(11.0))
                                .text_color(move || theme().foreground),
                            ),
                    ))
                    .on_press(move || {
                        if let Some(checkout) = signal.get_untracked() {
                            let _ = set_clipboard_text(checkout.copy_text());
                            copied.set(true);
                            set_timeout(Duration::from_millis(1200), move || copied.set(false));
                        }
                    })
                    .child(
                        view()
                            .flex_none()
                            .text_color(move || {
                                if copied.get() {
                                    theme().primary
                                } else {
                                    theme().muted_foreground
                                }
                            })
                            .child(
                                svg(move || {
                                    let detached = matches!(
                                        signal.get(),
                                        Some(GitCheckout::Detached(_))
                                    );
                                    ImageSrc::svg_markup(if copied.get() {
                                        CHECK_ICON
                                    } else if detached {
                                        COMMIT_ICON
                                    } else {
                                        GIT_BRANCH_ICON
                                    })
                                })
                                .flex_none()
                                .w(px(14.0))
                                .h(px(14.0)),
                            ),
                    )
                    .child(
                        text(move || {
                            if copied.get() {
                                tr("Copied", "已复制")
                            } else {
                                signal
                                    .get()
                                    .map(|checkout| checkout.label())
                                    .unwrap_or_default()
                            }
                        })
                        .min_w(px(0.0))
                        .text_size(px(11.0))
                        .text_color(move || {
                            if copied.get() {
                                theme().primary
                            } else {
                                theme().muted_foreground
                            }
                        })
                        .truncate(),
                    )
            },
        ))
}

/// Bottom-right context usage: small progress ring + percentage, with a
/// tooltip showing used / window tokens. Unknown usage shows an em dash
/// instead of a misleading 0%.
fn context_chip(session: SessionModel) -> impl IntoElement {
    let meta_signal = session.meta;
    let meta = move || meta_signal.get();
    let pct = move || context_percent(&meta());
    let color = move || match pct() {
        Some(pct) if pct >= 90 => theme().destructive,
        Some(pct) if pct >= 70 => theme().chart_2,
        _ => theme().muted_foreground,
    };
    view()
        .test_id("composer-context-usage")
        .accessible(true)
        .role(AccessibilityRole::Status)
        .label(move || context_tooltip(&meta()))
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .text_color(color)
        .tooltip(
            tooltip()
                .placement(Placement::Top)
                .align(Align::End)
                .offset(Points(8.0))
                .margin(Points(8.0))
                .delay(180.0)
                .starting_class("transition-opacity duration-200 opacity-0")
                .ending_class("transition-opacity duration-200 opacity-0")
                .child(context_tooltip_view(meta_signal)),
        )
        .child(
            svg(move || ImageSrc::svg_markup(&context_ring_markup(pct())))
                .flex_none()
                .w(px(14.0))
                .h(px(14.0)),
        )
        .child(
            text(move || match pct() {
                Some(pct) => format!("{pct}%"),
                None => "—".to_owned(),
            })
            .text_size(px(11.0))
            .text_color(color),
        )
}

fn context_percent(meta: &SessionMeta) -> Option<u8> {
    if let (Some(tokens), Some(window)) = (
        meta.context_tokens,
        meta.context_window.filter(|window| *window > 0),
    ) {
        let pct = ((tokens as f64 / window as f64) * 100.0).round();
        return Some(pct.clamp(0.0, 100.0) as u8);
    }
    let ratio = meta.context_ratio.filter(|ratio| ratio.is_finite() && *ratio > 0.0)?;
    let pct = (ratio * 100.0).round();
    Some(pct.clamp(0.0, 100.0) as u8)
}

fn context_tooltip(meta: &SessionMeta) -> String {
    match (
        meta.context_tokens,
        meta.context_window.filter(|w| *w > 0),
        meta.context_ratio,
    ) {
        (Some(tokens), Some(window), _) => {
            let pct = context_percent(meta).unwrap_or(0);
            format!(
                "{} {} / {} tokens ({pct}%)",
                tr("Context", "上下文"),
                format_tokens(tokens),
                format_tokens(window)
            )
        }
        (Some(tokens), None, _) => {
            format!(
                "{} ~{} tokens · {}",
                tr("Context", "上下文"),
                format_tokens(tokens),
                tr("window size unknown", "窗口大小未知")
            )
        }
        (None, _, Some(ratio)) if ratio.is_finite() && ratio > 0.0 => {
            let pct = context_percent(meta).unwrap_or(0);
            format!(
                "{} {pct}% · {}",
                tr("Context", "上下文"),
                tr("window size unknown", "窗口大小未知")
            )
        }
        _ => tr(
            "No context data yet — send a message to see it",
            "暂无上下文数据——发送消息后即可查看",
        ),
    }
}

fn context_tone(pct: u8) -> AdaptiveColor {
    if pct >= 90 {
        theme().destructive
    } else if pct >= 70 {
        theme().chart_2
    } else {
        theme().primary
    }
}

fn context_tooltip_view(meta: Signal<SessionMeta>) -> impl IntoElement {
    dynamic(move || {
        let meta = meta.get();
        let window = meta.context_window.filter(|window| *window > 0);
        let ratio = meta
            .context_ratio
            .filter(|ratio| ratio.is_finite() && *ratio > 0.0);
        match (meta.context_tokens, window, ratio) {
            (Some(tokens), Some(window), _) => {
                let pct = context_percent(&meta).unwrap_or(0);
                let tone = context_tone(pct);
                let remaining = window.saturating_sub(tokens);
                let remaining_pct = 100u8.saturating_sub(pct);
                let markup = context_ring_markup(Some(pct));
                let header = tooltip_header(
                    tr("Context usage", "上下文占用"),
                    tooltip_icon(&markup, tone),
                    tone,
                    None,
                );
                let body = view()
                    .w_full()
                    .flex_col()
                    .gap(px(10.0))
                    .child(tooltip_hero(
                        format!("{pct}%"),
                        format!("{} / {} tokens", format_tokens(tokens), format_tokens(window)),
                        tone,
                    ))
                    .child(tooltip_progress_bar(Some(pct), tone))
                    .child(tooltip_divider())
                    .child(
                        view()
                            .w_full()
                            .flex_col()
                            .gap(px(6.0))
                            .child(tooltip_row(
                                tr("Used", "已用"),
                                format!("{} tokens", format_tokens(tokens)),
                                None,
                            ))
                            .child(tooltip_row(
                                tr("Window", "窗口"),
                                format!("{} tokens", format_tokens(window)),
                                None,
                            ))
                            .child(tooltip_row(
                                tr("Remaining", "剩余"),
                                format!(
                                    "{} tokens ({remaining_pct}%)",
                                    format_tokens(remaining)
                                ),
                                None,
                            )),
                    )
                    .child(tooltip_caption(tr(
                        "Estimated from the latest turn's prompt size.",
                        "根据最近一轮请求的上下文大小估算。",
                    )));
                tooltip_card("context-usage-tooltip", header, body.into_element())
            }
            (Some(tokens), None, _) => {
                let markup = context_ring_markup(None);
                let tone = theme().muted_foreground;
                let header = tooltip_header(
                    tr("Context usage", "上下文占用"),
                    tooltip_icon(&markup, tone),
                    tone,
                    None,
                );
                let body = view()
                    .w_full()
                    .flex_col()
                    .gap(px(10.0))
                    .child(tooltip_hero(
                        format!("~{} tokens", format_tokens(tokens)),
                        tr("Window size unknown", "窗口大小未知"),
                        theme().foreground,
                    ))
                    .child(tooltip_divider())
                    .child(tooltip_row(
                        tr("Window", "窗口"),
                        tr("Not reported", "未上报"),
                        Some(theme().muted_foreground),
                    ))
                    .child(tooltip_caption(tr(
                        "The provider didn't report the model's context window.",
                        "提供方未返回该模型的上下文窗口大小。",
                    )));
                tooltip_card("context-usage-tooltip", header, body.into_element())
            }
            (None, _, Some(ratio)) => {
                let pct = context_percent(&meta).unwrap_or(0);
                let tone = context_tone(pct);
                let markup = context_ring_markup(Some(pct));
                let header = tooltip_header(
                    tr("Context usage", "上下文占用"),
                    tooltip_icon(&markup, tone),
                    tone,
                    None,
                );
                let body = view()
                    .w_full()
                    .flex_col()
                    .gap(px(10.0))
                    .child(tooltip_hero(
                        format!("{pct}%"),
                        tr("of the context window", "占上下文窗口的比例"),
                        tone,
                    ))
                    .child(tooltip_progress_bar(Some(pct), tone))
                    .child(tooltip_divider())
                    .child(
                        view()
                            .w_full()
                            .flex_col()
                            .gap(px(6.0))
                            .child(tooltip_row(
                                tr("Reported usage", "上报占用"),
                                format!("{:.1}%", ratio * 100.0),
                                None,
                            ))
                            .child(tooltip_row(
                                tr("Window", "窗口"),
                                tr("Unknown", "未知"),
                                Some(theme().muted_foreground),
                            )),
                    )
                    .child(tooltip_caption(tr(
                        "The provider reported only a usage ratio, not token counts.",
                        "提供方仅返回占用比例，未返回 token 数。",
                    )));
                tooltip_card("context-usage-tooltip", header, body.into_element())
            }
            _ => {
                let markup = context_ring_markup(None);
                let tone = theme().muted_foreground;
                let header = tooltip_header(
                    tr("Context usage", "上下文占用"),
                    tooltip_icon(&markup, tone),
                    tone,
                    None,
                );
                let body = text(tr(
                    "No context data yet — send a message to see it",
                    "暂无上下文数据——发送消息后即可查看",
                ))
                .w_full()
                .text_size(px(11.5))
                .text_color(move || theme().muted_foreground);
                tooltip_card("context-usage-tooltip", header, body.into_element())
            }
        }
    })
}

fn context_ring_markup(pct: Option<u8>) -> String {
    const CENTER: f32 = 7.0;
    const RADIUS: f32 = 5.2;
    let circumference = 2.0 * std::f32::consts::PI * RADIUS;
    let filled = circumference * f32::from(pct.unwrap_or(0).min(100)) / 100.0;
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 14 14"><circle cx="{CENTER}" cy="{CENTER}" r="{RADIUS}" fill="none" stroke="currentColor" stroke-opacity="0.22" stroke-width="1.8"/><circle cx="{CENTER}" cy="{CENTER}" r="{RADIUS}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-dasharray="{filled:.2} {:.2}" transform="rotate(-90 {CENTER} {CENTER})"/></svg>"#,
        (circumference - filled).max(0.0)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::events::PermissionMode;
    use crate::agent::provider::ProviderKind;
    use crate::state::{SessionMeta, SessionStatus, TitleSource, TitleStage};

    fn meta() -> SessionMeta {
        SessionMeta {
            title: String::new(),
            title_source: TitleSource::Default,
            title_stage: TitleStage::Seed,
            status: SessionStatus::Idle,
            provider: ProviderKind::Qoder,
            session_id: None,
            started: false,
            draft: false,
            model: None,
            permission_mode: PermissionMode::Ask,
            cost_usd: None,
            context_tokens: None,
            context_window: None,
            context_ratio: None,
            updated_at: 0,
            pinned: false,
            archived: false,
        }
    }

    #[test]
    fn context_ratio_is_used_when_window_is_unknown() {
        let mut meta = meta();
        meta.context_ratio = Some(0.13812);
        assert_eq!(context_percent(&meta), Some(14));
        let tooltip = context_tooltip(&meta);
        assert!(tooltip.contains("14%"), "{tooltip}");
        assert!(tooltip.contains("window size unknown"), "{tooltip}");
    }

    #[test]
    fn token_and_window_take_precedence_over_ratio() {
        let mut meta = meta();
        meta.context_tokens = Some(12_500);
        meta.context_window = Some(200_000);
        meta.context_ratio = Some(0.9);
        assert_eq!(context_percent(&meta), Some(6));
    }
}
