use super::*;

pub(crate) const SAVE_DEBOUNCE: Duration = Duration::from_millis(80);

struct WriterState {
    pending: Option<PersistedState>,
    writing: bool,
    stop: bool,
    last_error: Option<String>,
    writes: u64,
}

/// Background writer that owns only the latest pending state. Bursts replace
/// older queued states instead of serializing or writing every intermediate one.
pub(crate) struct PersistWriter {
    dir: PathBuf,
    shared: Arc<(Mutex<WriterState>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl PersistWriter {
    pub(crate) fn start(dir: PathBuf) -> Self {
        let shared = Arc::new((
            Mutex::new(WriterState {
                pending: None,
                writing: false,
                stop: false,
                last_error: None,
                writes: 0,
            }),
            Condvar::new(),
        ));
        let background = shared.clone();
        let thread_dir = dir.clone();
        let thread = std::thread::Builder::new()
            .name("peno-persist".to_owned())
            .spawn(move || writer_loop(&thread_dir, &background))
            .ok();
        Self {
            dir,
            shared,
            thread,
        }
    }

    pub(crate) fn submit(&self, state: PersistedState) {
        if self.thread.is_none() {
            let result = save_to(&self.dir, &state);
            self.record_result(result);
            return;
        }
        let (lock, condvar) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.pending = Some(state);
            condvar.notify_one();
        }
    }

    pub(crate) fn last_error(&self) -> Option<String> {
        let (lock, _) = &*self.shared;
        lock.lock().ok().and_then(|guard| guard.last_error.clone())
    }

    #[cfg(test)]
    pub(crate) fn writes(&self) -> u64 {
        let (lock, _) = &*self.shared;
        lock.lock().map(|guard| guard.writes).unwrap_or(0)
    }

    /// Wait until everything submitted so far has been written. Used on daemon
    /// shutdown and by deterministic tests.
    pub(crate) fn flush(&self) {
        let (lock, condvar) = &*self.shared;
        let Ok(mut guard) = lock.lock() else {
            return;
        };
        while guard.pending.is_some() || guard.writing {
            guard = match condvar.wait(guard) {
                Ok(guard) => guard,
                Err(_) => return,
            };
        }
    }

    fn record_result(&self, result: std::io::Result<()>) {
        let (lock, condvar) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            match result {
                Ok(()) => {
                    guard.writes += 1;
                    guard.last_error = None;
                }
                Err(error) => {
                    let message = error.to_string();
                    log::warn!("Failed to save state.json: {message}");
                    guard.last_error = Some(message);
                }
            }
            condvar.notify_all();
        }
    }
}

fn writer_loop(dir: &Path, shared: &Arc<(Mutex<WriterState>, Condvar)>) {
    let (lock, condvar) = &**shared;
    loop {
        let state = {
            let Ok(mut guard) = lock.lock() else {
                return;
            };
            while guard.pending.is_none() && !guard.stop {
                guard = match condvar.wait(guard) {
                    Ok(guard) => guard,
                    Err(_) => return,
                };
            }
            if guard.stop && guard.pending.is_none() {
                return;
            }
            guard.writing = true;
            match guard.pending.take() {
                Some(state) => state,
                None => {
                    guard.writing = false;
                    continue;
                }
            }
        };
        let result = save_to(dir, &state);
        if let Ok(mut guard) = lock.lock() {
            guard.writing = false;
            match result {
                Ok(()) => {
                    guard.writes += 1;
                    guard.last_error = None;
                }
                Err(error) => {
                    let message = error.to_string();
                    log::warn!("Failed to save state.json: {message}");
                    guard.last_error = Some(message);
                }
            }
            condvar.notify_all();
        }
    }
}

impl Drop for PersistWriter {
    fn drop(&mut self) {
        let (lock, condvar) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.stop = true;
            condvar.notify_all();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

