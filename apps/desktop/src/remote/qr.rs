//! Pairing QR codes: the desktop displays the invitation link the phone's camera app opens directly.
use crate::i18n::tr;
use nsh_core::element::{ImageSrc, svg};
use nsh_core::prelude::*;
use qrcode::{EcLevel, QrCode, render::svg as qr_svg};

fn markup(link: &str) -> Option<String> {
    peno_link::Invite::parse(link).ok()?;
    let code = QrCode::with_error_correction_level(link.as_bytes(), EcLevel::M).ok()?;
    let rendered = code
        .render::<qr_svg::Color>()
        .min_dimensions(256, 256)
        .build();
    let start = rendered.find("<svg")?;
    Some(rendered[start..].to_owned())
}

pub(super) fn panel(invitation: &str, test_id: &'static str) -> impl IntoElement + use<> {
    // The QR encoder includes the four-module quiet zone. Keep the entire SVG
    // on white in either appearance and never render a sweep across its data.
    let code = markup(invitation);
    view()
        .test_id(test_id)
        .flex_none()
        .size(px(184.0))
        .rounded_lg()
        .overflow_hidden()
        .items_center()
        .justify_center()
        .bg(super::palette::WHITE)
        .child(match code {
            Some(markup) => svg(ImageSrc::svg_markup(&markup))
                .w_full()
                .h_full()
                .label(move || tr("Pairing QR code", "配对二维码"))
                .into_element(),
            None => text(move || {
                tr(
                    "QR unavailable. Copy the pairing code instead.",
                    "无法生成二维码，请复制配对码。",
                )
            })
            .px_3()
            .text_center()
            .text_sm()
            .text_color(super::palette::rail_bg)
            .into_element(),
        })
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
