use crate::probe::Failure;
use nsh_core::prelude::locale;

pub fn tr(en: &'static str, zh: &'static str) -> &'static str {
    if locale().as_str().starts_with("zh") {
        zh
    } else {
        en
    }
}

pub fn problem(failure: Failure) -> &'static str {
    match failure {
        Failure::Invitation => tr(
            "Copy a fresh test invitation from Desktop → Settings → Mobile test.",
            "请从桌面端「设置 → 手机联测」复制新的测试邀请。",
        ),
        Failure::Address => tr(
            "Use wss://host/v1/ws without credentials or query parameters. ws:// is for local testing only.",
            "请使用 wss://主机/v1/ws，不要附带凭据或查询参数。ws:// 仅限本机调试。",
        ),
        Failure::Transport => tr(
            "Check the relay address and make sure relayd is running. On a phone, use a reachable WSS server.",
            "请检查地址和 relayd 服务。真机请使用手机可访问的 WSS 地址。",
        ),
        Failure::Tls => tr(
            "Check the relay’s TLS certificate and hostname.",
            "请检查中继的 TLS 证书和主机名。",
        ),
        Failure::Timeout => tr(
            "No result within 15 seconds. Check your network and retry.",
            "15 秒内未完成测试，请检查网络后重试。",
        ),
        Failure::RateLimited => tr(
            "Relay rate limit reached. Try again in a minute.",
            "已触发中继限流，请稍等一分钟再试。",
        ),
        Failure::Rejected => tr(
            "The relay rejected a request. Check the relay configuration.",
            "中继拒绝了请求，请检查服务配置。",
        ),
        Failure::Protocol => tr(
            "Unexpected response. Check that the server supports relay v1.",
            "响应异常，请确认服务支持中继协议 v1。",
        ),
        Failure::Mismatch => tr(
            "The returned packet did not match the test packet.",
            "返回的数据与测试包不一致。",
        ),
        Failure::Cancelled => tr("Test cancelled", "测试已取消"),
    }
}
