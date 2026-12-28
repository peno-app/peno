//! Token generation speed chip and its tooltip.

use super::super::*;
use super::tooltip::*;

const GAUGE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/></svg>"#;

/// Token generation speed from the session statistics.
pub(super) fn speed_chip(session: SessionModel) -> impl IntoElement {
    let stats = session.stats;
    let meta = session.meta;
    when(
        move || {
            let snapshot = stats.get();
            snapshot.live_speed_tps.is_some() || snapshot.last_speed_tps.is_some()
        },
        move || {
            let live = move || stats.with(|snapshot| snapshot.live_speed_tps.is_some());
            let open = signal(false);
            let trigger = button()
                .test_id("composer-token-speed")
                .expanded(move || Some(open.get()))
                .on_press(move || open.update(|value| *value = !*value))
                .accessibility_label(move || {
                    Some(token_speed_tooltip(&meta.get(), &stats.get()).into())
                })
                .min_h(px(28.0))
                .rounded_lg()
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .hover(|s| s.bg(move || theme().accent))
                .active(|s| s.opacity(0.75))
                .flex_none()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .text_color(move || {
                    if live() {
                        crate::ui::theme::accent_ink()
                    } else {
                        theme().muted_foreground
                    }
                })
                .child(control_icon(super::super::BOLT_ICON, 16.0))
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
                    .text_xs()
                    .tabular_nums()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || {
                        if live() {
                            crate::ui::theme::accent_ink()
                        } else {
                            theme().muted_foreground
                        }
                    }),
                );
            super::metric_popover(open, trigger, move || {
                token_speed_tooltip_view(meta, stats).into_element()
            })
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
                format_tokens(tokens),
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
        (input, crate::ui::theme::brand_accent().opacity(0.35)),
        (output, crate::ui::theme::brand_accent()),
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
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(value)
                .text_size(px(12.0))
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
            crate::ui::theme::accent_ink()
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
                    format_tokens(tokens),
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
            live.then(|| (tr("Generating", "生成中"), crate::ui::theme::accent_ink())),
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
            rows = rows.child(tooltip_row(tr("Peak", "峰值"), format_speed(peak), None));
            has_rows = true;
        }
        if let Some(cost) = meta.cost_usd {
            rows = rows.child(tooltip_row(tr("Cost", "费用"), format!("${cost:.3}"), None));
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
                    crate::ui::theme::brand_accent().opacity(0.35),
                    tr("In", "输入"),
                    format_tokens(input),
                ));
            }
            if output > 0 {
                legend = legend.child(token_legend_item(
                    crate::ui::theme::brand_accent(),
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
