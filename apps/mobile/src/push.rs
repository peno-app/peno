//! Bridge between nsh-extra's remote push events and the chat client.
use std::sync::Mutex;
use std::time::Duration;

use nsh_extra::push::{BackgroundCompletion, BackgroundResult, PushEvent};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signal {
    Token(String),
    Wake,
}

struct State {
    subscribers: Vec<UnboundedSender<Signal>>,
    completion: Option<(u64, BackgroundCompletion)>,
    generation: u64,
}

static STATE: Mutex<State> = Mutex::new(State {
    subscribers: Vec::new(),
    completion: None,
    generation: 0,
});

pub fn install() {
    nsh_extra::push::on_event(|event| match event {
        PushEvent::Token(token) => publish_token(token.as_str().to_owned()),
        PushEvent::Background { completion, .. } => {
            let generation = {
                let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
                state.generation = state.generation.wrapping_add(1);
                state.completion = Some((state.generation, (*completion).clone()));
                state.generation
            };
            broadcast(Signal::Wake);
            // The system expects an answer even when the app cannot refresh.
            let fallback = (*completion).clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(20));
                let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
                if state.generation == generation && state.completion.take().is_some() {
                    fallback.set_result(BackgroundResult::NoData);
                }
            });
        }
        _ => {}
    });
}

pub fn subscribe() -> UnboundedReceiver<Signal> {
    let (sender, receiver) = mpsc::unbounded_channel();
    STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .subscribers
        .push(sender);
    receiver
}

pub fn publish_token(token: String) {
    STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .subscribers
        .retain(|sender| sender.send(Signal::Token(token.clone())).is_ok());
}

pub fn finish_wake(result: BackgroundResult) {
    let completion = STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .completion
        .take();
    if let Some((_, completion)) = completion {
        completion.set_result(result);
    }
}

fn broadcast(signal: Signal) {
    STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .subscribers
        .retain(|sender| sender.send(signal.clone()).is_ok());
}
