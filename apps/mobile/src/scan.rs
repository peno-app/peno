//! Live camera and photo-library QR scanning for Link v2 desktop invitations.
use crate::ui::{self, icon, icon_control};
#[cfg(test)]
use crate::ui::{ActionStyle, action_button};
use crate::{BRAND_ORANGE, FOG, HERO_DARK, IVORY, VIEWER, i18n, tr};
#[cfg(test)]
use nsh_base::{dialog, nav_page, nav_stack};
#[cfg(test)]
use nsh_core::LiveRegion;
use nsh_core::animation::Easing;
use nsh_core::element::{ImageSrc, svg};
#[cfg(test)]
use nsh_core::mobile::app_settings_available;
use nsh_core::mobile::open_app_settings;
use nsh_core::picker::{PickRequest, PickedStatus};
use nsh_core::prelude::*;
use nsh_scanner::{
    BarcodeFormat, CameraFacing, DENIED, Decoder, DecoderOptions, Effort, LumaImage, Region,
    ScannerViewEvent, UNAVAILABLE, scan_area, scanner_view,
};
#[cfg(test)]
use std::time::Duration;

const SWEEP_MS: f32 = 2400.;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum ScanStatus {
    Starting,
    Ready,
    Denied,
    Unavailable,
    Failed,
}

/// Never act on an unvalidated QR string.
pub(crate) fn classify_invite(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if peno_link::Invite::parse(trimmed).is_ok() {
        Ok(trimmed.to_owned())
    } else if trimmed.starts_with("peno://") {
        Err("invalid_invite")
    } else {
        Err("not_peno")
    }
}

/// Prefer a valid invitation when multiple codes are in view.
fn first_invitation<'a>(
    codes: impl Iterator<Item = &'a [u8]>,
) -> Option<Result<String, &'static str>> {
    let mut rejected = None;
    for raw in codes {
        let result = classify_invite(std::str::from_utf8(raw).unwrap_or_default());
        if result.is_ok() {
            return Some(result);
        }
        rejected.get_or_insert(result);
    }
    rejected
}

/// Runs off the UI thread. Limit decode cost but keep the QR modules crisp.
fn decode_image_invite(data: &[u8]) -> Option<Result<String, &'static str>> {
    let image = image::load_from_memory(data).ok()?.to_luma8();
    let (w, h) = image.dimensions();
    let luma = if w.max(h) > 1600 {
        let scale = w.max(h) as f32 / 1600.;
        image::imageops::resize(
            &image,
            ((w as f32 / scale) as u32).max(1),
            ((h as f32 / scale) as u32).max(1),
            image::imageops::FilterType::Triangle,
        )
    } else {
        image
    };
    let img = LumaImage::new(luma.as_raw(), luma.width(), luma.height()).ok()?;
    let options = DecoderOptions::default()
        .with_formats([BarcodeFormat::QrCode])
        .with_effort(Effort::Thorough)
        .with_region(Region::WHOLE);
    let codes = Decoder::new(options).decode(&img);
    first_invitation(codes.iter().map(|code| code.bytes.as_ref()))
}

#[derive(Clone, Copy)]
pub(crate) struct ScanSheet {
    pub open: Signal<bool>,
    pub target: Signal<ScanTarget>,
    status: Signal<ScanStatus>,
    torch: Signal<bool>,
    has_torch: Signal<bool>,
    picking: Signal<bool>,
    // Store the failure kind, never scanned content or a stale translation.
    notice: Signal<Option<&'static str>>,
    can_open_settings: Signal<bool>,
    on_invite: Stored<Box<dyn Fn(String, ScanTarget)>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScanTarget {
    Main,
    AddDesktop,
}

impl ScanSheet {
    pub(crate) fn new(on_invite: impl Fn(String, ScanTarget) + 'static) -> Self {
        Self {
            open: signal(false),
            target: signal(ScanTarget::Main),
            status: signal(ScanStatus::Starting),
            torch: signal(false),
            has_torch: signal(false),
            picking: signal(false),
            notice: signal(None),
            can_open_settings: signal(false),
            on_invite: stored(Box::new(on_invite) as Box<dyn Fn(String, ScanTarget)>),
        }
    }

    pub(crate) fn launch(self, target: ScanTarget) {
        dismiss_keyboard();
        self.target.set(target);
        self.status.set(ScanStatus::Starting);
        self.has_torch.set(false);
        self.can_open_settings.set(false);
        self.open.set(true);
    }

    pub(crate) fn close(self) {
        self.open.set(false);
        self.torch.set(false);
        self.picking.set(false);
        self.notice.set(None);
    }

    fn handle(self, result: Result<String, &'static str>) {
        if !self.open.get_untracked() || self.picking.get_untracked() {
            return;
        }
        match result {
            Ok(url) => {
                let target = self.target.get_untracked();
                self.close();
                self.on_invite.with(|cb| cb(url, target));
            }
            Err(kind) => {
                // A bad photo must not change the permission state of the live camera.
                if self.notice.get_untracked() != Some(kind) {
                    self.notice.set(Some(kind));
                    announce_for_accessibility(i18n::scan_message(kind));
                }
            }
        }
    }

    pub(crate) fn pick_from_photos(self) {
        if self.picking.get_untracked() {
            return;
        }
        self.picking.set(true);
        self.notice.set(None);
        // Keep the live scanner paused through the decode, not just through the system picker.
        spawn(async move {
            let mut request = PickRequest::new(false, 1);
            request.max_dimension = Some(DevicePixels(1800));
            request.quality = Some(Percentage(0.95));
            let files = pick_images(request).await;
            let Some(file) = files.into_iter().next() else {
                self.picking.set(false);
                return;
            };
            let result = if file.status == PickedStatus::Read && !file.data.is_empty() {
                let bytes = file.data.bytes().to_vec();
                blocking(move || decode_image_invite(&bytes))
                    .await
                    .unwrap_or_default()
            } else {
                None
            };
            self.picking.set(false);
            self.handle(result.unwrap_or(Err("no_qr")));
        });
    }

    #[cfg(test)]
    pub(crate) fn sheet(self) -> impl IntoElement {
        when(self.open, move || {
            effect(move || {
                if self.notice.get().is_some() {
                    set_timeout(Duration::from_secs(3), move || self.notice.set(None));
                }
            });
            effect(move || {
                if self.status.get() == ScanStatus::Denied {
                    spawn(async move {
                        self.can_open_settings.set(app_settings_available().await);
                    });
                }
            });
            dialog()
                .test_id("scan-sheet")
                .presentation(ModalPresentation::FullScreen)
                .animation(if reduce_motion() {
                    ModalAnimation::None
                } else {
                    ModalAnimation::Slide
                })
                .label(tr("Scan pairing QR code", "扫描配对二维码"))
                .status_bar(nsh_core::StatusBarStyle::Light)
                .close_on_swipe(true)
                .close_on_escape(true)
                .on_cancel(move || self.close())
                .flex_1()
                .w_full()
                .bg(VIEWER)
                .child(
                    nav_stack().flex_1().w_full().child(
                        nav_page()
                            .title(tr("Scan pairing QR code", "扫描配对二维码"))
                            .status_bar(nsh_core::StatusBarStyle::Light)
                            .header_back_visible(false)
                            .header_shadow_visible(false)
                            .header_style_with(|s| s.bg(VIEWER).text_color(IVORY).tint_color(IVORY))
                            .header_left_system_item(nsh_core::HeaderSystemItem::Close)
                            .header_left(
                                icon_control("scan-cancel")
                                    .accessibility_label(tr("Close scanner", "关闭扫码"))
                                    .active(|s| s.bg(HERO_DARK))
                                    .on_press(move || self.close())
                                    .child(icon(ui::ICON_CLOSE, 24., IVORY)),
                            )
                            .child(
                                scroll()
                                    .test_id("scan-scroll")
                                    .flex_1()
                                    .w_full()
                                    .bg(VIEWER)
                                    .child(
                                        view()
                                            .w_full()
                                            .max_w(px(520.))
                                            .self_center()
                                            .pt_5()
                                            .pb_safe_area()
                                            .gap_9()
                                            .style_when(
                                                move || {
                                                    self.show_settings()
                                                        && safe_area().bottom > px(20.)
                                                },
                                                |s| s.gap_6(),
                                            )
                                            .style_when(compact, |s| s.pt_2().gap_4())
                                            .child(self.viewport())
                                            .child(self.guidance()),
                                    ),
                            ),
                    ),
                )
        })
    }

    pub(crate) fn viewport(self) -> impl IntoElement {
        let available =
            move || matches!(self.status.get(), ScanStatus::Starting | ScanStatus::Ready);
        let shade = move || {
            if available() {
                VIEWER.opacity(0.56)
            } else {
                VIEWER
            }
        };
        let mask = move || {
            view()
                .flex_1()
                .bg(shade)
                .pointer_events(PointerEvents::None)
                .accessibility_elements_hidden(true)
        };
        view()
            .test_id("scan-viewport")
            .w_full()
            .h(viewport_height)
            .bg(VIEWER)
            .overflow_hidden()
            .child(
                scanner_view()
                    .test_id("scan-camera")
                    .w_full()
                    .h_full()
                    .active(self.open)
                    .paused(self.picking)
                    .formats(vec![BarcodeFormat::QrCode])
                    .torch(self.torch)
                    .facing(CameraFacing::Back)
                    .tap_to_focus(true)
                    .accessibility_label(Some(SharedString::from(tr(
                        "Camera viewfinder",
                        "相机取景器",
                    ))))
                    .on_ready(move |event: &ScannerViewEvent| {
                        if let ScannerViewEvent::Ready { torch, .. } = event {
                            self.has_torch.set(*torch);
                            self.status.set(ScanStatus::Ready);
                        }
                    })
                    .on_scan(move |event: &ScannerViewEvent| {
                        if let ScannerViewEvent::Scan { codes, .. } = event
                            && let Some(result) =
                                first_invitation(codes.iter().map(|code| code.bytes.as_ref()))
                        {
                            self.handle(result);
                        }
                    })
                    .on_error(move |event: &ScannerViewEvent| {
                        if let ScannerViewEvent::Error { code, .. } = event {
                            self.notice.set(None);
                            self.torch.set(false);
                            self.has_torch.set(false);
                            self.status.set(match code.as_str() {
                                DENIED => ScanStatus::Denied,
                                UNAVAILABLE => ScanStatus::Unavailable,
                                _ => ScanStatus::Failed,
                            });
                        }
                    })
                    .child(
                        view()
                            .w_full()
                            .h_full()
                            // Keep the visible sweep centered on the measured decoding region.
                            .bg(move || {
                                if available() {
                                    AdaptiveColor::TRANSPARENT
                                } else {
                                    VIEWER
                                }
                            })
                            .pointer_events(PointerEvents::BoxNone)
                            .child(mask())
                            .child(
                                view()
                                    .w_full()
                                    .flex_row()
                                    .pointer_events(PointerEvents::BoxNone)
                                    .child(mask())
                                    .child(
                                        scan_area()
                                            .w(frame_size)
                                            .h(frame_size)
                                            .flex_none()
                                            .child(self.brackets(available, shade)),
                                    )
                                    .child(mask()),
                            )
                            .child(mask())
                            .child(when(
                                move || self.has_torch.get() && !self.picking.get(),
                                move || self.torch_control(),
                            )),
                    ),
            )
    }

    fn brackets(
        self,
        available: impl Fn() -> bool + Copy + 'static,
        shade: impl Fn() -> AdaptiveColor + 'static,
    ) -> impl IntoElement {
        view()
            .w_full()
            .h_full()
            .pointer_events(PointerEvents::None)
            .accessibility_elements_hidden(true)
            .items_center()
            .justify_center()
            .child(
                svg(move || ImageSrc::svg_markup(&frame_svg(color(shade()))))
                    .absolute()
                    .inset_0()
                    .w_full()
                    .h_full()
                    .text_color(BRAND_ORANGE),
            )
            .child(
                when(available, move || self.scan_line())
                    .otherwise(|| icon(ui::ICON_CAMERA, 56., FOG)),
            )
    }

    fn scan_line(self) -> impl IntoElement {
        let line = motion();
        effect(move || {
            line.stop();
            if !reduce_motion()
                && self.status.get() == ScanStatus::Ready
                && self.notice.get().is_none()
                && !self.picking.get()
            {
                let travel = frame_size().0 / 2. - 12.;
                line.play(
                    MotionSpec::new(
                        KeyframeTiming::new(SWEEP_MS)
                            .easing(Easing::EaseInOut)
                            .infinite()
                            .direction(PlaybackDirection::Alternate),
                    )
                    .values(MotionChannel::TranslateY, [-travel, travel]),
                );
            } else {
                line.reset();
            }
        });
        view()
            .test_id("scan-line")
            .w(relative(0.9))
            .h(px(2.5))
            .rounded_full()
            .bg(BRAND_ORANGE)
            .bind_motion(&line)
    }

    fn torch_control(self) -> impl IntoElement {
        icon_control("scan-torch")
            .absolute()
            .right(px(16.))
            .bottom(px(12.))
            .accessibility_label(move || {
                Some(SharedString::from(if self.torch.get() {
                    tr("Turn flashlight off", "关闭手电筒")
                } else {
                    tr("Turn flashlight on", "打开手电筒")
                }))
            })
            .bg(move || {
                if self.torch.get() {
                    BRAND_ORANGE
                } else {
                    HERO_DARK
                }
            })
            .active(|s| s.opacity(0.75))
            .focus_visible(|s| s.outline(px(2.)).outline_color(IVORY))
            .selected(self.torch)
            .accessibility_state(move || AccessibilityState {
                pressed: Some(if self.torch.get() {
                    nsh_core::Checked::True
                } else {
                    nsh_core::Checked::False
                }),
                ..AccessibilityState::default()
            })
            .on_press(move || self.torch.update(|on| *on = !*on))
            .child(icon(ui::ICON_FLASH, 22., move || {
                if self.torch.get() { HERO_DARK } else { IVORY }
            }))
    }

    pub(crate) fn status(&self) -> ScanStatus {
        self.status.get()
    }

    pub(crate) fn notice(&self) -> Option<&'static str> {
        self.notice.get()
    }

    pub(crate) fn picking(&self) -> bool {
        self.picking.get()
    }

    pub(crate) fn can_open_settings(&self) -> bool {
        self.can_open_settings.get()
    }

    pub(crate) fn open_settings(self) {
        spawn(async {
            let _ = open_app_settings().await;
        });
    }

    pub(crate) fn show_settings(self) -> bool {
        self.status.get() == ScanStatus::Denied && self.can_open_settings.get()
    }

    #[cfg(test)]
    fn guidance(self) -> impl IntoElement {
        let settings = move || self.show_settings();
        view()
            .w_full()
            .pl_safe_area_plus(px(22.))
            .pr_safe_area_plus(px(22.))
            .gap_6()
            .style_when(compact, |s| s.gap_3())
            .child(
                view()
                    .gap_3()
                    .role(AccessibilityRole::Status)
                    .accessibility_live_region(|| LiveRegion::Polite)
                    .child(
                        text(move || match self.status.get() {
                            _ if self.notice.get() == Some("no_qr") => {
                                tr("No QR code found", "未找到二维码")
                            }
                            _ if self.notice.get().is_some() => {
                                tr("Not a valid pairing code", "不是有效的配对码")
                            }
                            ScanStatus::Denied => tr("Camera access is off", "相机权限未开启"),
                            ScanStatus::Unavailable => tr("Camera unavailable", "当前无法使用相机"),
                            ScanStatus::Failed => tr("Camera couldn’t start", "相机暂时无法启动"),
                            _ => tr("Point at the desktop code", "对准电脑上的二维码"),
                        })
                        .text_xl()
                        .text_center()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(IVORY),
                    )
                    .child(
                        text(move || match (self.notice.get(), self.status.get()) {
                            (Some(kind), _) => i18n::scan_message(kind),
                            (_, ScanStatus::Denied) => i18n::scan_camera_denied(),
                            (_, ScanStatus::Unavailable) => tr(
                                "Choose a screenshot of the desktop pairing code from Photos.",
                                "请从相册选择电脑端配对二维码的截图。",
                            ),
                            (_, ScanStatus::Failed) => tr(
                                "Reopen the scanner or choose a QR screenshot from Photos.",
                                "请重新打开扫码页，或从相册选择二维码截图。",
                            ),
                            _ => i18n::scan_instructions(),
                        })
                        .test_id("scan-hint")
                        .text_base()
                        .line_height(px(23.))
                        .text_center()
                        .text_color(FOG),
                    ),
            )
            .child(
                view()
                    .gap_1()
                    .child(when(settings, move || {
                        action_button(
                            "scan-open-settings",
                            i18n::open_system_settings,
                            Some(ui::ICON_SETTINGS),
                            || ActionStyle::Inverse,
                        )
                        .on_press(|| {
                            spawn(async {
                                let _ = open_app_settings().await;
                            });
                        })
                    }))
                    .child(
                        action_button(
                            "scan-photos",
                            move || {
                                if self.picking.get() {
                                    tr("Reading image…", "正在识别图片…")
                                } else {
                                    i18n::scan_photos()
                                }
                            },
                            Some(ui::ICON_IMAGE_PICK),
                            move || {
                                if settings() {
                                    ActionStyle::InverseGhost
                                } else {
                                    ActionStyle::Inverse
                                }
                            },
                        )
                        .disabled(self.picking)
                        .busy(self.picking)
                        .on_press(move || self.pick_from_photos()),
                    ),
            )
    }
}

// Extend the surrounding shade to the center of each stroke without cropping the decoder's square.
fn frame_svg(shade: Hsla) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 270 270">
            <g id="corner">
                <path d="M0 0H17V2.5Q2.5 2.5 2.5 17H0Z" fill="{shade}"/>
                <path d="M40 2.5H17Q2.5 2.5 2.5 17V40" fill="none" stroke="currentColor" stroke-width="5" stroke-linecap="round"/>
            </g>
            <use href="#corner" transform="rotate(90 135 135)"/>
            <use href="#corner" transform="rotate(180 135 135)"/>
            <use href="#corner" transform="rotate(270 135 135)"/>
        </svg>"##,
        shade = shade.to_hex(),
    )
}

pub(crate) fn compact() -> bool {
    window().height < px(740.) || font_scale() > 1.3
}
fn viewport_height() -> Points {
    px((window().height.0 * if compact() { 0.42 } else { 0.525 }).clamp(212., 480.))
}
fn frame_size() -> Points {
    px((window().width.0 * 0.70)
        .min(270.)
        .min(viewport_height().0 - 120.))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_base::button;
    use nsh_core::image::ImageData;
    use qrcode::{EcLevel, QrCode};
    use std::sync::{Arc, Mutex};

    #[test]
    fn scan_frame_shades_all_four_corners_but_leaves_the_center_clear() {
        let shade = VIEWER.opacity(0.56).light;
        let markup = frame_svg(shade);
        for size in [92, 270] {
            let frame = nsh_core::svg::rasterize(markup.as_bytes(), size).unwrap();
            let alpha = |x, y| frame.pixels[((y * size + x) * 4 + 3) as usize];
            for edge in [0, size - 1] {
                for other in [0, size - 1] {
                    assert_eq!(alpha(edge, other), (shade.a * 255.).round() as u8);
                }
            }
            assert_eq!(alpha(size / 2, size / 2), 0);
        }
    }

    #[test]
    fn scan_sheet_labels_meet_45_contrast_on_their_own_backgrounds() {
        let luminance = |color: nsh_core::Color| {
            let lum = |c: u32| {
                let ch = (c & 255) as f64 / 255.0;
                if ch <= 0.04045 {
                    ch / 12.92
                } else {
                    ((ch + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * lum(color.0 >> 24) + 0.7152 * lum(color.0 >> 16) + 0.0722 * lum(color.0 >> 8)
        };
        for (fg, bg) in [(IVORY, VIEWER), (FOG, VIEWER), (IVORY, HERO_DARK)] {
            for (a, b) in [(fg.light, bg.light), (fg.dark, bg.dark)] {
                assert!((luminance(a.into()) + 0.05) / (luminance(b.into()) + 0.05) >= 4.5);
            }
        }
        let mut cfg =
            nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<ScanOnlyHarness>());
        cfg.environment.reduce_motion = true;
        cfg.viewport = Size::new(px(390.), px(844.));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("id:scan-photos").unwrap();
        assert!(
            !app.screen()
                .layout("id:scan-photos")
                .unwrap()
                .unwrap()
                .clipped
        );
        let camera = app
            .screen()
            .layout("id:scan-viewport")
            .unwrap()
            .unwrap()
            .bounds;
        let line = app.screen().layout("id:scan-line").unwrap().unwrap().bounds;
        assert!((camera.center().y.0 - line.center().y.0).abs() <= 1.);
        assert_eq!(camera.size.width, px(390.));
    }

    #[component]
    fn ScanOnlyHarness() -> impl IntoElement {
        let sheet = ScanSheet::new(|_, _| {});
        sheet.launch(ScanTarget::Main);
        sheet.sheet()
    }

    fn sample_url() -> String {
        peno_link::Invite {
            host: "host_01".into(),
            key: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8".into(),
            pairing: "pair_01".into(),
            code: "cde0123456789abcdef0123456789ab".into(),
            secret: "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8".into(),
            relay: Some("wss://relay.example/v2/ws".into()),
            direct: Vec::new(),
        }
        .to_url()
        .unwrap()
    }

    fn qr_png(text: &str) -> Vec<u8> {
        let code = QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M).unwrap();
        let width = code.width();
        let modules = code.into_colors();
        let quiet = 4;
        let scale = 8u32;
        let px = (width as u32 + quiet * 2) * scale;
        let mut img = image::GrayImage::from_pixel(px, px, image::Luma([255]));
        for y in 0..width {
            for x in 0..width {
                if modules[y * width + x] == qrcode::Color::Dark {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            let px_x = ((x as u32 + quiet) * scale) + dx;
                            let px_y = ((y as u32 + quiet) * scale) + dy;
                            img.put_pixel(px_x, px_y, image::Luma([0]));
                        }
                    }
                }
            }
        }
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageLuma8(img)
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn photo_decoder_reads_generated_qr_and_classifies_it() {
        let url = sample_url();
        let png = qr_png(&url);
        assert_eq!(decode_image_invite(&png), Some(Ok(url.clone())));
        let wrong = qr_png("https://example.com/not-peno");
        assert_eq!(decode_image_invite(&wrong), Some(Err("not_peno")));
        let broken = qr_png("peno://pair?v=2&host=broken");
        assert_eq!(decode_image_invite(&broken), Some(Err("invalid_invite")));
    }

    static TEST_SINK: std::sync::OnceLock<Arc<Mutex<Vec<String>>>> = std::sync::OnceLock::new();

    #[component]
    fn ModalHarness() -> impl IntoElement {
        let sink = TEST_SINK.get().unwrap().clone();
        let sheet = ScanSheet::new(move |url, _| {
            sink.lock().unwrap().push(url);
        });
        view().flex_1().child(
            nav_stack().flex_1().child(
                nav_page()
                    .title("Root")
                    .child(
                        button()
                            .test_id("launch-scan")
                            .child(text("Open scanner"))
                            .on_press(move || sheet.launch(ScanTarget::Main)),
                    )
                    .child(sheet.sheet()),
            ),
        )
    }

    #[test]
    fn scanner_sheet_delivers_scanned_invites_via_fake_camera() -> Result<(), String> {
        let got: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let _ = TEST_SINK.set(got.clone());
        *got.lock().unwrap() = Vec::new();
        let mut config =
            nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<ModalHarness>());
        config.environment.os = nsh_core::platform::Os::Ios;
        config.environment.reduce_motion = true;
        config.viewport = Size::new(px(390.), px(844.));
        config.ui_sets = vec![nsh_scanner::registry()];
        let mut app = nsh_testing::Headless::start(config).map_err(|e| e.to_string())?;
        app.wait_for("Open scanner")?;
        let clear_view = |app: &mut nsh_testing::Headless| {
            app.call_fake("nsh-scanner/camera", "show", &[serde_json::json!([])])
                .unwrap();
        };
        let open_scan = |app: &mut nsh_testing::Headless| -> Result<(), String> {
            clear_view(app);
            app.press("id:launch-scan")?;
            app.wait_for_within("id:scan-photos", Duration::from_secs(5))?;
            Ok(())
        };
        let close_scan = |app: &mut nsh_testing::Headless| -> Result<(), String> {
            app.wait_for_gone("id:scan-photos", Duration::from_secs(5))?;
            Ok(())
        };
        open_scan(&mut app)?;
        assert!(app.shows("Point at the desktop code"));
        app.wait_for("id:scan-torch")?;
        app.press("id:scan-torch")?;
        app.wait_for("role:button[Turn flashlight off]")?;
        let url = sample_url();
        app.call_fake(
            "nsh-scanner/camera",
            "show",
            &[serde_json::json!([{ "rawValue": url }])],
        )?;
        close_scan(&mut app)?;
        assert_eq!(&*got.lock().unwrap(), &[url]);
        open_scan(&mut app)?;
        app.call_fake(
            "nsh-scanner/camera",
            "show",
            &[serde_json::json!([{ "rawValue": "https://example.com" }])],
        )?;
        app.wait_for("Not a valid pairing code")?;
        app.wait_for("Scan a new pairing QR code from Remote connection in Peno’s sidebar.")?;
        assert_eq!(got.lock().unwrap().len(), 1);
        clear_view(&mut app);
        let png = qr_png(&sample_url());
        app.on_pick(move |_| {
            vec![nsh_core::picker::PickedFile::new(
                "qr.png",
                "image/png",
                ImageData::new(png.clone()),
            )]
        });
        app.press("id:scan-photos")?;
        close_scan(&mut app)?;
        {
            let items = got.lock().unwrap();
            assert_eq!(items.len(), 2);
            assert_eq!(items[1], sample_url());
        }
        open_scan(&mut app)?;
        app.wait_for("id:scan-torch")?;
        app.call_fake("nsh-scanner/camera", "fail", &[serde_json::json!(DENIED)])?;
        app.wait_for("Camera access is off")?;
        assert!(!app.screen().matches("id:scan-line")?);
        assert!(!app.screen().matches("id:scan-torch")?);
        assert!(app.screen().enabled("id:scan-photos")?);
        app.press("id:scan-cancel")?;
        close_scan(&mut app)?;
        Ok(())
    }
}
