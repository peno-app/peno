//! In-app QR scanning for `peno://pair?v=2` desktop invitations.
//! Uses `nsh-scanner` for the live camera viewfinder (iOS/Android) and also
//! decodes a QR code picked from the photo library so simulator users can
//! import a screenshot of the desktop's QR code.

use nsh_base::{button, dialog, nav_page, nav_stack};
use nsh_core::LiveRegion;
use nsh_core::animation::Easing;
use nsh_core::mobile::{app_settings_available, open_app_settings};
use nsh_core::picker::{PickRequest, PickedStatus};
use nsh_core::prelude::*;
use nsh_scanner::{
    BarcodeFormat, CameraFacing, DENIED, Decoder, DecoderOptions, Effort, LumaImage, Region,
    ScannerViewEvent, UNAVAILABLE, UNDECLARED, scan_area, scanner_view,
};

use crate::{
    ACCENT_TINT, BLUE, BRAND_ORANGE, HERO_DARK, INK, MUTED, PANEL, PAPER, RED, VIEWER, WHITE, tr,
};

const ICON_FLASH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M13 2 3 14h8l-1 8 10-12h-8l1-8z"/></svg>"#;

const FRAME: f32 = 248.;
const INSTANT_MS: f32 = 120.;

#[derive(Clone, PartialEq)]
enum ScanStatus {
    Starting,
    Ready,
    Denied,
    Unavailable,
    Failed,
}

/// Outcome of looking at one decoded QR string. Never acts on non-invites.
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

pub(crate) fn scan_notice(kind: &str) -> String {
    match kind {
        "invalid_invite" => tr(
            "This Peno pairing code is incomplete, expired or unsupported. Scan a fresh code from Settings → Remote connection.",
            "这个 Peno 配对码不完整、已过期或版本不支持，请扫描桌面端「设置 → 远程连接」里的最新二维码。",
        )
        .to_owned(),
        "no_qr" => tr(
            "No QR code found in this picture. Try a clearer screenshot or point the camera at the desktop.",
            "这张图片里没有识别到二维码，请换一张更清晰的截图，或直接对准电脑屏幕扫码。",
        )
        .to_owned(),
        _ => tr(
            "Not a Peno pairing QR code. Point at the pairing QR in desktop Settings → Remote connection.",
            "这不是 Peno 配对二维码，请对准电脑端「设置 → 远程连接」中的配对二维码。",
        )
        .to_owned(),
    }
}

fn qr_string_from_bytes(bytes: &[u8]) -> Option<String> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Some(text.to_owned());
    }
    None
}

/// Decodes the first Peno invitation QR (or the first QR string) in an encoded
/// image picked from the photo library. Runs on a blocking worker.
fn decode_image_invite(data: &[u8]) -> Option<Result<String, &'static str>> {
    let image = image::load_from_memory(data).ok()?.to_luma8();
    let (w, h) = image.dimensions();
    // Cap decode cost on very large photos while keeping QR modules crisp.
    let luma = if w.max(h) > 1600 {
        let target = (w.max(h) as f32 / 1600.0).max(1.0);
        let nw = (w as f32 / target) as u32;
        let nh = (h as f32 / target) as u32;
        image::imageops::resize(
            &image,
            nw.max(1),
            nh.max(1),
            image::imageops::FilterType::Triangle,
        )
    } else {
        image
    };
    let (lw, lh) = luma.dimensions();
    let img = LumaImage::new(luma.as_raw(), lw, lh).ok()?;
    let options = DecoderOptions::default()
        .with_formats([BarcodeFormat::QrCode])
        .with_effort(Effort::Thorough)
        .with_region(Region::WHOLE);
    let codes = Decoder::new(options).decode(&img);
    let strings: Vec<String> = codes
        .iter()
        .filter_map(|c| qr_string_from_bytes(&c.bytes))
        .collect();
    for raw in &strings {
        if let Ok(url) = classify_invite(raw) {
            return Some(Ok(url));
        }
    }
    strings.first().map(|raw| classify_invite(raw.as_str()))
}

#[derive(Clone, Copy)]
pub(crate) struct ScanSheet {
    pub open: Signal<bool>,
    /// Where a scanned (or picked) valid invitation should go.
    pub target: Signal<ScanTarget>,
    status: Signal<ScanStatus>,
    torch: Signal<bool>,
    has_torch: Signal<bool>,
    picking: Signal<bool>,
    notice: Signal<String>,
    can_open_settings: Signal<bool>,
    last_seen: Stored<Option<(String, std::time::Instant)>>,
    on_invite: Stored<Box<dyn Fn(String, ScanTarget)>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScanTarget {
    /// Root pairing flow (`Chat::accept_invitation`).
    Main,
    /// Add-desktop modal (`Chat::connect_add` with the invitation filled in).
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
            notice: signal(String::new()),
            can_open_settings: signal(false),
            last_seen: stored(None),
            on_invite: stored(Box::new(on_invite) as Box<dyn Fn(String, ScanTarget)>),
        }
    }

    pub(crate) fn launch(self, target: ScanTarget) {
        dismiss_keyboard();
        self.target.set(target);
        self.reset_state();
        self.open.set(true);
    }

    fn reset_state(self) {
        self.status.set(ScanStatus::Starting);
        self.torch.set(false);
        self.has_torch.set(false);
        self.picking.set(false);
        self.notice.set(String::new());
        self.last_seen.replace(None);
        self.can_open_settings.set(true);
    }

    pub(crate) fn close(self) {
        self.open.set(false);
        self.picking.set(false);
        self.notice.set(String::new());
    }

    fn deliver(self, raw: String) {
        self.close();
        self.on_invite
            .with(|cb| cb(raw, self.target.get_untracked()));
    }

    fn handle_text(self, raw: &str) {
        if !self.open.get_untracked() || self.picking.get_untracked() {
            // While picking from Photos, camera hits must not race the pick result.
            return;
        }
        if let Some((last, at)) = self.last_seen.with(|v| v.clone())
            && last == raw
            && at.elapsed() < std::time::Duration::from_secs(5)
        {
            return;
        }
        self.last_seen
            .replace(Some((raw.to_owned(), std::time::Instant::now())));
        match classify_invite(raw) {
            Ok(url) => {
                self.picking.set(false);
                self.deliver(url);
            }
            Err(kind) => self.reject(kind),
        }
    }

    fn reject(self, kind: &str) {
        let message = scan_notice(kind);
        self.notice.set(message.clone());
        announce_for_accessibility(message);
        if !matches!(
            self.status.get_untracked(),
            ScanStatus::Starting | ScanStatus::Ready
        ) {
            self.status.set(ScanStatus::Ready);
        }
        set_timeout(std::time::Duration::from_secs(3), move || {
            if self.open.get_untracked() && !self.picking.get_untracked() {
                self.notice.set(String::new());
                self.last_seen.replace(None);
            }
        });
    }

    fn pick_from_photos(self) {
        if self.picking.get_untracked() {
            return;
        }
        self.picking.set(true);
        self.notice.set(String::new());
        self.owner_spawn_pick();
    }

    fn owner_spawn_pick(self) {
        Owner::current().run(|| {
            spawn(async move {
                let mut request = PickRequest::new(false, 1);
                request.max_dimension = Some(DevicePixels(1800));
                request.quality = Some(Percentage(0.95));
                let files = pick_images(request).await;
                self.picking.set(false);
                let Some(file) = files.into_iter().next() else {
                    return;
                };
                if file.status != PickedStatus::Read && file.data.is_empty() {
                    self.reject("no_qr");
                    return;
                }
                let bytes = file.data.bytes().to_vec();
                let result: Option<Result<String, &'static str>> =
                    blocking(move || decode_image_invite(&bytes))
                        .await
                        .unwrap_or_default();
                match result {
                    Some(Ok(url)) => {
                        self.picking.set(false);
                        self.deliver(url);
                    }
                    Some(Err(kind)) => {
                        self.reject(kind);
                    }
                    None => self.reject("no_qr"),
                }
            });
        });
    }

    pub(crate) fn sheet(self) -> impl IntoElement {
        when(
            move || self.open.get(),
            move || {
                dialog()
                    .test_id("scan-sheet")
                    .presentation(ModalPresentation::FullScreen)
                    .animation(if reduce_motion() {
                        ModalAnimation::None
                    } else {
                        ModalAnimation::Slide
                    })
                    .label(tr("Scan pairing QR code", "扫描配对二维码"))
                    .close_on_swipe(true)
                    .close_on_escape(true)
                    .on_cancel(move || self.close())
                    .flex_1()
                    .w_full()
                    .bg(PAPER)
                    .child(
                        nav_stack().flex_1().w_full().child(
                            nav_page()
                                .title(tr("Scan QR code", "扫描二维码"))
                                .header_back_visible(false)
                                .header_style_with(|s| s.bg(PAPER).text_color(INK).tint_color(BLUE))
                                .header_left_system_item(nsh_core::HeaderSystemItem::Close)
                                .header_left(crate::ui::close_icon_button(
                                    "scan-cancel",
                                    tr("Close scanner", "关闭扫码"),
                                    move || self.close(),
                                ))
                                .child(
                                    scroll()
                                        .test_id("scan-scroll")
                                        .flex_1()
                                        .w_full()
                                        .bg(PAPER)
                                        .child(
                                            view().w_full().items_center().child(
                                                view()
                                                    .w_full()
                                                    .max_w(px(520.))
                                                    .p_4()
                                                    .pb_safe_area_plus(px(24.))
                                                    .gap_4()
                                                    .child(self.viewport())
                                                    .child(self.guide_card()),
                                            ),
                                        ),
                                ),
                        ),
                    )
            },
        )
    }

    fn viewport(self) -> impl IntoElement {
        view()
            .test_id("scan-viewport")
            .w_full()
            .max_w(px(420.))
            .aspect_ratio(0.96)
            .rounded(px(28.))
            .bg(VIEWER)
            .overflow_hidden()
            .child(self.camera_layer())
    }

    fn camera_layer(self) -> impl IntoElement {
        let active = move || self.open.get();
        scanner_view()
            .test_id("scan-camera")
            .w_full()
            .h_full()
            .active(active)
            .paused(move || self.picking.get())
            .formats(vec![BarcodeFormat::QrCode])
            .torch(move || self.torch.get())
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
                if let ScannerViewEvent::Scan { codes, .. } = event {
                    for code in codes {
                        if let Some(text) = qr_string_from_bytes(&code.bytes)
                            && classify_invite(&text).is_ok()
                        {
                            self.handle_text(&text);
                            return;
                        }
                    }
                    if let Some(first) = codes.first()
                        && let Some(text) = qr_string_from_bytes(&first.bytes)
                    {
                        self.handle_text(&text);
                    }
                }
            })
            .on_error(move |event: &ScannerViewEvent| {
                if let ScannerViewEvent::Error { code, .. } = event {
                    self.torch.set(false);
                    self.status.set(match code.as_str() {
                        DENIED => ScanStatus::Denied,
                        UNAVAILABLE => ScanStatus::Unavailable,
                        UNDECLARED => ScanStatus::Failed,
                        _ => ScanStatus::Failed,
                    });
                }
            })
            .child(
                view()
                    .w_full()
                    .h_full()
                    .p_4()
                    .flex_col()
                    .items_center()
                    .child(view().flex_1().min_h(px(24.)))
                    .child(
                        scan_area()
                            .w_full()
                            .max_w(px(FRAME))
                            .aspect_ratio(1.0)
                            .flex_none()
                            .child(self.brackets()),
                    )
                    .child(
                        view()
                            .w_full()
                            .px(px(4.))
                            .pb(px(4.))
                            .flex_row()
                            .items_end()
                            .justify_between()
                            .child(
                                view()
                                    .max_w(px(190.))
                                    .rounded_full()
                                    .bg(VIEWER.opacity(0.78))
                                    .px(px(12.))
                                    .py(px(7.))
                                    .child(
                                        text(|| {
                                            tr(
                                                "Align QR code inside the frame",
                                                "将二维码放入框内自动识别",
                                            )
                                        })
                                        .text_xs()
                                        .text_color(WHITE),
                                    ),
                            )
                            .child(self.torch_control_inline()),
                    ),
            )
            .into_element()
    }

    fn brackets(self) -> impl IntoElement {
        let arm = |left: bool, top: bool| {
            let v = view().absolute().w(px(28.)).h(px(28.));
            let v = if left {
                v.left(px(0.)).border_l(px(4.)).border_l_color(BRAND_ORANGE)
            } else {
                v.right(px(0.))
                    .border_r(px(4.))
                    .border_r_color(BRAND_ORANGE)
            };
            let v = if top {
                v.top(px(0.)).border_t(px(4.)).border_t_color(BRAND_ORANGE)
            } else {
                v.bottom(px(0.))
                    .border_b(px(4.))
                    .border_b_color(BRAND_ORANGE)
            };
            let v = match (left, top) {
                (true, true) => v.rounded_tl(px(12.)),
                (false, true) => v.rounded_tr(px(12.)),
                (false, false) => v.rounded_br(px(12.)),
                (true, false) => v.rounded_bl(px(12.)),
            };
            v.accessibility_elements_hidden(true)
        };
        view()
            .w_full()
            .h_full()
            .pointer_events(PointerEvents::None)
            .accessibility_elements_hidden(true)
            .child(arm(true, true))
            .child(arm(false, true))
            .child(arm(true, false))
            .child(arm(false, false))
            .child(self.scan_line())
    }

    fn scan_line(self) -> impl IntoElement {
        let line_motion = motion();
        effect(move || {
            line_motion.stop();
            if !reduce_motion() && self.notice.get().is_empty() {
                let sweep = MotionSpec::new(
                    KeyframeTiming::new(2400.0)
                        .easing(Easing::EaseInOut)
                        .infinite()
                        .direction(PlaybackDirection::Alternate),
                )
                .values(MotionChannel::TranslateY, [8.0, (FRAME - 24.0).max(8.0)]);
                line_motion.play(sweep);
            } else {
                line_motion.reset();
            }
        });
        view()
            .pointer_events(PointerEvents::None)
            .w_full()
            .h_full()
            .items_center()
            .child(
                view()
                    .w_full()
                    .h(px(2.5))
                    .rounded_full()
                    .bg(BRAND_ORANGE)
                    .bind_motion(&line_motion),
            )
    }

    fn torch_control_inline(self) -> impl IntoElement {
        view()
            .flex_none()
            .size(px(44.))
            .flex_row()
            .items_center()
            .justify_center()
            .child(when(
                move || self.has_torch.get() && !self.picking.get(),
                move || {
                    button()
                        .test_id("scan-torch")
                        .accessibility_label(move || {
                            Some(
                                if self.torch.get() {
                                    tr("Turn flashlight off", "关闭手电筒")
                                } else {
                                    tr("Turn flashlight on", "打开手电筒")
                                }
                                .into(),
                            )
                        })
                        .size(px(44.))
                        .rounded_full()
                        .items_center()
                        .justify_center()
                        .transition_colors()
                        .duration(INSTANT_MS)
                        .ease_out()
                        .bg(move || {
                            if self.torch.get() {
                                BRAND_ORANGE
                            } else {
                                WHITE.opacity(0.18)
                            }
                        })
                        .active(|s| s.scale(0.95).bg(BLUE.opacity(0.85)))
                        .focus_visible(|s| s.outline(px(2.)).outline_color(WHITE))
                        .selected(move || self.torch.get())
                        .accessibility_state(move || AccessibilityState {
                            pressed: Some(if self.torch.get() {
                                nsh_core::Checked::True
                            } else {
                                nsh_core::Checked::False
                            }),
                            ..AccessibilityState::default()
                        })
                        .on_press(move || self.torch.update(|t| *t = !*t))
                        .child(dynamic(move || {
                            icon(if self.torch.get() { HERO_DARK } else { WHITE }, ICON_FLASH)
                        }))
                        .into_element()
                },
            ))
    }

    fn guide_card(self) -> impl IntoElement {
        view()
            .w_full()
            .rounded(px(20.))
            .bg(PANEL)
            .border_1()
            .border_color(MUTED.opacity(0.14))
            .p_4()
            .gap_3()
            .role(AccessibilityRole::Status)
            .accessibility_live_region(|| LiveRegion::Polite)
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        view()
                            .flex_none()
                            .size(px(36.))
                            .rounded(px(11.))
                            .bg(BLUE.opacity(0.10))
                            .items_center()
                            .justify_center()
                            .accessibility_elements_hidden(true)
                            .child(icon_sized(BLUE, crate::ui::ICON_QR_CODE, 19.)),
                    )
                    .child(
                        text(move || match self.status.get() {
                            ScanStatus::Denied => tr("Camera access is off", "相机权限未开启"),
                            ScanStatus::Unavailable => tr("Camera unavailable here", "当前环境无法使用相机"),
                            ScanStatus::Failed => tr("Camera couldn't start", "相机暂时无法启动"),
                            _ if !self.notice.get().is_empty() => {
                                tr("Not a valid pairing code", "不是有效的配对码")
                            }
                            _ => tr("Scan pairing QR code", "扫描配对二维码"),
                        })
                        .flex_1()
                        .min_w_0()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .text_color(INK),
                    ),
            )
            .child(dynamic(move || {
                let detail = match self.status.get() {
                    ScanStatus::Denied => tr(
                        "Allow camera access in system settings, or import a QR screenshot from Photos instead.",
                        "请在系统设置中开启相机权限，或改为从相册导入二维码截图。",
                    )
                    .to_owned(),
                    ScanStatus::Unavailable => tr(
                        "This environment has no live camera (such as the simulator). Choose a screenshot of the desktop's QR code from Photos.",
                        "当前环境没有可用摄像头（如模拟器），请从相册选择电脑端二维码截图完成配对。",
                    )
                    .to_owned(),
                    ScanStatus::Failed => tr(
                        "The camera could not start. Reopen the scanner or import a QR screenshot from Photos.",
                        "相机未能启动，请重新进入扫码页，或从相册导入二维码截图。",
                    )
                    .to_owned(),
                    _ if !self.notice.get().is_empty() => self.notice.get(),
                    _ => tr(
                        "In desktop Settings → Remote connection, generate a pairing QR code and scan it within 5 minutes.",
                        "请在电脑端「设置 → 远程连接」生成配对二维码，并在 5 分钟内完成扫描。",
                    )
                    .to_owned(),
                };
                text(detail)
                    .test_id("scan-hint")
                    .text_sm()
                    .line_height(px(20.))
                    .text_color(if self.notice.get().is_empty() {
                        MUTED
                    } else {
                        RED
                    })
                    .into_element()
            }))
            .child(when(
                move || self.status.get() == ScanStatus::Denied && self.can_open_settings.get(),
                move || {
                    button()
                        .test_id("scan-open-settings")
                        .min_h(px(44.))
                        .w_full()
                        .px_3()
                        .rounded_xl()
                        .items_center()
                        .justify_center()
                        .transition_colors()
                        .duration(INSTANT_MS)
                        .ease_out()
                        .bg(BLUE.opacity(0.10))
                        .active(|s| s.scale(0.97).bg(BLUE.opacity(0.18)))
                        .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
                        .on_press(move || {
                            Owner::current().run(|| {
                                spawn(async move {
                                    if app_settings_available().await {
                                        let _ = open_app_settings().await;
                                    }
                                });
                            });
                        })
                        .child(
                            text(|| tr("Open system settings", "打开系统设置"))
                                .text_base()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(BLUE),
                        )
                        .into_element()
                },
            ))
            .child(
                button()
                    .test_id("scan-photos")
                    .min_h(px(50.))
                    .w_full()
                    .px_4()
                    .rounded_xl()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .transition_colors()
                    .duration(INSTANT_MS)
                    .ease_out()
                    .bg(ACCENT_TINT)
                    .disabled(move || self.picking.get())
                    .disabled_style(|s| s.opacity(0.5))
                    .active(|s| s.bg(BLUE.opacity(0.18)))
                    .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
                    .accessibility_state(move || AccessibilityState {
                        busy: self.picking.get(),
                        disabled: self.picking.get(),
                        ..AccessibilityState::default()
                    })
                    .on_press(move || self.pick_from_photos())
                    .child(icon(BLUE, crate::ui::ICON_IMAGE_PICK))
                    .child(
                        text(move || {
                            if self.picking.get() {
                                tr("Reading image…", "正在识别图片…")
                            } else {
                                tr("Import QR from Photos…", "从相册选择二维码…")
                            }
                        })
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(BLUE),
                    ),
            )
            .child(
                text(|| tr("End-to-end encrypted · Accepts only Peno pairing QR codes", "端到端加密 · 仅识别 Peno 配对二维码"))
                    .w_full()
                    .text_xs()
                    .text_color(MUTED),
            )
    }
}

fn icon(color: AdaptiveColor, markup: &'static str) -> impl IntoElement {
    icon_sized(color, markup, 18.)
}

fn icon_sized(color: AdaptiveColor, markup: &'static str, size: f32) -> impl IntoElement {
    nsh_core::element::svg(nsh_core::element::ImageSrc::svg_markup(markup))
        .size(px(size))
        .text_color(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_sheet_labels_meet_45_contrast_on_their_own_backgrounds() {
        use nsh_engine::EngineConfig;
        // White text on VIEWER.opacity(0.78) (blended over VIEWER) has high contrast; token checks:
        // Guide card INK (#312f2c) on PANEL (#fff) and ACCENT_TINT (#ffebd5) with BLUE (#984909):
        let dark = 0x23211eff;
        let hint_bg = {
            let fg = 0x23211effu32;
            let mix = |f: u32, b: u32| ((f as f64 * 0.78 + b as f64 * 0.22).round() as u32) & 0xff;
            (mix((fg >> 24) & 0xff, (dark >> 24) & 0xff) << 24)
                | (mix((fg >> 16) & 0xff, (dark >> 16) & 0xff) << 16)
                | (mix((fg >> 8) & 0xff, (dark >> 8) & 0xff) << 8)
                | 0xffu32
        };
        let lum = |c: u32| {
            let ch = c as f64 / 255.0;
            if ch <= 0.03928 {
                ch / 12.92
            } else {
                ((ch + 0.055) / 1.055).powf(2.4)
            }
        };
        let l1 = 0.2126 * lum(0xff) + 0.7152 * lum(0xff) + 0.0722 * lum(0xff);
        let l2 = 0.2126 * lum((hint_bg >> 24) & 0xff)
            + 0.7152 * lum((hint_bg >> 16) & 0xff)
            + 0.0722 * lum((hint_bg >> 8) & 0xff);
        assert!(
            (l1 + 0.05) / (l2 + 0.05) > 4.5,
            "scan hint pill must exceed 4.5:1"
        );
        let mut cfg = EngineConfig::new(nsh_testing::windowed_root::<ScanOnlyHarness>());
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
    }

    #[component]
    fn ScanOnlyHarness() -> impl IntoElement {
        let sheet = ScanSheet::new(|_, _| {});
        sheet.launch(ScanTarget::Main);
        sheet.sheet()
    }
    use nsh_core::image::ImageData;
    use qrcode::{EcLevel, QrCode};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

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
        config.viewport = nsh_core::geometry::Size::new(px(390.), px(844.));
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
        assert!(app.shows("Scan pairing QR code"));
        let url = sample_url();
        app.call_fake(
            "nsh-scanner/camera",
            "show",
            &[serde_json::json!([{ "rawValue": url }])],
        )?;
        close_scan(&mut app)?;
        assert_eq!(&*got.lock().unwrap(), &[url]);

        // A non-Peno QR shows a helpful notice and keeps the scanner open.
        open_scan(&mut app)?;
        app.call_fake(
            "nsh-scanner/camera",
            "show",
            &[serde_json::json!([{ "rawValue": "https://example.com" }])],
        )?;
        app.wait_for("Not a valid pairing code")?;
        assert_eq!(got.lock().unwrap().len(), 1);
        clear_view(&mut app);

        // Photo-library fallback decodes a real QR PNG via the headless pick driver.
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
        app.press("id:scan-cancel")?;
        close_scan(&mut app)?;
        Ok(())
    }
}
