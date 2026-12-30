//! Runtime events: child-process events, agent event reduction, notifications and turn metrics.

mod apply;
mod process;
mod selection;
mod turn;

use super::settings::LiveEfforts;
use super::*;

impl Store {
    /// Handle a child process event. Returns `false` when the event comes from a stale
    /// process and the event loop should exit.
    pub(super) fn handle_runtime_event(
        &self,
        session_id: SessionId,
        generation: u64,
        event: RuntimeEvent,
    ) -> bool {
        crate::compat::mark_dirty();
        let Some(model) = self.session_model(session_id) else {
            return false;
        };
        match event {
            RuntimeEvent::Agent(event) => {
                self.handle_agent_event(session_id, generation, model, event)
            }
            RuntimeEvent::Stderr(line) => {
                log::debug!("[claude stderr {session_id}] {line}");
                true
            }
            RuntimeEvent::SpawnFailed(message) => {
                self.handle_spawn_failed(session_id, generation, model, message)
            }
            RuntimeEvent::Exited(code) => {
                self.handle_process_exited(session_id, generation, model, code)
            }
        }
    }

    /// Reduce one agent event and fan out the side effects to the owning
    /// domain handlers (process handshake, permissions, selection and turn).
    fn handle_agent_event(
        &self,
        session_id: SessionId,
        generation: u64,
        model: SessionModel,
        event: AgentEvent,
    ) -> bool {
        let current = self
            .inner
            .with(|i| i.runtime.get(&session_id).map(|rt| rt.generation));
        if current != Some(generation) {
            return false;
        }
        if matches!(&event, AgentEvent::ProviderReady) {
            self.handle_provider_ready(session_id);
            return true;
        }
        if matches!(&event, AgentEvent::PermissionRequest { .. }) {
            self.handle_permission_request_event(session_id, model, &event);
            return true;
        }
        if matches!(&event, AgentEvent::QuestionRequest { .. }) {
            self.handle_question_request_event(session_id, model, &event);
            return true;
        }
        if let AgentEvent::SteerSettled { accepted, error } = event {
            self.handle_steer_settled(session_id, model, accepted, error);
            return true;
        }
        if let AgentEvent::TurnFinished(finished) = &event {
            let swallow = self.inner.with(|i| {
                let Some(rt) = i.runtime.get_mut(&session_id) else {
                    return false;
                };
                if !rt.steer_interrupt_pending {
                    return false;
                }
                rt.steer_interrupt_pending = false;
                finished.is_error
                    && finished.subtype == "error_during_execution"
                    && finished.result_text.trim().is_empty()
            });
            if swallow {
                return true;
            }
        }
        match &event {
            AgentEvent::TextDelta { text, .. } | AgentEvent::ThinkingDelta { text, .. } => {
                let chars = text.chars().count() as u64;
                self.record_stream_chunk(session_id, model, chars, true);
            }
            AgentEvent::TextComplete { text, .. } | AgentEvent::ThinkingComplete { text, .. } => {
                let chars = text.chars().count() as u64;
                self.record_stream_chunk(session_id, model, chars, false);
            }
            _ => {}
        }
        let turn = match &event {
            AgentEvent::TurnFinished(finished) => Some(finished.clone()),
            _ => None,
        };
        let finished_metrics = match &event {
            AgentEvent::TurnFinished(finished) => self.take_finished_metrics(session_id, finished),
            _ => None,
        };
        let started_turn = match &event {
            AgentEvent::TurnStarted { turn_id } => Some(turn_id.clone()),
            _ => None,
        };
        let session_started = matches!(
            &event,
            AgentEvent::SessionStarted {
                session_id: Some(_),
                ..
            }
        );
        let session_kind = self
            .inner
            .with(|i| i.runtime.get(&session_id).map(|rt| rt.provider.kind()));
        let listed_models = match &event {
            AgentEvent::ModelsListed { models } => Some(models.clone()),
            _ => None,
        };
        let settled_model_switch = match &event {
            AgentEvent::ModelSwitchSettled { error } => Some(error.clone()),
            _ => None,
        };
        let listed_commands = match &event {
            AgentEvent::SlashCommandsListed { commands } => Some(commands.clone()),
            _ => None,
        };
        let listed_efforts = match &event {
            AgentEvent::ReasoningEffortsListed {
                config_id,
                options,
                selected,
                allow_default,
            } => Some(LiveEfforts {
                options: options.clone(),
                config_id: config_id.clone(),
                selected: selected.clone(),
                allow_default: *allow_default,
            }),
            _ => None,
        };
        let changed_effort = match &event {
            AgentEvent::ReasoningEffortChanged { selected } => Some(selected.clone()),
            _ => None,
        };
        let listed_permission_modes = match &event {
            AgentEvent::PermissionModesListed {
                config_id,
                modes,
                current,
            } => Some((config_id.clone(), modes.clone(), *current)),
            _ => None,
        };
        let changed_permission_mode = match &event {
            AgentEvent::PermissionModeChanged { mode } => Some(*mode),
            _ => None,
        };
        let permission_request_succeeded = match &event {
            AgentEvent::PermissionModeRequestSucceeded { request_id } => Some(request_id.clone()),
            _ => None,
        };
        let permission_request_failed = match &event {
            AgentEvent::PermissionModeRequestFailed {
                request_id,
                message,
                busy,
            } => Some((request_id.clone(), message.clone(), *busy)),
            _ => None,
        };
        let changes = self.apply_to_reducer(session_id, event);
        self.apply_changes(model, changes);
        let mut persist_selection = false;
        if let Some(models) = listed_models {
            persist_selection |= self.handle_models_listed(session_id, model, session_kind, models);
        }
        if let Some(error) = settled_model_switch {
            persist_selection |= self.handle_model_switch_settled(session_id, model, error);
            if !self.model_switch_pending(session_id) {
                self.continue_after_permission_sync(session_id, model);
            }
        }
        if let Some(commands) = listed_commands {
            model.slash_commands.set(commands);
        }
        if let Some(listed) = listed_efforts {
            persist_selection |=
                self.handle_efforts_listed(session_id, model, session_kind, listed);
        }
        if let Some(selected) = changed_effort {
            persist_selection |= self.handle_effort_changed(model, selected);
        }
        if let Some((config_id, modes, current)) = listed_permission_modes {
            persist_selection |=
                self.handle_permission_modes_listed(session_id, model, config_id, modes, current);
        }
        if let Some(mode) = changed_permission_mode {
            persist_selection |= self.handle_permission_mode_changed(session_id, model, mode);
        }
        if let Some(request_id) = permission_request_succeeded {
            persist_selection |=
                self.handle_permission_request_succeeded(session_id, model, request_id);
        }
        if let Some((request_id, message, busy)) = permission_request_failed {
            persist_selection |=
                self.handle_permission_request_failed(session_id, model, request_id, message, busy);
        }
        persist_selection |= self.sync_learned_session_id(session_id, model);
        if session_started {
            persist_selection |= self.handle_session_started(session_id, model);
        }
        if let Some(turn_id) = started_turn {
            self.handle_turn_started(session_id, turn_id);
        }
        persist_selection |= self.observe_current_model(session_id, model);

        let mut saved_on_turn = false;
        let mut turn_had_no_usage = false;
        if let Some(finished) = turn {
            saved_on_turn = true;
            turn_had_no_usage =
                self.handle_turn_finished(session_id, model, finished, finished_metrics);
        }
        if turn_had_no_usage {
            self.refresh_history_usage(session_id);
        }
        if persist_selection && !saved_on_turn {
            self.save_state();
        }
        true
    }
}
