//! Pairing QR codes: the desktop displays the invitation link the phone's camera app opens directly.
//! The encoder includes the four-module quiet zone.
use qrcode::{EcLevel, QrCode, render::svg as qr_svg};

pub(crate) fn markup(link: &str) -> Option<String> {
    peno_link::Invite::parse(link).ok()?;
    let code = QrCode::with_error_correction_level(link.as_bytes(), EcLevel::M).ok()?;
    let rendered = code
        .render::<qr_svg::Color>()
        .min_dimensions(256, 256)
        .build();
    let start = rendered.find("<svg")?;
    Some(rendered[start..].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invitation() -> String {
        peno_link::Invite {
            host: "host_01".into(),
            key: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8".into(),
            pairing: "pair_01".into(),
            code: "cde0123456789abcdef0123456789ab".into(),
            secret: "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8".into(),
            relay: Some("wss://relay.peno.app/v2/ws".into()),
            direct: Vec::new(),
        }
        .to_url()
        .unwrap()
    }

    #[test]
    fn renders_qr_svg_for_a_valid_pairing_link() {
        let rendered = markup(&invitation()).unwrap();
        assert!(rendered.starts_with("<svg"));
        assert!(rendered.contains("shape-rendering"));
        assert!(markup("not-a-link").is_none());
    }
}
