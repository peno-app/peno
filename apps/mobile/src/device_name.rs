//! Phone identity and user-set device name.

use std::sync::OnceLock;

use nsh_core::prelude::{os_version, try_os};
use nsh_core::storage::Storage;

pub(crate) const DEVICE_NAME_MAX_CHARS: usize = 64;
const STORAGE_KEY: &str = "device_name_v1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DeviceIdentity {
    pub name: String,
    pub model: Option<String>,
    pub os: Option<String>,
    pub os_version: Option<String>,
}

static SYSTEM_IDENTITY: OnceLock<DeviceIdentity> = OnceLock::new();

/// Captures the system identity on the UI thread before any connection task reads it.
pub(crate) fn capture_system_identity() {
    let _ = SYSTEM_IDENTITY.get_or_init(probe_system_identity);
}

pub(crate) fn system_identity() -> &'static DeviceIdentity {
    SYSTEM_IDENTITY.get_or_init(probe_system_identity)
}

/// The phone's effective display name: the custom name when set, else the system default.
pub(crate) fn effective_display_name(custom: &str) -> String {
    sanitize_device_name(custom).unwrap_or_else(|| system_identity().name.clone())
}

pub(crate) fn stored_custom_name() -> Option<String> {
    Storage::get_item(STORAGE_KEY).and_then(|raw| sanitize_device_name(&raw))
}

pub(crate) fn save_custom_name(name: Option<&str>) -> bool {
    match name.and_then(sanitize_device_name) {
        Some(name) => Storage::set_item(STORAGE_KEY, name).is_ok(),
        None => {
            Storage::remove_item(STORAGE_KEY);
            true
        }
    }
}

pub(crate) fn sanitize_device_name(raw: &str) -> Option<String> {
    clean_device_text(raw, DEVICE_NAME_MAX_CHARS)
}

fn clean_device_text(raw: &str, max_chars: usize) -> Option<String> {
    let trimmed: String = raw
        .trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(max_chars)
        .collect();
    (!trimmed.is_empty()).then_some(trimmed)
}

#[cfg_attr(not(any(target_os = "ios", target_os = "android")), allow(dead_code))]
fn is_generic_name(name: &str) -> bool {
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

#[cfg_attr(not(any(target_os = "ios", target_os = "android")), allow(dead_code))]
fn resolve_default_name(raw_name: Option<&str>, model: Option<&str>, fallback: &str) -> String {
    if let Some(name) = raw_name
        .map(str::trim)
        .filter(|name| !name.is_empty() && !is_generic_name(name))
    {
        return name.to_owned();
    }
    if let Some(model) = model.map(str::trim).filter(|model| !model.is_empty()) {
        return model.to_owned();
    }
    fallback.to_owned()
}

#[cfg_attr(not(any(target_os = "ios", target_os = "android")), allow(dead_code))]
fn platform_os_version_text() -> Option<String> {
    if try_os().is_none() {
        return None;
    }
    let (major, minor) = os_version();
    Some(format!("{major}.{minor}"))
}

#[cfg(target_os = "ios")]
fn probe_system_identity() -> DeviceIdentity {
    let mut raw_name = None;
    let mut raw_model = None;
    let mut raw_os = None;
    let mut raw_os_version = None;
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        let device = objc2_ui_kit::UIDevice::currentDevice(mtm);
        raw_name = clean_device_text(&device.name().to_string(), 64);
        raw_model = clean_device_text(&device.model().to_string(), 64);
        raw_os = clean_device_text(&device.systemName().to_string(), 32);
        raw_os_version = clean_device_text(&device.systemVersion().to_string(), 32);
    }
    let marketing = hardware_machine().as_deref().and_then(marketing_model);
    let model = marketing.map(str::to_owned).or(raw_model.clone());
    let name = resolve_default_name(
        raw_name.as_deref(),
        model.as_deref(),
        raw_model.as_deref().unwrap_or("iPhone"),
    );
    DeviceIdentity {
        name,
        model,
        os: raw_os.or_else(|| Some("iOS".to_owned())),
        os_version: raw_os_version.or_else(platform_os_version_text),
    }
}

#[cfg(target_os = "ios")]
fn hardware_machine() -> Option<String> {
    let mut uts: libc::utsname = unsafe { std::mem::zeroed() };
    if unsafe { libc::uname(&mut uts) } != 0 {
        return None;
    }
    let machine = unsafe { std::ffi::CStr::from_ptr(uts.machine.as_ptr()) }
        .to_str()
        .ok()?
        .trim();
    (!machine.is_empty()).then(|| machine.to_owned())
}

#[cfg(target_os = "ios")]
fn marketing_model(identifier: &str) -> Option<&'static str> {
    Some(match identifier {
        "iPhone17,5" => "iPhone 16e",
        "iPhone17,1" => "iPhone 16 Pro",
        "iPhone17,2" => "iPhone 16 Pro Max",
        "iPhone17,3" => "iPhone 16",
        "iPhone17,4" => "iPhone 16 Plus",
        "iPhone16,1" => "iPhone 15 Pro",
        "iPhone16,2" => "iPhone 15 Pro Max",
        "iPhone15,4" => "iPhone 15",
        "iPhone15,5" => "iPhone 15 Plus",
        "iPhone15,2" => "iPhone 14 Pro",
        "iPhone15,3" => "iPhone 14 Pro Max",
        "iPhone14,7" => "iPhone 14",
        "iPhone14,8" => "iPhone 14 Plus",
        "iPhone14,6" => "iPhone SE (3rd generation)",
        "iPhone14,5" => "iPhone 13",
        "iPhone14,4" => "iPhone 13 mini",
        "iPhone14,2" => "iPhone 13 Pro",
        "iPhone14,3" => "iPhone 13 Pro Max",
        "iPhone13,1" => "iPhone 12 mini",
        "iPhone13,2" => "iPhone 12",
        "iPhone13,3" => "iPhone 12 Pro",
        "iPhone13,4" => "iPhone 12 Pro Max",
        "iPhone12,8" => "iPhone SE (2nd generation)",
        "iPhone12,1" => "iPhone 11",
        "iPhone12,3" => "iPhone 11 Pro",
        "iPhone12,5" => "iPhone 11 Pro Max",
        "iPhone11,2" => "iPhone XS",
        "iPhone11,4" | "iPhone11,6" => "iPhone XS Max",
        "iPhone11,8" => "iPhone XR",
        "iPhone10,3" | "iPhone10,6" => "iPhone X",
        "iPhone10,1" | "iPhone10,4" => "iPhone 8",
        "iPhone10,2" | "iPhone10,5" => "iPhone 8 Plus",
        "iPhone9,1" | "iPhone9,3" => "iPhone 7",
        "iPhone9,2" | "iPhone9,4" => "iPhone 7 Plus",
        "iPhone8,1" => "iPhone 6s",
        "iPhone8,2" => "iPhone 6s Plus",
        "iPhone8,4" => "iPhone SE (1st generation)",
        "iPad16,5" | "iPad16,6" => "iPad Pro 13-inch (M4)",
        "iPad16,3" | "iPad16,4" => "iPad Pro 11-inch (M4)",
        "iPad14,10" | "iPad14,11" => "iPad Air 13-inch (M2)",
        "iPad14,8" | "iPad14,9" => "iPad Air 11-inch (M2)",
        "iPad14,5" | "iPad14,6" => "iPad Pro 12.9-inch (6th generation)",
        "iPad14,3" | "iPad14,4" => "iPad Pro 11-inch (4th generation)",
        "iPad14,1" | "iPad14,2" => "iPad mini (6th generation)",
        "iPad13,18" | "iPad13,19" => "iPad (10th generation)",
        "iPad13,16" | "iPad13,17" => "iPad Air (5th generation)",
        "iPad13,8" | "iPad13,9" | "iPad13,10" | "iPad13,11" => {
            "iPad Pro 12.9-inch (5th generation)"
        }
        "iPad13,4" | "iPad13,5" | "iPad13,6" | "iPad13,7" => "iPad Pro 11-inch (3rd generation)",
        "iPad13,1" | "iPad13,2" => "iPad Air (4th generation)",
        "iPad12,1" | "iPad12,2" => "iPad (9th generation)",
        _ => return None,
    })
}

#[cfg(target_os = "android")]
fn probe_system_identity() -> DeviceIdentity {
    let model = android_property("ro.product.model").and_then(|raw| clean_device_text(&raw, 64));
    let os_version = android_property("ro.build.version.release")
        .and_then(|raw| clean_device_text(&raw, 32))
        .or_else(platform_os_version_text);
    let name = resolve_default_name(None, model.as_deref(), "Android");
    DeviceIdentity {
        name,
        model,
        os: Some("Android".to_owned()),
        os_version,
    }
}

#[cfg(target_os = "android")]
fn android_property(name: &str) -> Option<String> {
    let key = std::ffi::CString::new(name).ok()?;
    let mut value = [0 as libc::c_char; 92];
    // SAFETY: `value` has the documented PROP_VALUE_MAX (92) bytes.
    let len = unsafe { libc::__system_property_get(key.as_ptr(), value.as_mut_ptr()) };
    if len <= 0 {
        return None;
    }
    let bytes: Vec<u8> = value[..len as usize]
        .iter()
        .map(|byte| *byte as u8)
        .collect();
    String::from_utf8(bytes).ok()
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn probe_system_identity() -> DeviceIdentity {
    DeviceIdentity {
        name: "Peno Phone".to_owned(),
        model: None,
        os: None,
        os_version: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_name_prefers_personal_name_then_model() {
        assert_eq!(
            resolve_default_name(Some("Alice's iPhone"), Some("iPhone 16 Pro"), "iPhone"),
            "Alice's iPhone"
        );
        assert_eq!(
            resolve_default_name(Some("iPhone"), Some("iPhone 16 Pro"), "iPhone"),
            "iPhone 16 Pro"
        );
        assert_eq!(
            resolve_default_name(Some("iPad"), Some("iPad"), "iPhone"),
            "iPad"
        );
        assert_eq!(resolve_default_name(None, None, "iPhone"), "iPhone");
        assert_eq!(
            resolve_default_name(Some("   "), Some("  "), "Peno Phone"),
            "Peno Phone"
        );
    }

    #[test]
    fn custom_name_sanitizing_matches_daemon_limits() {
        assert_eq!(
            sanitize_device_name("  My Phone  ").as_deref(),
            Some("My Phone")
        );
        assert_eq!(
            sanitize_device_name("bad\nname").as_deref(),
            Some("badname")
        );
        assert_eq!(sanitize_device_name("   "), None);
        assert_eq!(sanitize_device_name(""), None);
        let long = format!("{}extra", "x".repeat(DEVICE_NAME_MAX_CHARS));
        assert_eq!(
            sanitize_device_name(&long),
            Some("x".repeat(DEVICE_NAME_MAX_CHARS))
        );
    }

    #[test]
    fn effective_name_uses_custom_when_present() {
        let system = system_identity().name.clone();
        assert_eq!(effective_display_name("  Studio Phone "), "Studio Phone");
        assert_eq!(effective_display_name("   "), system);
        assert_eq!(effective_display_name(""), system);
    }

    #[cfg(target_os = "ios")]
    #[test]
    fn maps_hardware_identifiers_to_marketing_models() {
        assert_eq!(marketing_model("iPhone16,1"), Some("iPhone 15 Pro"));
        assert_eq!(marketing_model("iPhone17,5"), Some("iPhone 16e"));
        assert_eq!(
            marketing_model("iPad14,3"),
            Some("iPad Pro 11-inch (4th generation)")
        );
        assert_eq!(marketing_model("iPhone99,9"), None);
    }
}
