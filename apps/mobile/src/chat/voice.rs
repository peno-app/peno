//! Voice input (dictation) into the message composer, built on `nsh-extra`'s
//! `speech` module. Transcripts write straight into the draft; the UI swaps
//! the text field for a recording bar while recording so the compact mobile
//! toolbar keeps all 44 pt touch targets without crowding.

use std::cell::RefCell;
use std::rc::Rc;

use nsh_extra::speech::{SpeechEvent, SpeechRecognition, SpeechRequest, recognize};
use peno_chat_presentation::speech::{SpeechInsertSession, byte_index_from_utf16, error_message};

use super::*;

pub(crate) const ICON_MIC: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="2" width="6" height="12" rx="3"/><path d="M5 10a7 7 0 0 0 14 0M12 17v5M8 22h8"/></svg>"#;
pub(crate) const ICON_CHECK_DONE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"#;

pub(crate) type ApplyDraft = Rc<dyn Fn(String, Option<u32>)>;

#[derive(Clone, Copy)]
pub(crate) struct VoiceInput {
    owner: Owner,
    pub active: Signal<bool>,
    pub listening: Signal<bool>,
    pub transcript: Signal<String>,
    pub input_ref: Stored<Option<ElementRef>>,
    pub notice: Signal<Option<String>>,
    pub permission_denied: Signal<bool>,
    prompting: Signal<bool>,
    generation: Stored<u64>,
    current_draft: Stored<Rc<dyn Fn() -> String>>,
    original: Stored<String>,
    insert_session: Stored<Rc<RefCell<Option<SpeechInsertSession>>>>,
    caret: Stored<u32>,
    session: Stored<Rc<RefCell<Option<SpeechRecognition>>>>,
    task: Stored<Option<Spawned<()>>>,
}

impl VoiceInput {
    pub fn new(owner: Owner) -> Self {
        Self {
            owner,
            active: signal(false),
            listening: signal(false),
            transcript: signal(String::new()),
            input_ref: stored(None),
            notice: signal(None),
            permission_denied: signal(false),
            prompting: signal(false),
            generation: stored(0),
            current_draft: stored(Rc::new(String::new)),
            original: stored(String::new()),
            insert_session: stored(Rc::new(RefCell::new(None))),
            caret: stored(0),
            session: stored(Rc::new(RefCell::new(None))),
            task: stored(None),
        }
    }

    pub fn is_active(self) -> bool {
        self.active.get_untracked()
    }

    pub fn start(
        self,
        draft: String,
        caret_utf16: Option<u32>,
        language_pref: peno_chat_presentation::speech::SpeechLanguage,
        current_draft: Rc<dyn Fn() -> String>,
        apply: ApplyDraft,
    ) {
        self.stop_internal();
        self.notice.set(None);
        self.permission_denied.set(false);
        self.transcript.set(String::new());

        let caret_units = caret_utf16.unwrap_or_else(|| draft.encode_utf16().count() as u32);
        let byte_at = byte_index_from_utf16(&draft, caret_units);
        let byte_caret = draft[..byte_at].encode_utf16().count() as u32;
        self.current_draft.replace(current_draft);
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

        let mut request = SpeechRequest::default();
        request.lang = Some(crate::speech_prefs::effective_tag(language_pref));
        request.interim = true;
        self.owner.run(|| {
            let session = recognize(request);
            let shared = self.session.with(|v| v.clone());
            *shared.borrow_mut() = Some(session);

            let task = spawn(async move {
                loop {
                    // Poll without holding the RefCell borrow across an await:
                    // finish()/cancel() may call stop() from a UI press.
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
                            self.transcript.set(text.clone());
                            let current = self.current_draft.with(|f| f());
                            let (full, caret) = self
                                .insert_session
                                .with(|slot| {
                                    slot.borrow_mut()
                                        .as_mut()
                                        .map(|session| session.apply(&current, &text))
                                })
                                .unwrap_or((current, byte_caret));
                            apply(full, Some(caret));
                        }
                        SpeechEvent::End { error } => {
                            let had_text = !self.transcript.get_untracked().trim().is_empty();
                            self.finish_session(generation);
                            if let Some(error) = error {
                                let kind = error.as_str();
                                if kind == "not-allowed" {
                                    apply(
                                        self.original.with(|v| v.clone()),
                                        Some(self.caret.with(|v| *v)),
                                    );
                                }
                                // "no-speech" after a real transcript is only a
                                // trailing quiet-period end; keep the text quietly.
                                if kind != "no-speech" || !had_text {
                                    let denied = kind == "not-allowed";
                                    self.permission_denied.set(denied);
                                    if denied {
                                        // Dismiss the software keyboard so the
                                        // alert and any inline banner are unobstructed.
                                        if let Some(input) = self.input_ref.with(|slot| *slot) {
                                            input.blur();
                                        }
                                        dismiss_keyboard();
                                        self.prompt_open_settings();
                                    }
                                    self.notice
                                        .set(Some(error_message(kind, crate::i18n::chinese())));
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

    /// Finish dictating and keep what was recognized (waits for the final result).
    pub fn finish(self) {
        if !self.active.get_untracked() {
            return;
        }
        self.notice.set(None);
        self.permission_denied.set(false);
        if let Some(session) = self.session.with(|v| v.clone()).borrow().as_ref() {
            session.stop();
        }
    }

    /// Cancel dictation and restore the draft as it was before recording.
    pub fn cancel(self, apply: ApplyDraft) {
        if !self.active.get_untracked() {
            return;
        }
        let original = self.original.with(|v| v.clone());
        let caret = self.caret.with(|v| *v);
        self.stop_internal();
        apply(original, Some(caret));
    }

    pub fn stop_for_navigation(self) {
        self.stop_internal();
    }

    /// Present a native alert telling the user speech/microphone permission
    /// was denied, with an action button that jumps straight to system settings.
    pub fn prompt_open_settings(self) {
        if self.prompting.get_untracked() {
            return;
        }
        self.prompting.set(true);
        self.owner.run(|| {
            spawn(async move {
                let answer = nsh_base::alert_dialog()
                    .title(tr("Microphone permission denied", "权限被拒绝"))
                    .description(tr(
                        "Voice input needs microphone and speech recognition access. Enable them for Peno in system settings to continue.",
                        "语音输入需要使用麦克风和语音识别权限。请在系统设置中为 Peno 开启权限后再试。",
                    ))
                    .cancel("cancel", tr("Cancel", "取消"))
                    .action("open-settings", tr("Enable in settings", "去开启"))
                    .show()
                    .await;
                self.prompting.set(false);
                if answer.is_ok_and(|v| v.action.as_deref() == Some("open-settings")) {
                    let _ = nsh_core::mobile::open_app_settings().await;
                }
            });
        });
    }

    fn finish_session(self, generation: u64) {
        if self.generation.with(|v| *v) != generation {
            return;
        }
        self.session.with(|v| v.clone()).borrow_mut().take();
        self.task.replace(None);
        self.active.set(false);
        self.listening.set(false);
    }

    fn stop_internal(&self) {
        self.permission_denied.set(false);
        self.generation
            .replace(self.generation.with(|v| *v).wrapping_add(1));
        if let Some(task) = self.task.replace(None) {
            task.cancel();
        }
        self.session.with(|v| v.clone()).borrow_mut().take(); // Drop aborts the native session.
        self.active.set(false);
        self.listening.set(false);
    }
}
