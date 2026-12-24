//! Pairing QR codes: the desktop displays a link the phone's camera app opens directly.
use nsh_base::theme;
use nsh_core::element::{ImageSrc, svg};
use nsh_core::prelude::*;
use peno_relay_probe::pair_link;
use qrcode::{EcLevel, QrCode, render::svg as qr_svg};

use super::super::tr;

fn markup(link: &str) -> Option<String> {
    let code = QrCode::with_error_correction_level(link.as_bytes(), EcLevel::M).ok()?;
    let rendered = code
        .render::<qr_svg::Color>()
        .min_dimensions(256, 256)
        .build();
    let start = rendered.find("<svg")?;
    Some(rendered[start..].to_owned())
}

pub(super) fn panel(
    relay: &str,
    ticket: &str,
    test_id: &'static str,
    hint_en: &'static str,
    hint_zh: &'static str,
) -> impl IntoElement + use<> {
    let markup = pair_link(relay, ticket).and_then(|link| markup(&link));
    let has_qr = markup.is_some();
    view()
        .test_id(test_id)
        .flex_row()
        .items_center()
        .gap(px(16.0))
        .child(when(
            move || has_qr,
            move || {
                let markup = markup.clone().unwrap_or_default();
                view()
                    .p(px(10.0))
                    .rounded(px(14.0))
                    .bg(AdaptiveColor::rgb(0xffffff, 0xffffff))
                    .child(
                        svg(ImageSrc::svg_markup(&markup))
                            .flex_none()
                            .w(px(224.0))
                            .h(px(224.0)),
                    )
            },
        ))
        .child(
            text(move || tr(hint_en, hint_zh))
                .text_size(px(13.0))
                .line_height(px(19.0))
                .text_color(move || theme().muted_foreground),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticket() -> String {
        format!(
            "chat1:host_01:{}:abc.def:{}",
            "A".repeat(43),
            "A".repeat(43)
        )
    }

    #[test]
    fn renders_qr_svg_for_a_valid_pairing_link() {
        let link = pair_link("wss://agent-relay.isaced.com/v1/ws", &ticket()).unwrap();
        let markup = markup(&link).unwrap();
        assert!(markup.starts_with("<svg"));
        assert!(markup.contains("shape-rendering"));
        assert!(pair_link("not-a-relay", &ticket()).is_none());
    }
}
