//! The conversation screen's bridge: TSX owns the page layout and banners,
//! while Rust keeps the timeline, notices, composer and sheets as thin native
//! slots until each one is ported.

use super::*;

#[derive(Clone, PartialEq, JsObject)]
pub struct ConversationState {
    /// Some message text was clipped by the desktop.
    pub truncated: bool,
    /// Localized truncation notice.
    pub truncated_label: String,
    /// Offline cached messages are being shown.
    pub offline_messages: bool,
    /// Localized offline banner.
    pub offline_label: String,
    /// The composer is available.
    pub writable: bool,
}

/// The conversation screen's state and commands.
#[module]
pub struct Conversation;

#[module]
impl Conversation {
    /// The live conversation page state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<ConversationState> {
        let chat = chat();
        computed(move || ConversationState {
            truncated: chat.truncated.get(),
            truncated_label: tr("Some message text was clipped.", "部分消息内容已截断。")
                .to_owned(),
            offline_messages: chat.messages_from_cache.get() && chat.phase.get() != Phase::Online,
            offline_label: tr(
                "Showing saved messages · Reconnecting…",
                "正在显示已保存的消息 · 正在重连…",
            )
            .to_owned(),
            writable: chat.writable(),
        })
    }
}

/// The virtualized message timeline.
#[component]
pub fn ConversationTimeline() -> impl IntoElement {
    chat().timeline()
}

/// Approval, permission, queue, attachment and voice notices.
#[component]
pub fn ConversationNotices() -> impl IntoElement {
    chat().notices()
}

/// The draft input, inline trigger picker and composer toolbar.
#[component]
pub fn ConversationComposer() -> impl IntoElement {
    let chat = chat();
    let picker = skills::Picker::new(chat);
    chat.voice_input_ref.replace(Some(picker.input));
    chat.voice.input_ref.replace(Some(picker.input));
    chat.composer(picker)
}

/// The attachment preview overlay.
#[component]
pub fn ConversationPreviews() -> impl IntoElement {
    chat().previews.overlay()
}

/// The add-attachment sheet.
#[component]
pub fn ConversationAttachmentSheet() -> impl IntoElement {
    chat().attachment_sheet_host()
}

/// The chat options sheet.
#[component]
pub fn ConversationOptionsSheet() -> impl IntoElement {
    chat().options_sheet_host()
}

pub(crate) fn register(registry: &mut Registry) {
    registry
        .module::<Conversation>()
        .register::<ConversationTimeline>()
        .register::<ConversationNotices>()
        .register::<ConversationComposer>()
        .register::<ConversationPreviews>()
        .register::<ConversationAttachmentSheet>()
        .register::<ConversationOptionsSheet>();
}
