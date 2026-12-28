//! Explicit proxy settings. Drafts stay editable after validation errors; the
//! daemon only receives normalized values when a field is submitted or blurred.

use super::*;
use peno_daemon::proxy::{ProxyUrlError, normalize_bypass_rules, normalize_proxy_url};

pub(super) fn advanced_tab(store: Store) -> impl IntoElement {
    let proxy = signal(store.http_proxy_signal().get_untracked());
    let error = signal(None::<ProxyUrlError>);
    let bypass = signal(store.http_proxy_bypass_signal().get_untracked());
    effect(move || {
        let saved = store.http_proxy_signal().get();
        if proxy.with_untracked(|draft| draft != &saved) {
            proxy.set(saved);
            error.set(None);
        }
    });
    effect(move || bypass.set(store.http_proxy_bypass_signal().get()));
    let apply_proxy = move || match normalize_proxy_url(&proxy.get_untracked()) {
        Ok(normalized) => {
            error.set(None);
            proxy.set(normalized.clone());
            if store.http_proxy_signal().get_untracked() != normalized {
                store.set_http_proxy(normalized);
            }
        }
        Err(code) => error.set(Some(code)),
    };
    let apply_bypass = move || {
        let normalized = normalize_bypass_rules(&bypass.get_untracked());
        bypass.set(normalized.clone());
        if store.http_proxy_bypass_signal().get_untracked() != normalized {
            store.set_http_proxy_bypass(normalized);
        }
    };
    view()
        .w_full()
        .pt(px(34.0))
        .child(section_title("Network", "网络"))
        .child(view().mt(px(13.0)).child(section_description(
            "Use a proxy for agent connections and usage requests. Leave the field empty to use the system settings.",
            "为智能体连接和用量请求设置代理。留空则使用系统设置。",
        )))
        .child(view().mt_10().gap(px(13.0))
            .child(field_label("HTTP proxy", "HTTP 代理"))
            .child(settings_input("http-proxy-input", move || tr("HTTP proxy", "HTTP 代理"))
                .value(proxy)
                .placeholder("http://127.0.0.1:8080")
                .font_family("monospace")
                .h(px(42.0))
                .border_color(move || if error.get().is_some() { theme().destructive } else { theme().input })
                .on_change(move |value: &str| {
                    proxy.set(value.to_owned());
                    error.set(None);
                })
                .on_submit(move |_: &str| apply_proxy())
                .on_blur(move |_: &()| apply_proxy()))
            .child(when(move || error.get().is_some(), move || {
                text(move || error.get().map(proxy_error_message).unwrap_or_default())
                    .test_id("http-proxy-error")
                    .text_size(px(13.0))
                    .line_height(px(20.0))
                    .text_color(move || theme().destructive)
            }).otherwise(move || {
                help_text("Supported protocols: HTTP, HTTPS and SOCKS.", "支持 HTTP、HTTPS 和 SOCKS 协议。")
            })))
        .child(view().mt_10().gap(px(13.0))
            .child(field_label("Proxy bypass rules", "代理绕过规则"))
            .child(settings_input("http-proxy-bypass-input", move || tr("Proxy bypass rules", "代理绕过规则"))
                .value(bypass)
                .placeholder("localhost, 127.0.0.1, .internal")
                .font_family("monospace")
                .h(px(42.0))
                .on_change(move |value: &str| bypass.set(value.to_owned()))
                .on_submit(move |_: &str| apply_bypass())
                .on_blur(move |_: &()| apply_bypass()))
            .child(help_text(
                "Separate hosts with commas or semicolons. Loopback connections always bypass the proxy.",
                "用逗号或分号分隔主机名。本机回环连接始终绕过代理。",
            )))
}

fn help_text(en: &'static str, zh: &'static str) -> impl IntoElement {
    text(move || tr(en, zh))
        .text_size(px(13.0))
        .line_height(px(20.0))
        .text_color(move || theme().muted_foreground)
}

fn proxy_error_message(code: ProxyUrlError) -> String {
    match code {
        ProxyUrlError::TooLong => tr("Proxy URL is too long.", "代理地址过长。"),
        ProxyUrlError::Invalid => tr("Enter a valid proxy URL.", "请输入有效的代理地址。"),
        ProxyUrlError::UnsupportedProtocol => tr(
            "Use an http, https, socks, socks4, or socks5 proxy URL.",
            "请使用 http、https、socks、socks4 或 socks5 代理地址。",
        ),
        ProxyUrlError::MissingHost => tr(
            "Enter a host name or IP address.",
            "请输入主机名或 IP 地址。",
        ),
    }
}
