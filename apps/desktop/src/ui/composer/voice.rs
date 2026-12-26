//! Desktop voice input (dictation) into the message draft, built on
//! `nsh-extra`'s `speech` module. Runs locally in the UI process and writes
//! into `session.draft`; nothing audio-related is sent to the daemon.

use std::cell::RefCell;
use std::rc::Rc;

use nsh_base::{button, theme};
use nsh_core::LiveRegion;
use nsh_core::element::{ImageSrc, svg};
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use nsh_extra::speech::{SpeechEvent, SpeechRecognition, SpeechRequest, recognize};
use peno_chat_presentation::speech::{SpeechInsertSession, byte_index_from_utf16, error_message};

use super::ComposerDraft;
use crate::i18n::{chinese, tr};
use crate::state::{SessionModel, Store};
use crate::ui::controls::{ControlSize, IconButton, control_icon};
use crate::ui::theme as brand_theme;

pub(crate) const MIC_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="2" width="6" height="12" rx="3"/><path d="M5 10a7 7 0 0 0 14 0M12 17v5M8 22h8"/></svg>"#;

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

const CHECK_DONE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.8" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"#;

/// Waveform bar heights/phase: 5 bars with a 110 ms stagger between neighbors.
fn bar_motion_spec(index: usize) -> MotionSpec {
    MotionSpec::new(
        KeyframeTiming::new(920.0)
            .easing(Easing::EaseInOut)
            .delay(index as f32 * 115.0)
            .infinite(),
    )
    .values(MotionChannel::ScaleY, [0.38, 1.0, 0.62, 0.38])
}

pub(super) fn voice_controls(
    store: Store,
    session: SessionModel,
    voice: VoiceControl,
    input_ref: ElementRef,
) -> impl IntoElement {
    effect(move || {
        if voice.active.get() {
            on_key_with(
                "escape",
                KeyOptions {
                    when: When::Always,
                    repeat: false,
                    for_focus: true,
                    ..Default::default()
                },
                move |_| voice.cancel(session, input_ref),
            );
        }
    });

    view()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        // Borderless live status: waveform bars only animate while mounted here,
        // so their Motion handles and effects share this block's owner.
        .child(when(
            move || voice.active.get(),
            move || {
                let bars = [motion(), motion(), motion(), motion(), motion()];
                effect(move || {
                    if voice.active.get() && voice.listening.get() && !reduce_motion() {
                        for (i, bar) in bars.iter().enumerate() {
                            bar.entering(bar_motion_spec(i));
                        }
                    } else {
                        for bar in &bars {
                            bar.reset();
                        }
                    }
                });
                view()
                    .test_id("composer-voice-status")
                    .role(AccessibilityRole::Status)
                    .accessibility_live_region(|| LiveRegion::Polite)
                    .flex_row()
                    .items_center()
                    .gap(px(9.0))
                    .pl(px(4.0))
                    .child(
                        view()
                            .h(px(18.0))
                            .flex_row()
                            .items_center()
                            .gap(px(2.5))
                            .child(wave_bar(bars[0], 6.0))
                            .child(wave_bar(bars[1], 13.0))
                            .child(wave_bar(bars[2], 17.0))
                            .child(wave_bar(bars[3], 11.0))
                            .child(wave_bar(bars[4], 5.0)),
                    )
                    .child(
                        text(move || {
                            if voice.listening.get() {
                                tr("Listening…", "正在聆听…")
                            } else {
                                tr("Starting microphone…", "正在开启麦克风…")
                            }
                        })
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().muted_foreground),
                    )
                    .child(
                        text(|| "Esc")
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(move || theme().muted)
                            .border_1()
                            .border_color(move || theme().border)
                            .text_size(px(10.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || theme().muted_foreground),
                    )
            },
        ))
        .child(
            button()
                .test_id("composer-voice")
                .w(px(34.0))
                .h(px(34.0))
                .rounded_full()
                .relative()
                .items_center()
                .justify_center()
                .transition_colors()
                .transition_transform()
                .duration(160.0)
                .ease_out()
                .bg(move || {
                    if voice.active.get() {
                        brand_theme::brand_accent()
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .hover(move |s| {
                    if voice.active.get() {
                        s.bg(brand_theme::brand_accent().opacity(0.88))
                    } else {
                        s.bg(theme().foreground.opacity(0.06))
                    }
                })
                .active(|s| s.scale(if reduce_motion() { 1.0 } else { 0.92 }))
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .accessibility_label(move || {
                    Some(SharedString::from(if voice.active.get() {
                        tr("Finish voice input", "结束语音输入")
                    } else {
                        tr("Voice input", "语音输入")
                    }))
                })
                .on_press(move || voice.toggle(store, session, input_ref))
                .child(when(
                    move || voice.active.get(),
                    move || {
                        let ring_pulse = motion();
                        effect(move || {
                            if voice.active.get() && !reduce_motion() {
                                ring_pulse.entering(
                                    MotionSpec::new(
                                        KeyframeTiming::new(1800.0)
                                            .easing(Easing::EaseOut)
                                            .infinite(),
                                    )
                                    .values(MotionChannel::Scale, [1.0, 1.75])
                                    .values(MotionChannel::Opacity, [0.32, 0.0]),
                                );
                            } else {
                                ring_pulse.reset();
                            }
                        });
                        view()
                            .absolute()
                            .inset_0()
                            .rounded_full()
                            .bg(brand_theme::brand_accent())
                            .bind_motion(&ring_pulse)
                    },
                ))
                .child(when(
                    move || !voice.active.get(),
                    move || control_icon(MIC_ICON, 16.0),
                ))
                .child(when(
                    move || voice.active.get(),
                    move || {
                        svg(ImageSrc::svg_markup(CHECK_DONE_ICON))
                            .w(px(16.0))
                            .h(px(16.0))
                            .text_color(AdaptiveColor::rgb(0xffffff, 0xffffff))
                    },
                )),
        )
}

fn wave_bar(m: Motion, height: f32) -> impl IntoElement {
    view()
        .w(px(3.0))
        .h(px(height))
        .rounded_full()
        .bg(brand_theme::brand_accent)
        .origin_center()
        .bind_motion(&m)
}

/// Inline banner shown above the desktop composer input when voice input needs
/// attention. Permission-denied banners are clickable and offer a direct jump
/// to the OS privacy settings page.
pub(super) fn voice_notice_banner(voice: VoiceControl, store: Store) -> impl IntoElement {
    view().w_full().child(when(
        move || !voice.active.get() && voice.notice.get().is_some(),
        move || {
            let denied = voice.permission_denied.get();
            let row = view()
                .test_id("composer-voice-notice")
                .role(AccessibilityRole::Alert)
                .accessibility_live_region(|| nsh_core::LiveRegion::Polite)
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(10.0))
                .bg(if denied {
                    brand_theme::warning_bg()
                } else {
                    theme().muted.opacity(0.5)
                })
                .border_1()
                .border_color(move || {
                    if voice.permission_denied.get() {
                        brand_theme::accent_line().opacity(0.5)
                    } else {
                        theme().border
                    }
                })
                .child(
                    text(move || voice.notice.get().unwrap_or_default())
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(move || theme().foreground),
                );
            if denied {
                row.child(
                    button()
                        .test_id("composer-voice-open-settings")
                        .flex_none()
                        .px(px(12.0))
                        .py(px(5.0))
                        .rounded(px(7.0))
                        .bg(brand_theme::brand_accent)
                        .hover(|s| s.opacity(0.88))
                        .active(|s| s.opacity(0.8))
                        .accessibility_label(move || {
                            Some(SharedString::from(tr(
                                "Open system settings",
                                "打开系统设置",
                            )))
                        })
                        .on_press(move || voice.open_system_settings(store))
                        .child(
                            text(move || tr("Open settings", "去设置"))
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().primary_foreground),
                        ),
                )
            } else {
                row.child(
                    IconButton::new(
                        "composer-voice-dismiss-notice",
                        move || tr("Dismiss", "关闭提示").to_owned(),
                        control_icon(CLOSE_ICON, 14.0),
                    )
                    .size(ControlSize::Xs)
                    .on_press(move || voice.notice.set(None))
                    .into_element(),
                )
            }
        },
    ))
}

const CLOSE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M18 6 6 18M6 6l12 12"/></svg>"#;
