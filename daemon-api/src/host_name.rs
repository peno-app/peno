//! Host computer display name shared with paired phones.

use std::path::Path;

pub const HOST_NAME_MAX_CHARS: usize = 64;
const MOBILE_SETTINGS_FILE: &str = "mobile-settings.json";

pub fn sanitize(raw: &str) -> Option<String> {
    let trimmed: String = raw
        .trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(HOST_NAME_MAX_CHARS)
        .collect();
    (!trimmed.is_empty()).then_some(trimmed)
}

pub fn detected() -> Option<String> {
    #[cfg(target_os = "macos")]
    if let Some(name) = command_output("/usr/sbin/scutil", &["--get", "ComputerName"])
        .and_then(|raw| sanitize(&raw))
    {
        return Some(name);
    }
    std::env::var("HOSTNAME")
        .ok()
        .and_then(|raw| sanitize(&raw))
        .or_else(|| {
            std::env::var("COMPUTERNAME")
                .ok()
                .and_then(|raw| sanitize(&raw))
        })
        .or_else(platform_host_name)
}

#[cfg(unix)]
fn platform_host_name() -> Option<String> {
    ["/etc/hostname", "/proc/sys/kernel/hostname"]
        .into_iter()
        .find_map(|path| {
            std::fs::read_to_string(path)
                .ok()
                .and_then(|raw| sanitize(&raw))
        })
}

#[cfg(not(unix))]
fn platform_host_name() -> Option<String> {
    None
}

#[cfg(target_os = "macos")]
fn command_output(program: &str, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// Custom desktop name from the desktop app's shared settings, without validation
/// beyond the same trim/limit rules used by the UI.
pub fn stored_custom(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join(MOBILE_SETTINGS_FILE)).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value
        .get("device_name")
        .and_then(serde_json::Value::as_str)
        .and_then(sanitize)
}

/// Resolve a desktop-provided custom name, falling back to the real computer name.
pub fn resolve(custom: Option<&str>) -> String {
    custom
        .and_then(sanitize)
        .or_else(detected)
        .unwrap_or_else(|| "Peno".to_owned())
}

/// Host display name before the desktop app has connected.
pub fn current(dir: &Path) -> String {
    stored_custom(dir)
        .or_else(detected)
        .unwrap_or_else(|| "Peno".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_host_names_like_device_names() {
        assert_eq!(sanitize("  iMini  ").as_deref(), Some("iMini"));
        assert_eq!(sanitize("bad\nname"), Some("badname".into()));
        assert_eq!(sanitize("   "), None);
        assert_eq!(
            sanitize(&"x".repeat(80)).unwrap().len(),
            HOST_NAME_MAX_CHARS
        );
    }

    #[test]
    fn stored_custom_name_reads_the_desktop_mobile_settings() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(MOBILE_SETTINGS_FILE),
            r#"{"device_name":"  Studio Mac  ","relay_lines":[]}"#,
        )
        .unwrap();
        assert_eq!(stored_custom(dir.path()).as_deref(), Some("Studio Mac"));
        std::fs::write(dir.path().join(MOBILE_SETTINGS_FILE), "{broken").unwrap();
        assert!(stored_custom(dir.path()).is_none());
    }

    #[test]
    fn explicit_custom_name_overrides_detection() {
        assert_eq!(resolve(Some("  Studio Mac  ")), "Studio Mac");
        assert_eq!(resolve(Some("   ")), resolve(None));
    }
}
