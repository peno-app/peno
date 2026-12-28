//! Context usage chip: progress ring, percentage and tooltip.

use super::super::*;
use super::tooltip::*;

/// Bottom-right context usage: small progress ring + percentage, with a
/// tooltip showing used / window tokens. Unknown usage shows an em dash
/// instead of a misleading 0%.
pub(super) fn context_chip(session: SessionModel) -> impl IntoElement {
    let meta_signal = session.meta;
    let meta = move || meta_signal.get();
    let pct = move || context_percent(&meta());
    let color = move || match pct() {
        Some(pct) if pct >= 90 => theme().destructive,
        Some(pct) if pct >= 70 => theme().chart_2,
        _ => theme().muted_foreground,
    };
    let open = signal(false);
    let trigger = button()
        .test_id("composer-context-usage")
        .expanded(move || Some(open.get()))
        .on_press(move || open.update(|value| *value = !*value))
        .accessibility_label(move || Some(context_tooltip(&meta()).into()))
        .min_h(px(28.0))
        .rounded_lg()
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .hover(|s| s.bg(move || theme().accent))
        .active(|s| s.opacity(0.75))
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .text_color(color)
        .child(control_icon(crate::ui::theme::signal_icon(), 17.0))
        .child(
            text(move || match pct() {
                Some(pct) => format!("{pct}%"),
                None => "—".to_owned(),
            })
            .text_xs()
            .tabular_nums()
            .font_weight(FontWeight::MEDIUM)
            .text_color(color),
        )
        .child(when(
            move || pct().is_some(),
            move || text(move || tr("used", "已用")).text_xs().text_color(color),
        ));
    super::metric_popover(open, trigger, move || {
        context_tooltip_view(meta_signal).into_element()
    })
}

pub(super) fn context_percent(meta: &SessionMeta) -> Option<u8> {
    if let (Some(tokens), Some(window)) = (
        meta.context_tokens,
        meta.context_window.filter(|window| *window > 0),
    ) {
        let pct = ((tokens as f64 / window as f64) * 100.0).round();
        return Some(pct.clamp(0.0, 100.0) as u8);
    }
    let ratio = meta
        .context_ratio
        .filter(|ratio| ratio.is_finite() && *ratio > 0.0)?;
    let pct = (ratio * 100.0).round();
    Some(pct.clamp(0.0, 100.0) as u8)
}

pub(super) fn context_tooltip(meta: &SessionMeta) -> String {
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
        crate::ui::theme::brand_accent()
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
                        format!(
                            "{} / {} tokens",
                            format_tokens(tokens),
                            format_tokens(window)
                        ),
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
                                format!("{} tokens ({remaining_pct}%)", format_tokens(remaining)),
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
                .text_size(px(13.0))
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
            automation_id: None,
            bot_id: None,
            bot_home: false,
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
