//! Settings Advanced tab: explicit network proxy settings.

use peno_daemon::proxy::{ProxyUrlError, normalize_bypass_rules, normalize_proxy_url};

use super::*;

pub(super) fn advanced_tab(store: Store) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(24.0))
        .child(section_description(
            "Network and advanced options.",
            "网络与高级选项。",
        ))
        .child(http_proxy_card(store))
}

fn http_proxy_card(store: Store) -> impl IntoElement {
    let proxy_draft = signal(store.http_proxy_signal().get_untracked());
    let proxy_error = signal(None::<ProxyUrlError>);
    let bypass_draft = signal(store.http_proxy_bypass_signal().get_untracked());
    effect(move || {
        let saved = store.http_proxy_signal().get();
        if proxy_draft.with_untracked(|draft| draft.as_str() != saved.as_str()) {
            proxy_draft.set(saved);
            proxy_error.set(None);
        }
    });
    effect(move || {
        let saved = store.http_proxy_bypass_signal().get();
        if bypass_draft.with_untracked(|draft| draft.as_str() != saved.as_str()) {
            bypass_draft.set(saved);
        }
    });
    settings_card(
        view()
            .w_full()
            .flex_col()
            .gap(px(14.0))
            .px(px(20.0))
            .py(px(18.0))
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        text(move || tr("Network", "网络"))
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().card_foreground),
                    )
                    .child(
                        text(move || {
                            tr(
                                "HTTP proxy for usage requests and agent processes. Leave blank to use system settings and inherited proxy variables.",
                                "用于用量请求和智能体子进程的 HTTP 代理。留空则沿用系统设置和已继承的代理环境变量。",
                            )
                        })
                        .text_size(px(12.5))
                        .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        text(move || tr("HTTP proxy", "HTTP 代理"))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || theme().foreground),
                    )
                    .child(
                        input()
                            .test_id("http-proxy-input")
                            .label(move || tr("HTTP proxy", "HTTP 代理"))
                            .value(move || proxy_draft.get())
                            .placeholder(move || "http://127.0.0.1:7890".to_owned())
                            .auto_correct(false)
                            .auto_capitalize(AutoCapitalize::None)
                            .font_family("monospace")
                            .text_size(px(12.0))
                            .text_color(move || theme().foreground)
                            .w_full()
                            .h(px(32.0))
                            .px(px(9.0))
                            .rounded(px(7.0))
                            .bg(move || theme().background)
                            .border_1()
                            .border_color(move || theme().border)
                            .focus(|s| s.border_color(move || crate::ui::theme::accent_line()))
                            .on_change(move |value: &str| {
                                proxy_draft.set(value.to_owned());
                                proxy_error.set(None);
                            })
                            .on_submit(move |_: &str| {
                                commit_http_proxy(store, proxy_draft, proxy_error);
                            })
                            .on_blur(move |_: &()| {
                                commit_http_proxy(store, proxy_draft, proxy_error);
                            }),
                    )
                    .child(when(
                        move || proxy_error.get().is_some(),
                        move || {
                            text(move || {
                                proxy_error
                                    .get()
                                    .map(proxy_error_message)
                                    .unwrap_or_default()
                            })
                            .test_id("http-proxy-error")
                            .text_size(px(12.0))
                            .text_color(move || theme().destructive)
                        },
                    ))
                    .child(when(
                        move || proxy_error.get().is_none(),
                        move || {
                            text(move || {
                                tr(
                                    "Supports http, https, socks, socks4, and socks5 URLs.",
                                    "支持 http、https、socks、socks4 和 socks5 代理地址。",
                                )
                            })
                            .text_size(px(12.0))
                            .text_color(move || theme().muted_foreground)
                        },
                    )),
            )
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        text(move || tr("Proxy bypass rules", "代理绕过规则"))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || theme().foreground),
                    )
                    .child(
                        input()
                            .test_id("http-proxy-bypass-input")
                            .label(move || tr("Proxy bypass rules", "代理绕过规则"))
                            .value(move || bypass_draft.get())
                            .placeholder(move || "localhost, 127.0.0.1, *.internal".to_owned())
                            .auto_correct(false)
                            .auto_capitalize(AutoCapitalize::None)
                            .font_family("monospace")
                            .text_size(px(12.0))
                            .text_color(move || theme().foreground)
                            .w_full()
                            .h(px(32.0))
                            .px(px(9.0))
                            .rounded(px(7.0))
                            .bg(move || theme().background)
                            .border_1()
                            .border_color(move || theme().border)
                            .focus(|s| s.border_color(move || crate::ui::theme::accent_line()))
                            .on_change(move |value: &str| {
                                bypass_draft.set(value.to_owned());
                            })
                            .on_submit(move |_: &str| {
                                commit_http_proxy_bypass(store, bypass_draft);
                            })
                            .on_blur(move |_: &()| {
                                commit_http_proxy_bypass(store, bypass_draft);
                            }),
                    )
                    .child(
                        text(move || {
                            tr(
                                "Optional. Separate hosts with commas or semicolons; loopback always bypasses.",
                                "可选。用逗号或分号分隔不走代理的主机；本机回环地址始终绕过。",
                            )
                        })
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground),
                    ),
            ),
    )
}

fn commit_http_proxy(store: Store, draft: Signal<String>, error: Signal<Option<ProxyUrlError>>) {
    let value = draft.get_untracked();
    match normalize_proxy_url(&value) {
        Ok(normalized) => {
            error.set(None);
            if value != normalized {
                draft.set(normalized.clone());
            }
            let saved = store
                .http_proxy_signal()
                .with_untracked(|saved| saved.clone());
            if saved != normalized {
                store.set_http_proxy(normalized);
            }
        }
        Err(code) => error.set(Some(code)),
    }
}

fn commit_http_proxy_bypass(store: Store, draft: Signal<String>) {
    let normalized = normalize_bypass_rules(&draft.get_untracked());
    if draft.with_untracked(|value| value.as_str() != normalized.as_str()) {
        draft.set(normalized.clone());
    }
    let saved = store
        .http_proxy_bypass_signal()
        .with_untracked(|saved| saved.clone());
    if saved != normalized {
        store.set_http_proxy_bypass(normalized);
    }
}

fn proxy_error_message(code: ProxyUrlError) -> String {
    match code {
        ProxyUrlError::TooLong => tr("Proxy URL is too long.", "代理地址过长。"),
        ProxyUrlError::Invalid => tr("Enter a valid proxy URL.", "请输入有效的代理地址。"),
        ProxyUrlError::UnsupportedProtocol => tr(
            "Use an http, https, socks, socks4, or socks5 proxy URL.",
            "请使用 http、https、socks、socks4 或 socks5 代理地址。",
        ),
        ProxyUrlError::MissingHost => {
            tr("Proxy URL must include a host.", "代理地址必须包含主机名。")
        }
    }
}
