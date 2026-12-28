//! Local host information shown in the mobile sharing settings page.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostInfo {
    pub os_label: String,
    pub model_label: Option<String>,
    pub memory_label: Option<String>,
    pub computer_name: Option<String>,
}

pub fn detect() -> HostInfo {
    HostInfo {
        os_label: os_label().to_owned(),
        model_label: model_label(),
        memory_label: memory_label(),
        computer_name: computer_name(),
    }
}

fn os_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "windows") {
        "Windows"
    } else {
        "Linux"
    }
}

fn computer_name() -> Option<String> {
    #[cfg(target_os = "macos")]
    if let Some(name) = command_output("/usr/sbin/scutil", &["--get", "ComputerName"])
        .as_deref()
        .and_then(parse_computer_name)
    {
        return Some(name);
    }
    std::env::var("HOSTNAME")
        .ok()
        .as_deref()
        .and_then(parse_computer_name)
        .or_else(|| {
            std::env::var("COMPUTERNAME")
                .ok()
                .as_deref()
                .and_then(parse_computer_name)
        })
}

fn model_label() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        if let Some(name) = command_output(
            "/usr/sbin/ioreg",
            &["-r", "-n", "product", "-d", "1", "-w", "0"],
        )
        .as_deref()
        .and_then(parse_ioreg_product_name)
        {
            return Some(name);
        }
        if let Some(model) = command_output("/usr/sbin/sysctl", &["-n", "hw.model"])
            .as_deref()
            .and_then(parse_computer_name)
        {
            return Some(format_mac_model_identifier(&model).unwrap_or(model));
        }
    }
    None
}

fn memory_label() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        return command_output("/usr/sbin/sysctl", &["-n", "hw.memsize"])
            .as_deref()
            .and_then(parse_memory_bytes)
            .and_then(format_memory_label);
    }
    #[cfg(target_os = "linux")]
    {
        return std::fs::read_to_string("/proc/meminfo")
            .ok()
            .as_deref()
            .and_then(parse_proc_meminfo_total)
            .and_then(format_memory_label);
    }
    #[allow(unreachable_code)]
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

fn parse_computer_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

#[cfg(any(target_os = "macos", test))]
fn parse_ioreg_product_name(raw: &str) -> Option<String> {
    for marker in ["\"product-name\" = <\"", "\"product-name\" = \""] {
        let Some(start) = raw.find(marker) else {
            continue;
        };
        let rest = &raw[start + marker.len()..];
        let end = rest.find('"')?;
        let value = rest[..end].trim();
        if !value.is_empty() {
            return Some(value.to_owned());
        }
    }
    None
}

#[cfg(any(target_os = "macos", test))]
fn format_mac_model_identifier(model_id: &str) -> Option<String> {
    let trimmed = model_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    let label = if trimmed.starts_with("MacBookPro") {
        "MacBook Pro"
    } else if trimmed.starts_with("MacBookAir") {
        "MacBook Air"
    } else if trimmed.starts_with("MacBook") {
        "MacBook"
    } else if trimmed.starts_with("MacStudio") {
        "Mac Studio"
    } else if trimmed.starts_with("Macmini") {
        "Mac mini"
    } else if trimmed.starts_with("iMacPro") {
        "iMac Pro"
    } else if trimmed.starts_with("iMac") {
        "iMac"
    } else if trimmed.starts_with("MacPro") {
        "Mac Pro"
    } else {
        return None;
    };
    Some(label.to_owned())
}

#[cfg(target_os = "macos")]
fn parse_memory_bytes(raw: &str) -> Option<u64> {
    raw.trim().parse::<u64>().ok().filter(|bytes| *bytes > 0)
}

#[cfg(any(target_os = "linux", test))]
fn parse_proc_meminfo_total(raw: &str) -> Option<u64> {
    let line = raw.lines().find(|line| line.starts_with("MemTotal:"))?;
    let kb = line
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse::<u64>().ok())?;
    kb.checked_mul(1024)
}

fn format_memory_label(bytes: u64) -> Option<String> {
    if bytes == 0 {
        return None;
    }
    let gb = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    let rounded = (gb * 10.0).round() / 10.0;
    if (rounded.fract()).abs() < f64::EPSILON {
        Some(format!("{} GB", rounded as u64))
    } else {
        Some(format!("{rounded:.1} GB"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mac_product_name_from_ioreg_output() {
        let output = r#"  +-o product  <class IOPlatformProductInfo>
        "product-name" = <"Mac mini (2023)">
"#;
        assert_eq!(
            parse_ioreg_product_name(output).as_deref(),
            Some("Mac mini (2023)")
        );
        assert_eq!(
            parse_ioreg_product_name("\"product-name\" = \"MacBook Pro\"\n").as_deref(),
            Some("MacBook Pro")
        );
        assert!(parse_ioreg_product_name("no product").is_none());
    }

    #[test]
    fn formats_model_identifiers_and_memory() {
        assert_eq!(
            format_mac_model_identifier("Macmini9,1").as_deref(),
            Some("Mac mini")
        );
        assert_eq!(
            format_mac_model_identifier("MacBookPro18,3").as_deref(),
            Some("MacBook Pro")
        );
        assert!(format_mac_model_identifier("Mac14,12").is_none());
        assert_eq!(
            format_memory_label(17_179_869_184).as_deref(),
            Some("16 GB")
        );
        assert_eq!(
            parse_proc_meminfo_total("MemTotal:       16384000 kB\n").map(format_memory_label),
            Some(Some("15.6 GB".to_owned()))
        );
    }
}
