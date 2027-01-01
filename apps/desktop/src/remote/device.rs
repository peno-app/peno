use super::*;

pub(super) fn is_generic_phone_name(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "手机"
            | "phone"
            | "iphone"
            | "ipad"
            | "ipod"
            | "android"
            | "mobile"
            | "mobile device"
            | "unknown"
    )
}

pub(super) fn phone_display_name(device: &DeviceInfo, index: usize) -> String {
    if let Some(alias) = device
        .alias
        .as_deref()
        .filter(|alias| !alias.trim().is_empty())
    {
        return alias.trim().to_owned();
    }
    if device.name_custom
        && let Some(name) = device
            .name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
    {
        return name.to_owned();
    }
    if let Some(name) = device
        .name
        .as_deref()
        .filter(|name| !is_generic_phone_name(name))
    {
        return name.trim().to_owned();
    }
    if let Some(model) = device
        .model
        .as_deref()
        .filter(|model| !model.trim().is_empty())
    {
        return model.trim().to_owned();
    }
    if let Some(name) = device
        .name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
    {
        return name.trim().to_owned();
    }
    if crate::i18n::chinese() {
        format!("手机 {}", index + 1)
    } else {
        format!("Phone {}", index + 1)
    }
}

pub(super) fn relative_last_seen(last_connected_at_ms: Option<i64>, now_ms: i64) -> Option<String> {
    let ts = last_connected_at_ms?;
    let elapsed = now_ms.saturating_sub(ts).max(0);
    if elapsed < 60_000 {
        Some(tr("Just now", "刚刚"))
    } else if elapsed < 3_600_000 {
        Some(tr_ago("m", "分钟", (elapsed / 60_000) as u64))
    } else if elapsed < 86_400_000 {
        Some(tr_ago("h", "小时", (elapsed / 3_600_000) as u64))
    } else {
        Some(tr_ago("d", "天", (elapsed / 86_400_000) as u64))
    }
}

pub(super) fn device_phase(device: &DeviceInfo) -> DevicePhase {
    if device.state == DeviceState::Online {
        DevicePhase::Connected
    } else {
        device.phase
    }
}

pub(super) fn device_status_text(device: &DeviceInfo, now_ms: i64) -> String {
    match device_phase(device) {
        DevicePhase::Connected => tr("Connected", "已连接"),
        DevicePhase::Connecting => tr("Connecting…", "正在连接…"),
        DevicePhase::Retrying => {
            let attempts = device.reconnect_attempts.max(1);
            if crate::i18n::chinese() {
                format!("连接不稳定 · 第 {attempts} 次重试")
            } else {
                format!("Reconnecting · attempt {attempts}")
            }
        }
        DevicePhase::Unreachable => {
            let label = if device.transport.as_deref() == Some("direct") {
                tr("Offline · same Wi-Fi only", "离线 · 仅同一 Wi-Fi 可用")
            } else {
                tr("Unreachable", "无法连接")
            };
            match relative_last_seen(device.last_connected_at_ms, now_ms) {
                Some(seen) => format!("{} · {} {}", label, tr("Last online", "上次在线"), seen),
                None => label,
            }
        }
        DevicePhase::AuthFailed => tr("Pairing invalid — re-pair", "配对已失效，请重新配对"),
    }
}

pub(super) fn device_status_color(device: &DeviceInfo) -> AdaptiveColor {
    match device_phase(device) {
        DevicePhase::Connected => crate::ui::theme::success_color(),
        DevicePhase::Connecting => crate::ui::theme::brand_accent(),
        DevicePhase::Retrying => crate::ui::theme::warning_color(),
        DevicePhase::Unreachable => theme().muted_foreground,
        DevicePhase::AuthFailed => theme().destructive,
    }
}

pub(super) fn device_latency(device: &DeviceInfo, now_ms: i64) -> Option<u32> {
    use peno_chat_presentation::latency::LATENCY_STALE_MS;
    if device_phase(device) != DevicePhase::Connected {
        return None;
    }
    let latency = device.latency_ms?;
    let at = device.latency_at_ms?;
    (now_ms.saturating_sub(at) <= LATENCY_STALE_MS).then_some(latency)
}

pub(super) fn device_latency_text(device: &DeviceInfo, now_ms: i64) -> Option<String> {
    device_latency(device, now_ms).map(|ms| format!("{ms} ms"))
}

pub(super) fn device_latency_quality(
    device: &DeviceInfo,
    now_ms: i64,
) -> Option<peno_chat_presentation::latency::LatencyQuality> {
    use peno_chat_presentation::latency::latency_quality;
    Some(latency_quality(device_latency(device, now_ms)?))
}

pub(super) fn device_latency_color(device: &DeviceInfo, now_ms: i64) -> Option<AdaptiveColor> {
    use peno_chat_presentation::latency::LatencyQuality;
    Some(match device_latency_quality(device, now_ms)? {
        LatencyQuality::Good => crate::ui::theme::success_color(),
        LatencyQuality::Fair => crate::ui::theme::warning_color(),
        LatencyQuality::Poor => theme().destructive,
    })
}

pub(super) fn aggregate_device_status(devices: &[DeviceInfo]) -> String {
    let connected = devices
        .iter()
        .filter(|device| device_phase(device) == DevicePhase::Connected)
        .count();
    let active = devices
        .iter()
        .filter(|device| {
            matches!(
                device_phase(device),
                DevicePhase::Connecting | DevicePhase::Retrying
            )
        })
        .count();
    let offline = devices
        .iter()
        .filter(|device| {
            matches!(
                device_phase(device),
                DevicePhase::Unreachable | DevicePhase::AuthFailed
            )
        })
        .count();
    let mut parts = Vec::new();
    if connected > 0 {
        parts.push(tr_count("connected", "已连接", connected));
    }
    if active > 0 {
        parts.push(tr_count("reconnecting", "重连中", active));
    }
    if offline > 0 {
        parts.push(tr_count("offline", "离线", offline));
    }
    parts.join(" · ")
}

pub(super) fn device_detail_line(device: &DeviceInfo, title: &str, now_ms: i64) -> String {
    let title_lower = title.to_ascii_lowercase();
    let mut parts = Vec::new();
    if let Some(model) = device
        .model
        .as_deref()
        .map(str::trim)
        .filter(|model| !model.is_empty())
        && !title_lower.contains(&model.to_ascii_lowercase())
    {
        parts.push(model.to_owned());
    }
    let os_label = match (
        device
            .os
            .as_deref()
            .map(str::trim)
            .filter(|os| !os.is_empty()),
        device
            .os_version
            .as_deref()
            .map(str::trim)
            .filter(|version| !version.is_empty()),
    ) {
        (Some(os), Some(version)) => Some(format!("{os} {version}")),
        (Some(os), None) => Some(os.to_owned()),
        (None, Some(_)) | (None, None) => None,
    };
    if let Some(os_label) = os_label
        && !title_lower.contains(&os_label.to_ascii_lowercase())
    {
        parts.push(os_label);
    }
    if let Some(transport) = device.transport.as_deref() {
        let label = match transport {
            "relay" => tr("Relay", "中继"),
            "direct" => tr("LAN direct", "局域网直连"),
            _ => String::new(),
        };
        if !label.is_empty() {
            parts.push(label);
        }
    }
    if let Some(seen) = relative_last_seen(device.last_connected_at_ms, now_ms) {
        parts.push(format!("{} {}", tr("Last online", "上次在线"), seen));
    }
    parts.join(" · ")
}
