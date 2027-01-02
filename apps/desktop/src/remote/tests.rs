use super::*;
use peno_daemon_api::local::DeviceState;

fn device(link_id: u64, name: Option<&str>, alias: Option<&str>, phase: DevicePhase) -> DeviceInfo {
    DeviceInfo {
        link_id,
        pairing_id: format!("pair-{link_id}"),
        name: name.map(str::to_owned),
        name_custom: false,
        model: None,
        os: None,
        os_version: None,
        alias: alias.map(str::to_owned),
        state: DeviceState::Reconnecting,
        phase,
        reconnect_attempts: 0,
        last_connected_at_ms: None,
        last_failure: None,
        transport: None,
        latency_ms: None,
        latency_at_ms: None,
    }
}

#[test]
fn phone_display_name_prefers_alias_then_personal_name_then_model_then_stable_number() {
    assert_eq!(
        phone_display_name(
            &device(
                1,
                Some("iPhone"),
                Some("Desk phone"),
                DevicePhase::Connected
            ),
            0
        ),
        "Desk phone"
    );
    assert_eq!(
        phone_display_name(
            &device(1, Some("Work iPhone"), None, DevicePhase::Connected),
            0
        ),
        "Work iPhone"
    );
    let mut modeled = device(1, Some("iPhone"), None, DevicePhase::Connected);
    modeled.model = Some("iPad".into());
    assert_eq!(phone_display_name(&modeled, 0), "iPad");
    assert_eq!(
        phone_display_name(&device(1, Some("iPhone"), None, DevicePhase::Connected), 0),
        "iPhone"
    );
    assert_eq!(
        phone_display_name(&device(2, None, None, DevicePhase::Connecting), 1),
        "Phone 2"
    );
    assert_eq!(
        phone_display_name(
            &device(1, Some("Peno Phone"), None, DevicePhase::Connected),
            0
        ),
        "Peno Phone"
    );
    let mut custom_generic = device(1, Some("iPhone"), None, DevicePhase::Connected);
    custom_generic.name_custom = true;
    custom_generic.model = Some("iPhone".into());
    assert_eq!(phone_display_name(&custom_generic, 0), "iPhone");
    let mut custom_with_alias = custom_generic;
    custom_with_alias.alias = Some("Desk phone".into());
    assert_eq!(phone_display_name(&custom_with_alias, 0), "Desk phone");
}

#[test]
fn detail_line_lists_model_os_transport_and_last_seen_without_duplicates() {
    let now = 1_700_000_000_000;
    let mut device = device(1, Some("Work iPhone"), None, DevicePhase::Connected);
    device.model = Some("iPhone".into());
    device.os = Some("iOS".into());
    device.os_version = Some("18.1".into());
    device.transport = Some("relay".into());
    device.last_connected_at_ms = Some(now - 120_000);
    assert_eq!(
        device_detail_line(&device, "Desk", now),
        "iPhone · iOS 18.1 · Relay · Last online 2m ago"
    );
    // A title that already carries the model keeps the detail line compact.
    assert_eq!(
        device_detail_line(&device, &phone_display_name(&device, 0), now),
        "iOS 18.1 · Relay · Last online 2m ago"
    );
}

#[test]
fn status_text_distinguishes_phases_and_relative_last_seen() {
    let now = 1_700_000_000_000;
    let mut connected = device(1, Some("Phone One"), None, DevicePhase::Connected);
    assert_eq!(device_status_text(&connected, now), "Connected");

    connected.phase = DevicePhase::Retrying;
    connected.reconnect_attempts = 5;
    assert_eq!(
        device_status_text(&connected, now),
        "Reconnecting · attempt 5"
    );

    connected.phase = DevicePhase::Unreachable;
    connected.last_connected_at_ms = Some(now - 3_600_000 * 5);
    assert_eq!(
        device_status_text(&connected, now),
        "Unreachable · Last online 5h ago"
    );

    connected.transport = Some("direct".into());
    assert_eq!(
        device_status_text(&connected, now),
        "Offline · same Wi-Fi only · Last online 5h ago"
    );

    connected.phase = DevicePhase::AuthFailed;
    assert_eq!(
        device_status_text(&connected, now),
        "Pairing invalid — re-pair"
    );
}

#[test]
fn aggregate_status_counts_devices_by_verdict() {
    let devices = vec![
        device(1, None, None, DevicePhase::Connected),
        device(2, None, None, DevicePhase::Retrying),
        device(3, None, None, DevicePhase::Unreachable),
    ];
    assert_eq!(
        aggregate_device_status(&devices),
        "1 connected · 1 reconnecting · 1 offline"
    );
}

#[test]
fn latency_only_shows_while_connected_and_fresh() {
    use peno_chat_presentation::latency::LatencyQuality;
    let now = 1_700_000_000_000;
    let mut device = device(1, Some("Work iPhone"), None, DevicePhase::Connected);
    assert_eq!(device_latency_text(&device, now), None);
    device.latency_ms = Some(10);
    device.latency_at_ms = Some(now - 1_000);
    assert_eq!(device_latency_text(&device, now).as_deref(), Some("10 ms"));
    assert_eq!(
        device_latency_quality(&device, now),
        Some(LatencyQuality::Good)
    );

    device.latency_ms = Some(120);
    assert_eq!(
        device_latency_quality(&device, now),
        Some(LatencyQuality::Fair)
    );
    device.latency_ms = Some(320);
    assert_eq!(
        device_latency_quality(&device, now),
        Some(LatencyQuality::Poor)
    );

    device.latency_ms = Some(10);
    device.latency_at_ms = Some(now - 16_000);
    assert_eq!(device_latency_text(&device, now), None);
    assert_eq!(device_latency_quality(&device, now), None);

    device.latency_at_ms = Some(now);
    device.state = DeviceState::Reconnecting;
    device.phase = DevicePhase::Retrying;
    assert_eq!(device_latency_text(&device, now), None);
}
