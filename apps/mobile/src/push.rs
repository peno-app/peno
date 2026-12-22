//! Bridge between nsh-extra's remote push events and the chat client.
use std::sync::{Mutex, Once};
use std::time::Duration;

use nsh_extra::push::{BackgroundCompletion, BackgroundResult, PushEvent};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signal {
    Token(String),
    Wake,
}

#[derive(Default)]
struct State {
    subscribers: Vec<UnboundedSender<Signal>>,
    completions: Vec<BackgroundCompletion>,
    generation: u64,
    token: Option<String>,
}

static STATE: std::sync::LazyLock<Mutex<State>> = std::sync::LazyLock::new(Default::default);

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn install() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        nsh_extra::push::on_event(|event| match event {
            PushEvent::Token(token) => publish_token(token.as_str().to_owned()),
            PushEvent::Background { completion, .. } => enqueue((*completion).clone()),
            _ => {}
        });
    });
}

fn enqueue(completion: BackgroundCompletion) {
    let generation = {
        let mut state = state();
        state.completions.push(completion);
        if state.completions.len() > 1 {
            return;
        }
        state.generation = state.generation.wrapping_add(1);
        state
            .subscribers
            .retain(|sender| sender.send(Signal::Wake).is_ok());
        state.generation
    };
    // The OS is notified on last drop. Never retain a completion in the timer.
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(20));
        finish(Some(generation), BackgroundResult::NoData);
    });
}

pub fn subscribe() -> UnboundedReceiver<Signal> {
    let (sender, receiver) = mpsc::unbounded_channel();
    let mut state = state();
    if let Some(token) = &state.token {
        let _ = sender.send(Signal::Token(token.clone()));
    }
    if !state.completions.is_empty() {
        let _ = sender.send(Signal::Wake);
    }
    state.subscribers.retain(|s| !s.is_closed());
    state.subscribers.push(sender);
    receiver
}

pub fn publish_token(token: String) {
    let mut state = state();
    if state.token.as_ref() == Some(&token) {
        return;
    }
    state.token = Some(token.clone());
    state
        .subscribers
        .retain(|sender| sender.send(Signal::Token(token.clone())).is_ok());
}

pub fn finish_wake(result: BackgroundResult) {
    finish(None, result);
}

fn finish(generation: Option<u64>, result: BackgroundResult) {
    let pending = {
        let mut state = state();
        if generation.is_some_and(|id| id != state.generation) {
            return;
        }
        std::mem::take(&mut state.completions)
    };
    for completion in pending {
        completion.set_result(result);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cold_start_and_overlapping_wakes_complete_without_waiting_for_timeout() {
        let (tx, rx) = std::sync::mpsc::channel();
        for _ in 0..2 {
            let sender = tx.clone();
            enqueue(BackgroundCompletion::new(move |result| {
                sender.send(result).unwrap()
            }));
        }
        let mut events = subscribe();
        assert_eq!(events.try_recv(), Ok(Signal::Wake));
        finish_wake(BackgroundResult::NewData);
        for _ in 0..2 {
            assert_eq!(rx.try_recv(), Ok(BackgroundResult::NewData));
        }
        assert!(events.try_recv().is_err());
    }
}
