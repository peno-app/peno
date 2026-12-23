//! Child-process lifecycle events, session handshake and notifications.

use super::super::permission::reset_permission_runtime;
use super::super::*;

impl Store {
    /// Handle a failure to start the child process.
    pub(super) fn handle_spawn_failed(
        &self,
        session_id: SessionId,
        generation: u64,
        model: SessionModel,
        message: String,
    ) -> bool {
        let current = self
            .inner
            .with(|i| i.runtime.get(&session_id).map(|rt| rt.generation));
        if current != Some(generation) {
            return false;
        }
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get_mut(&session_id) {
                rt.process = None;
                rt.spawned_effort = None;
                reset_permission_runtime(rt);
            }
        });
        model.models_loaded.set(true);
        let name = model.meta.get_untracked().provider.display_name();
        self.push_notice(
            session_id,
            model,
            if crate::i18n::chinese() {
                format!("启动 {name} 失败：{message}")
            } else {
                format!("Failed to start {name}: {message}")
            },
            NoticeTone::Error,
        );
        model.meta.update(|m| m.status = SessionStatus::Idle);
        self.clear_live_speed(session_id, model);
        self.finish_automation_run_for_session(
            session_id,
            AutomationRunStatus::Failed,
            Some(message),
        );
        true
    }

    /// Handle the child process exiting.
    pub(super) fn handle_process_exited(
        &self,
        session_id: SessionId,
        generation: u64,
        model: SessionModel,
        code: Option<i32>,
    ) -> bool {
        let current = self
            .inner
            .with(|i| i.runtime.get(&session_id).map(|rt| rt.generation));
        if current != Some(generation) {
            return false;
        }
        let was_busy = model.meta.get_untracked().status != SessionStatus::Idle;
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get_mut(&session_id) {
                rt.process = None;
                rt.spawned_effort = None;
                rt.spawned_permission_mode = None;
                reset_permission_runtime(rt);
            }
        });
        model.models_loaded.set(true);
        model.permission.set(None);
        if was_busy {
            let name = model.meta.get_untracked().provider.display_name();
            let text = if crate::i18n::chinese() {
                match code {
                    Some(code) => format!("{name} 进程已退出（代码 {code}）"),
                    None => format!("{name} 进程已退出"),
                }
            } else {
                match code {
                    Some(code) => format!("{name} process exited (code {code})"),
                    None => format!("{name} process exited"),
                }
            };
            self.push_notice(session_id, model, text.clone(), NoticeTone::Warning);
            self.finish_automation_run_for_session(
                session_id,
                AutomationRunStatus::Failed,
                Some(text),
            );
        }
        model.meta.update(|m| m.status = SessionStatus::Idle);
        self.clear_live_speed(session_id, model);
        true
    }

    /// ACP providers open/load their session only after `initialize`
    /// has completed; sending `session/new` too early is rejected.
    pub(super) fn handle_provider_ready(&self, session_id: SessionId) {
        let (process, line) = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return (None, None);
            };
            let resume = rt
                .model
                .meta
                .get_untracked()
                .session_id
                .or_else(|| rt.reducer.session_id().map(str::to_owned));
            let line = rt.provider.session_open_line(&rt.cwd, resume.as_deref());
            (rt.process.clone(), line)
        });
        if let (Some(process), Some(line)) = (process, line) {
            process.send_line(line);
        }
    }

    pub(in crate::state) fn maybe_notify(&self, session_id: SessionId, id: &str, title: &str, body: &str) {
        let focused = window_state().map(|s| s.focused).unwrap_or(true);
        let active = self.active_session().map(|s| s.id) == Some(session_id);
        if focused && active {
            return;
        }
        let notification = Notification::new(id.to_owned(), title.to_owned(), body.to_owned());
        spawn(async move {
            let permission = notification_permission().await;
            let permission =
                if permission == nsh_core::notifications::NotificationPermission::Default {
                    request_notification_permission().await
                } else {
                    permission
                };
            if permission == nsh_core::notifications::NotificationPermission::Granted {
                let _ = show_notification(notification).await;
            }
        });
    }

    pub fn on_window_focus(&self, focused: bool) {
        if !focused {
            return;
        }
        self.refresh_active_git_checkout();
        self.inner.with(|i| {
            i.file_index.borrow_mut().clear();
            i.skill_index.borrow_mut().clear();
        });
        if let Some(session) = self.active_session()
            && session.attention.get_untracked() {
                session.attention.set(false);
            }
    }
}
