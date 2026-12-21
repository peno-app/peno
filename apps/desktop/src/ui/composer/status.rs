//! Composer status strip: Git branch, context usage and token speed.

use super::*;

pub(super) fn status_strip(
    session: SessionModel,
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
        .child(git_chip(git))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(speed_chip(session))
                .child(context_chip(session)),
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
                .tooltip(tooltip().child(
                    view()
                        .px(px(9.0))
                        .py(px(6.0))
                        .rounded(px(7.0))
                        .border_1()
                        .border_color(move || theme().border)
                        .bg(move || theme().card)
                        .child(
                            text(move || token_speed_tooltip(&meta.get(), &stats.get()))
                                .text_size(px(11.0))
                                .text_color(move || theme().foreground),
                        ),
                ))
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
    let meta = move || session.meta.get();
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
        .tooltip(tooltip().child(
            view()
                .px(px(9.0))
                .py(px(6.0))
                .rounded(px(7.0))
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().card)
                .child(
                    text(move || context_tooltip(&meta()))
                        .text_size(px(11.0))
                        .text_color(move || theme().foreground),
                ),
        ))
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
    let tokens = meta.context_tokens?;
    let window = meta.context_window.filter(|window| *window > 0)?;
    let pct = ((tokens as f64 / window as f64) * 100.0).round();
    Some(pct.clamp(0.0, 100.0) as u8)
}

fn context_tooltip(meta: &SessionMeta) -> String {
    match (meta.context_tokens, meta.context_window.filter(|w| *w > 0)) {
        (Some(tokens), Some(window)) => {
            let pct = context_percent(meta).unwrap_or(0);
            format!(
                "{} {} / {} tokens ({pct}%)",
                tr("Context", "上下文"),
                format_tokens(tokens),
                format_tokens(window)
            )
        }
        (Some(tokens), None) => {
            format!(
                "{} ~{} tokens · {}",
                tr("Context", "上下文"),
                format_tokens(tokens),
                tr("window size unknown", "窗口大小未知")
            )
        }
        _ => tr(
            "No context data yet — send a message to see it",
            "暂无上下文数据——发送消息后即可查看",
        ),
    }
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
