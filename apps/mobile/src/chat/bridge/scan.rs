//! Bridge for the QR scanner sheet.
//!
//! Rust owns the camera, QR decoding, torch, photo-library picker and invite
//! validation; TSX renders the sheet chrome, guidance and actions around the
//! native `ScanCamera` viewfinder.

use super::super::*;
use super::chat;
use crate::i18n;
use crate::scan::ScanStatus;

/// The scanner sheet's live presentation.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ScanState {
    pub open: bool,
    pub title: String,
    pub close_label: String,
    pub status_title: String,
    pub hint: String,
    pub show_settings: bool,
    pub settings_label: String,
    pub photos_label: String,
    pub picking: bool,
    pub reduce_motion: bool,
    pub compact: bool,
}

fn scan_state(chat: Chat) -> ScanState {
    let scan = chat.scan;
    let status = scan.status();
    let notice = scan.notice();
    let picking = scan.picking();
    let status_title = match (notice, status) {
        (Some("no_qr"), _) => tr("No QR code found", "未找到二维码"),
        (Some(_), _) => tr("Not a valid pairing code", "不是有效的配对码"),
        (None, ScanStatus::Denied) => tr("Camera access is off", "相机权限未开启"),
        (None, ScanStatus::Unavailable) => tr("Camera unavailable", "当前无法使用相机"),
        (None, ScanStatus::Failed) => tr("Camera couldn’t start", "相机暂时无法启动"),
        _ => tr("Point at the desktop code", "对准电脑上的二维码"),
    };
    let hint = match (notice, status) {
        (Some(kind), _) => i18n::scan_message(kind).to_owned(),
        (None, ScanStatus::Denied) => i18n::scan_camera_denied().to_owned(),
        (None, ScanStatus::Unavailable) => tr(
            "Choose a screenshot of the desktop pairing code from Photos.",
            "请从相册选择电脑端配对二维码的截图。",
        )
        .to_owned(),
        (None, ScanStatus::Failed) => tr(
            "Reopen the scanner or choose a QR screenshot from Photos.",
            "请重新打开扫码页，或从相册选择二维码截图。",
        )
        .to_owned(),
        _ => i18n::scan_instructions().to_owned(),
    };
    ScanState {
        open: scan.open.get(),
        title: tr("Scan pairing QR code", "扫描配对二维码").to_owned(),
        close_label: tr("Close scanner", "关闭扫码").to_owned(),
        status_title: status_title.to_owned(),
        hint,
        show_settings: scan.show_settings(),
        settings_label: i18n::open_system_settings().to_owned(),
        photos_label: if picking {
            tr("Reading image…", "正在识别图片…").to_owned()
        } else {
            i18n::scan_photos().to_owned()
        },
        picking,
        reduce_motion: reduce_motion(),
        compact: crate::scan::compact(),
    }
}

/// The scanner sheet's state and commands.
#[module]
pub struct Scan;

#[module]
impl Scan {
    /// The live scanner sheet state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<ScanState> {
        let chat = chat();
        computed(move || {
            let _ = chat.scan.open.get();
            let _ = chat.scan.status();
            let _ = chat.scan.notice();
            let _ = chat.scan.picking();
            let _ = chat.scan.can_open_settings();
            scan_state(chat)
        })
    }

    /// Dismiss the scanner sheet.
    pub fn close(_cx: &mut ModuleCx) {
        chat().scan.close();
    }

    /// Choose a QR screenshot from the photo library.
    pub fn pick_from_photos(_cx: &mut ModuleCx) {
        chat().scan.pick_from_photos();
    }

    /// Open system settings for camera permission.
    pub fn open_settings(_cx: &mut ModuleCx) {
        chat().scan.open_settings();
    }
}

pub(crate) fn register(registry: &mut Registry) {
    registry.module::<Scan>();
}
