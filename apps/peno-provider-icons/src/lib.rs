//! Bundled monochrome provider marks shared by the desktop and mobile UIs.
//!
//! SVG sources live in `assets/*.svg` so they can be edited and previewed as
//! files, and are embedded with `include_str!` so rendering never depends on
//! asset-server lookups, packaging manifests, or protocol frames. Every SVG
//! uses `currentColor` so callers own the tint.

/// Stable provider IDs that have a bundled mark, in catalog order.
pub const PROVIDER_IDS: [&str; 10] = [
    "claude",
    "pi",
    "codex",
    "qoder",
    "codebuddy",
    "antigravity",
    "commandcode",
    "opencode",
    "dsh",
    "fx",
];

const ICONS: [(&str, &str); 10] = [
    ("claude", include_str!("../assets/claude.svg")),
    ("pi", include_str!("../assets/pi.svg")),
    ("codex", include_str!("../assets/codex.svg")),
    ("qoder", include_str!("../assets/qoder.svg")),
    ("codebuddy", include_str!("../assets/codebuddy.svg")),
    ("antigravity", include_str!("../assets/antigravity.svg")),
    ("commandcode", include_str!("../assets/commandcode.svg")),
    ("opencode", include_str!("../assets/opencode.svg")),
    ("dsh", include_str!("../assets/dsh.svg")),
    ("fx", include_str!("../assets/fx.svg")),
];

// Exact display-name aliases used on the wire when a legacy session summary
// omits `agent_id`. Never use substring matching: short IDs like `pi` and `fx`
// occur inside unrelated product names.
const DISPLAY_NAME_IDS: [(&str, &[&str]); 10] = [
    ("claude", &["claude", "[cc]"]),
    ("pi", &["pi"]),
    ("codex", &["codex"]),
    ("qoder", &["qoder"]),
    ("codebuddy", &["codebuddy"]),
    ("antigravity", &["antigravity"]),
    ("commandcode", &["commandcode", "command code"]),
    ("opencode", &["opencode"]),
    ("dsh", &["dsh", "[dsh]"]),
    ("fx", &["fx"]),
];

/// Returns the bundled `currentColor` SVG markup for a stable provider ID.
pub fn svg(provider_id: &str) -> Option<&'static str> {
    let provider_id = provider_id.trim();
    ICONS
        .iter()
        .find(|(id, _)| *id == provider_id)
        .map(|(_, markup)| *markup)
}

/// Encodes `currentColor` SVG markup as a `data:image/svg+xml` URI with the
/// same escaping as `nsh_core::element::ImageSrc::svg_markup`.
fn to_data_uri(markup: &str) -> String {
    use std::fmt::Write;

    const UNRESERVED: &[u8] = b" -._~!$'()*+,;=:@/?";
    let mut uri = String::with_capacity(markup.len() + 19);
    uri.push_str("data:image/svg+xml,");
    for byte in markup.bytes() {
        if byte.is_ascii_alphanumeric() || UNRESERVED.contains(&byte) {
            uri.push(byte as char);
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

/// Returns a bundled provider mark as a `data:image/svg+xml` URI ready for
/// `<Icon>` or `<Image>` without further encoding.
pub fn data_uri(provider_id: &str) -> Option<String> {
    svg(provider_id).map(to_data_uri)
}

/// Resolves a provider mark from an optional stable ID, then an exact official
/// display name when an older session summary omits `agent_id`.
pub fn for_agent(agent_id: Option<&str>, display_name: &str) -> Option<&'static str> {
    if let Some(markup) = agent_id.and_then(svg) {
        return Some(markup);
    }
    let name = display_name.trim().to_lowercase();
    DISPLAY_NAME_IDS
        .iter()
        .find(|(_, aliases)| aliases.contains(&name.as_str()))
        .and_then(|(id, _)| svg(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_provider_has_one_embedded_svg() {
        assert_eq!(ICONS.len(), PROVIDER_IDS.len());
        for (index, id) in PROVIDER_IDS.iter().enumerate() {
            assert_eq!(ICONS[index].0, *id);
            let markup = svg(id).unwrap();
            assert!(markup.starts_with("<svg "));
            assert!(markup.trim_end().ends_with("</svg>"));
            assert!(markup.contains("currentColor"));
            assert!(!markup.contains("data:image"));
        }
        assert!(svg("unknown").is_none());
    }

    #[test]
    fn data_uri_escapes_every_embedded_provider_mark() {
        for id in PROVIDER_IDS {
            let uri = data_uri(id).expect("bundled provider has a data URI");
            assert!(uri.starts_with("data:image/svg+xml,"));
            assert!(
                !uri.contains('<') && !uri.contains('>'),
                "{id} contains raw markup"
            );
            assert!(uri.contains("currentColor"), "{id} lost its tint");
            assert!(uri.contains("%3Csvg "), "{id} lost its svg root");
        }
        assert!(data_uri("unknown").is_none());
    }

    #[test]
    fn agent_lookup_prefers_exact_id_and_falls_back_only_on_exact_name() {
        assert_eq!(
            for_agent(Some("codex"), "[CC]"),
            svg("codex"),
            "stable id wins"
        );
        assert_eq!(for_agent(None, "[CC]"), svg("claude"));
        assert_eq!(for_agent(None, "Command Code"), svg("commandcode"));
        assert_eq!(for_agent(None, "[DSH]"), svg("dsh"));
        assert_eq!(for_agent(Some("future-cli"), "Pi"), svg("pi"));
        assert!(for_agent(Some("piper"), "Piper Agent").is_none());
        assert!(for_agent(None, "OpenCode Custom Wrapper").is_none());
        assert!(for_agent(None, "fx-replay").is_none());
    }
}
