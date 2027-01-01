//! The TSX composer bridge: Rust owns the draft, voice dictation, inline skill
//! completion and send/stop state; TSX renders the native input and toolbar.

use super::*;

#[derive(Clone, PartialEq, JsObject)]
pub struct ComposerState {
    /// Current draft text.
    pub draft: String,
    /// Input placeholder.
    pub placeholder: String,
    /// Whether the input has focus.
    pub focused: bool,
    /// Voice recording is active.
    pub voice_active: bool,
    /// Voice recognition is listening (else starting).
    pub voice_listening: bool,
    /// Live voice status text.
    pub voice_status: String,
    /// Cancel voice input button label.
    pub voice_cancel_label: String,
    /// Cancel voice input accessibility label.
    pub voice_cancel_accessibility: String,
    /// Finish voice input button label.
    pub voice_done_label: String,
    /// Finish voice input accessibility label.
    pub voice_done_accessibility: String,
    /// Incremented when the input should blur.
    pub blur_generation: u64,
    /// Incremented when the input should focus at `focus_caret`.
    pub focus_generation: u64,
    pub focus_caret: Option<u32>,
    /// Incremented when the input should move its caret to `selection_caret`.
    pub selection_generation: u64,
    pub selection_caret: Option<u32>,
    /// The add-attachment button is available.
    pub attach_enabled: bool,
    /// The attachment sheet is open.
    pub attach_open: bool,
    /// The trailing action: `"stop"`, `"voice"`, `"send"` or `"queue"`.
    pub action: String,
    /// The trailing action is enabled.
    pub action_enabled: bool,
    /// A message is being sent.
    pub sending: bool,
    /// Inline slash-command suggestions are visible.
    pub picker_visible: bool,
    /// Localized input label.
    pub message_label: String,
    /// Localized attachment label.
    pub attach_label: String,
    /// Localized send label.
    pub send_label: String,
    /// Localized queue label.
    pub queue_label: String,
    /// Localized stop label.
    pub stop_label: String,
    /// Localized voice label.
    pub voice_label: String,
}

/// The conversation composer's live state and commands.
#[module]
pub struct Composer;

#[module]
impl Composer {
    /// The live composer state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<ComposerState> {
        let chat = chat();
        computed(move || {
            let empty =
                chat.draft.with(|s| s.trim().is_empty()) && chat.attachments.with(Vec::is_empty);
            let stop = chat.capabilities.with(|c| c.stop)
                && chat.running()
                && (empty || chat.waiting_files());
            let queue_mode = chat.running() && chat.capabilities.with(|c| c.queue);
            let action = if stop {
                "stop"
            } else if empty {
                "voice"
            } else if queue_mode {
                "queue"
            } else {
                "send"
            };
            let action_enabled = match action {
                "stop" => !chat.pending.get() && chat.phase.get() == Phase::Online,
                "voice" => true,
                _ => {
                    !chat.pending.get()
                        && !chat.picking.get()
                        && !empty
                        && !chat.waiting_files()
                        && chat.phase.get() == Phase::Online
                        && chat.writable()
                        && (chat
                            .current
                            .with(|s| s.as_ref().is_some_and(|s| s.status == Status::Idle))
                            || queue_mode)
                }
            };
            let placeholder = if chat.voice.active.get() {
                tr("Speak now…", "请说话…")
            } else if chat.interaction.with(Option::is_some) {
                tr("Review request…", "请审核请求…")
            } else if chat.running() && chat.capabilities.with(|c| c.queue) {
                tr("Queue a message…", "输入下一条消息…")
            } else {
                tr("Message…", "输入消息…")
            };
            ComposerState {
                draft: chat.draft.get(),
                placeholder: placeholder.to_owned(),
                focused: chat.picker().focused.get(),
                voice_active: chat.voice.active.get(),
                voice_listening: chat.voice.listening.get(),
                voice_status: if chat.voice.listening.get() {
                    tr("Listening…", "正在聆听…").to_owned()
                } else {
                    tr("Starting voice input…", "正在启动语音输入…").to_owned()
                },
                voice_cancel_label: tr("Cancel", "取消").to_owned(),
                voice_cancel_accessibility: tr("Cancel voice input", "取消语音输入").to_owned(),
                voice_done_label: tr("Done", "完成").to_owned(),
                voice_done_accessibility: tr("Finish voice input", "完成语音输入").to_owned(),
                blur_generation: chat.voice.blur_generation.get(),
                focus_generation: chat.voice.focus_generation.get(),
                focus_caret: chat.voice.focus_caret.get(),
                selection_generation: chat.voice.selection_generation.get(),
                selection_caret: chat.voice.selection_caret.get(),
                attach_enabled: !chat.voice.active.get()
                    && chat.capabilities.with(|c| c.attachments)
                    && !chat.pending.get()
                    && !chat.picking.get()
                    && chat.attachments.with(Vec::len) < MAX_ATTACHMENTS,
                attach_open: chat.attach_sheet_open.get(),
                action: action.to_owned(),
                action_enabled,
                sending: chat.sending.get(),
                picker_visible: chat.picker().visible(),
                message_label: tr("Message", "消息").to_owned(),
                attach_label: tr("Attach files and images", "添加文件和图片").to_owned(),
                send_label: tr("Send", "发送").to_owned(),
                queue_label: tr("Queue", "排队").to_owned(),
                stop_label: tr("Stop", "停止").to_owned(),
                voice_label: tr("Voice input", "语音输入").to_owned(),
            }
        })
    }

    /// The user edited the draft.
    pub fn set_draft(text: String, _cx: &mut ModuleCx) {
        let chat = chat();
        let picker = chat.picker();
        if chat.voice.active.get() && text != chat.draft.get_untracked() {
            let caret = picker
                .caret
                .get_untracked()
                .unwrap_or_else(|| text.encode_utf16().count() as u32);
            chat.voice.on_manual_edit(&text, caret);
        }
        picker.changed(&text);
    }

    /// The input gained or lost focus.
    pub fn set_focused(focused: bool, _cx: &mut ModuleCx) {
        chat().picker().focused.set(focused);
    }

    /// The input's caret moved (UTF-16 units, `None` for a selection).
    pub fn set_caret(caret: Option<u32>, _cx: &mut ModuleCx) {
        let chat = chat();
        chat.picker().caret.set(caret);
        chat.draft_caret.replace(caret);
    }

    /// An IME composition started or ended.
    pub fn set_composing(composing: bool, _cx: &mut ModuleCx) {
        chat().picker().composing.set(composing);
    }

    /// Return was pressed: accept a highlighted slash command, else insert a newline.
    pub fn submit(_cx: &mut ModuleCx) {
        chat().picker().accept();
    }

    /// Send (or queue) the draft.
    pub fn send(_cx: &mut ModuleCx) {
        chat().send();
    }

    /// Stop the running turn.
    pub fn stop(_cx: &mut ModuleCx) {
        chat().stop();
    }

    /// Start or finish voice input.
    pub fn toggle_voice(_cx: &mut ModuleCx) {
        chat().start_voice();
    }

    /// Cancel voice input.
    pub fn cancel_voice(_cx: &mut ModuleCx) {
        chat().cancel_voice();
    }

    /// Finish voice input and insert the transcript.
    pub fn finish_voice(_cx: &mut ModuleCx) {
        chat().voice.finish();
    }

    /// Open the add-attachment sheet.
    pub fn open_attach(_cx: &mut ModuleCx) {
        dismiss_keyboard();
        chat().attach_sheet_open.set(true);
    }

    /// Focus the draft input (e.g. after a drag-and-drop mention).
    pub fn focus_input(_cx: &mut ModuleCx) {
        chat().focus_composer(None);
    }
}

/// Inline slash-command suggestions above the composer.
#[component]
pub fn ComposerPickerPanel() -> impl IntoElement {
    chat().picker().panel()
}

/// The model and reasoning-effort pill.
#[component]
pub fn ComposerPills() -> impl IntoElement {
    chat().composer_pills()
}

pub(crate) fn register(registry: &mut Registry) {
    registry
        .module::<Composer>()
        .register::<ComposerPickerPanel>()
        .register::<ComposerPills>();
}
