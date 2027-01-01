//! Bridges for the conversation sheets still rendered as TSX overlays.

use super::*;

/// One action row in the add-attachment sheet.
#[derive(Clone, PartialEq, JsObject)]
pub struct AttachmentSheetRow {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub icon: String,
    pub chevron: bool,
    pub disabled: bool,
    pub action: String,
}

/// The add-attachment sheet's live state.
#[derive(Clone, PartialEq, JsObject)]
pub struct AttachmentSheetState {
    pub open: bool,
    pub disabled: bool,
    pub title: String,
    pub close_label: String,
    pub accessibility_label: String,
    pub rows: Vec<AttachmentSheetRow>,
}

/// The add-attachment sheet's state and commands.
#[module]
pub struct AttachmentSheet;

#[module]
impl AttachmentSheet {
    /// The live sheet state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<AttachmentSheetState> {
        let chat = chat();
        computed(move || {
            let disabled = chat.pending.get() || chat.picking.get();
            AttachmentSheetState {
                open: chat.attach_sheet_open.get(),
                disabled,
                title: tr("Add to message", "添加到消息").to_owned(),
                close_label: tr("Close", "关闭").to_owned(),
                accessibility_label: tr("Add an attachment", "添加附件").to_owned(),
                rows: vec![
                    AttachmentSheetRow {
                        id: "chat-pick-photos".to_owned(),
                        title: tr("Choose photos", "选择照片").to_owned(),
                        detail: tr("Select from your library", "从照片图库中选择").to_owned(),
                        icon: "image".to_owned(),
                        chevron: true,
                        disabled,
                        action: "photos".to_owned(),
                    },
                    AttachmentSheetRow {
                        id: "chat-pick-files".to_owned(),
                        title: tr("Choose files", "选择文件").to_owned(),
                        detail: tr("Browse documents", "浏览文稿和文件").to_owned(),
                        icon: "file".to_owned(),
                        chevron: true,
                        disabled,
                        action: "files".to_owned(),
                    },
                    AttachmentSheetRow {
                        id: "chat-voice-sheet".to_owned(),
                        title: tr("Voice input", "语音输入").to_owned(),
                        detail: tr("Dictate into your draft", "将语音转为草稿文字").to_owned(),
                        icon: "mic".to_owned(),
                        chevron: false,
                        disabled,
                        action: "voice".to_owned(),
                    },
                ],
            }
        })
    }

    /// The open state changed natively (backdrop, swipe or Escape).
    pub fn set_open(open: bool, _cx: &mut ModuleCx) {
        chat().attach_sheet_open.set(open);
    }

    /// The sheet finished closing; start the deferred system picker.
    pub fn closed(_cx: &mut ModuleCx) {
        let chat = chat();
        chat.attach_sheet_open.set(false);
        chat.open_pending_picker();
    }

    /// Choose photos or files, or start voice dictation.
    pub fn choose(action: String, _cx: &mut ModuleCx) {
        let chat = chat();
        match action.as_str() {
            "photos" => chat.choose(true),
            "files" => chat.choose(false),
            "voice" => {
                chat.attach_sheet_open.set(false);
                chat.start_voice();
            }
            _ => {}
        }
    }
}

pub(crate) fn register(registry: &mut Registry) {
    registry.module::<AttachmentSheet>();
}
