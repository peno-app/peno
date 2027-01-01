//! Desktop voice input (dictation) into the message draft, built on
//! `nsh-extra`'s `speech` module. Runs locally in the UI process and writes
//! into `session.draft`; nothing audio-related is sent to the daemon.

use std::cell::RefCell;
use std::rc::Rc;

use nsh_core::prelude::*;
use nsh_extra::speech::{SpeechEvent, SpeechRecognition, SpeechRequest, recognize};
use peno_chat_presentation::speech::{SpeechInsertSession, byte_index_from_utf16, error_message};

use super::ComposerDraft;
use crate::i18n::chinese;
use crate::state::{SessionModel, Store};

#[derive(Clone, Copy)]
pub(crate) struct VoiceControl {
    pub active: Signal<bool>,
    pub listening: Signal<bool>,
    pub notice: Signal<Option<String>>,
    pub permission_denied: Signal<bool>,
    original: Stored<ComposerDraft>,
    insert_session: Stored<Rc<RefCell<Option<SpeechInsertSession>>>>,
    caret: Stored<u32>,
    generation: Stored<u64>,
    session: Stored<Rc<RefCell<Option<SpeechRecognition>>>>,
    task: Stored<Option<Spawned<()>>>,
}

impl VoiceControl {
    pub fn new() -> Self {
        Self {
            active: signal(false),
            listening: signal(false),
            notice: signal(None),
            permission_denied: signal(false),
            original: stored(ComposerDraft::default()),
            insert_session: stored(Rc::new(RefCell::new(None))),
            caret: stored(0),
            generation: stored(0),
            session: stored(Rc::new(RefCell::new(None))),
            task: stored(None),
        }
    }

    pub fn toggle(self, store: Store, session: SessionModel, input_ref: ElementRef) {
        if self.active.get_untracked() {
            self.finish();
            return;
        }
        self.stop_internal();
        self.notice.set(None);
        self.permission_denied.set(false);
        let draft = session.draft.get_untracked();
        let byte_at = byte_index_from_utf16(&draft.text, draft.caret);
        let byte_caret = draft.text[..byte_at].encode_utf16().count() as u32;
        self.original.replace(draft.clone());
        self.caret.replace(byte_caret);
        self.insert_session
            .with(|slot| *slot.borrow_mut() = Some(SpeechInsertSession::new(byte_at)));

        let generation = {
            let next = self.generation.with(|v| *v).wrapping_add(1);
            self.generation.replace(next);
            next
        };
        self.active.set(true);
        self.listening.set(false);
        input_ref.focus();

        let draft_sig = session.draft;
        let mut request = SpeechRequest::default();
        request.lang = Some(crate::state::voice_prefs::effective_tag(
            store.voice_language_signal().get_untracked(),
        ));
        request.interim = true;
        store.owner_handle().run(|| {
            let session_rec = recognize(request);
            let shared = self.session.with(|v| v.clone());
            *shared.borrow_mut() = Some(session_rec);

            let task = spawn(async move {
                loop {
                    let next_event = std::future::poll_fn(|cx| {
                        let mut borrow = shared.borrow_mut();
                        match borrow.as_mut() {
                            Some(session) => session.poll_next(cx),
                            None => std::task::Poll::Ready(None),
                        }
                    })
                    .await;
                    let Some(event) = next_event else {
                        self.finish_session(generation);
                        return;
                    };
                    if self.generation.with(|v| *v) != generation {
                        return;
                    }
                    match event {
                        SpeechEvent::Start => {
                            self.listening.set(true);
                        }
                        SpeechEvent::Result { text, .. } => {
                            let current = draft_sig.get_untracked().text;
                            let (full, caret) = self
                                .insert_session
                                .with(|slot| {
                                    slot.borrow_mut()
                                        .as_mut()
                                        .map(|session| session.apply(&current, &text))
                                })
                                .unwrap_or((current, byte_caret));
                            draft_sig.update(|draft| {
                                draft.text = full;
                                draft.caret = caret;
                            });
                            input_ref.set_selection(caret, caret);
                        }
                        SpeechEvent::End { error } => {
                            let had_session_text = !draft_sig.get_untracked().text.is_empty();
                            self.finish_session(generation);
                            if let Some(error) = error {
                                let kind = error.as_str();
                                if kind == "not-allowed" {
                                    let original = self.original.with(|v| v.clone());
                                    let caret = self.caret.with(|v| *v);
                                    draft_sig.set(original);
                                    input_ref.set_selection(caret, caret);
                                }
                                if kind != "no-speech" || !had_session_text {
                                    self.permission_denied.set(kind == "not-allowed");
                                    self.notice.set(Some(error_message(kind, chinese())));
                                }
                            }
                            return;
                        }
                        _ => {}
                    }
                }
            });
            self.task.replace(Some(task));
        });
    }

    /// User typed into the input manually while voice is active.
    pub fn on_manual_edit(self, draft: &str, caret_utf16: u32) {
        if !self.active.get_untracked() {
            return;
        }
        self.insert_session.with(|slot| {
            if let Some(session) = slot.borrow_mut().as_mut() {
                session.on_manual_edit(draft, draft, caret_utf16);
            }
        });
    }

    pub fn open_system_settings(self, store: Store) {
        let owner = store.owner_handle();
        self.notice.set(None);
        self.permission_denied.set(false);
        owner.run(|| {
            spawn(async move {
                let os = nsh_core::prelude::try_os();
                let primary = match os {
                    Some(nsh_core::platform::Os::MacOs) => {
                        "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
                    }
                    _ => "ms-settings:privacy-microphone",
                };
                let opened = open_url(primary).await;
                if !opened {
                    let _ =
                        open_url("x-apple.systempreferences:com.apple.preference.security").await;
                }
            });
        });
    }

    pub fn finish(self) {
        if !self.active.get_untracked() {
            return;
        }
        if let Some(session) = self.session.with(|v| v.clone()).borrow().as_ref() {
            session.stop();
        }
    }

    pub fn cancel(self, session: SessionModel, input_ref: ElementRef) {
        if !self.active.get_untracked() {
            return;
        }
        let original = self.original.with(|v| v.clone());
        let caret = original.caret;
        self.stop_internal();
        session.draft.set(original);
        input_ref.set_selection(caret, caret);
        input_ref.focus();
    }

    pub fn stop_internal(&self) {
        self.generation
            .replace(self.generation.with(|v| *v).wrapping_add(1));
        if let Some(task) = self.task.replace(None) {
            task.cancel();
        }
        self.session.with(|v| v.clone()).borrow_mut().take(); // Drop aborts capture.
        self.active.set(false);
        self.listening.set(false);
    }

    fn finish_session(self, generation: u64) {
        if self.generation.with(|v| *v) != generation {
            return;
        }
        self.stop_internal();
    }
}
