//! Turn lifecycle, usage metrics and context-window resolution.

use super::super::helpers::now_unix_millis;
use super::super::*;

impl Store {
    pub(super) fn handle_turn_started(&self, session_id: SessionId, turn_id: String) {
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get_mut(&session_id) {
                rt.current_turn_id = Some(turn_id);
            }
        });
    }

    /// Apply the end of a turn: usage stats, saved metadata, git refresh,
    /// attention and notifications. Returns whether the turn reported no usage.
    pub(super) fn handle_turn_finished(
        &self,
        session_id: SessionId,
        model: SessionModel,
        finished: TurnFinished,
        finished_metrics: Option<FinishedTurnMetrics>,
    ) -> bool {
        let cost = finished.total_cost_usd;
        let provider = self
            .inner
            .with(|i| i.runtime.get(&session_id).map(|rt| rt.provider));
        let context_tokens = finished.context_tokens.or_else(|| {
            if provider.is_some_and(|provider| provider.turn_usage_is_cumulative()) {
                None
            } else {
                finished.usage.context_tokens()
            }
        });
        let turn_had_no_usage = context_tokens.is_none();
        let context_window = self.resolve_context_window(model, finished.context_window);
        if let Some(metrics) = finished_metrics.as_ref() {
            if let Some(slot) = model.items.with_untracked(|items| items.last().copied())
                && matches!(slot.data.get_untracked(), ItemData::TurnResult(_))
            {
                slot.data.update(|data| {
                    if let ItemData::TurnResult(summary) = data {
                        if metrics.output_tokens > 0 {
                            summary.output_tokens = Some(metrics.output_tokens);
                        }
                        summary.speed_tps = metrics.speed_tps;
                    }
                });
            }
            model.stats.update(|stats| {
                stats.turns = stats.turns.saturating_add(1);
                stats.input_tokens = stats
                    .input_tokens
                    .saturating_add(finished.usage.input_tokens);
                stats.output_tokens = stats.output_tokens.saturating_add(metrics.output_tokens);
                stats.cache_read_tokens = stats
                    .cache_read_tokens
                    .saturating_add(finished.usage.cache_read_input_tokens);
                stats.cache_creation_tokens = stats
                    .cache_creation_tokens
                    .saturating_add(finished.usage.cache_creation_input_tokens);
                stats.generation_ms = stats.generation_ms.saturating_add(metrics.generation_ms);
                stats.last_output_tokens = Some(metrics.output_tokens);
                stats.last_generation_ms = Some(metrics.generation_ms);
                stats.last_speed_tps = metrics.speed_tps;
                if let Some(speed) = metrics.speed_tps {
                    stats.peak_speed_tps =
                        Some(stats.peak_speed_tps.map_or(speed, |peak| peak.max(speed)));
                }
                stats.live_output_tokens = None;
                stats.live_active_ms = None;
                stats.live_speed_tps = None;
            });
        }
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get_mut(&session_id) {
                rt.current_turn_id = None;
            }
        });
        model.meta.update(|m| {
            m.status = SessionStatus::Idle;
            m.updated_at = now_unix_millis();
            if let Some(cost) = cost {
                m.cost_usd = Some(cost);
            }
            if let Some(tokens) = context_tokens {
                m.context_tokens = Some(tokens);
                m.context_ratio = None;
            }
            if let Some(window) = context_window {
                m.context_window = Some(window);
            }
        });
        if let Some(workspace) = self.workspaces_signal().with_untracked(|list| {
            list.iter().copied().find(|workspace| {
                workspace
                    .sessions
                    .with_untracked(|sessions| sessions.iter().any(|entry| entry.id == session_id))
            })
        }) {
            self.refresh_git_checkout(workspace);
        }
        if let Some(stored_id) = finished.session_id.clone() {
            let recorded = self.inner.with(|i| {
                if let Some(rt) = i.runtime.get_mut(&session_id) {
                    rt.reducer.set_session_id(stored_id.clone());
                    rt.model
                } else {
                    model
                }
            });
            recorded.meta.update(|m| m.session_id = Some(stored_id));
        }
        if let Some(preview) = model.items.with_untracked(|items| {
            items
                .iter()
                .rev()
                .find_map(|slot| slot.data.with_untracked(crate::state::item_preview))
        }) && model
            .meta
            .with_untracked(|meta| meta.last_message_preview.as_deref() != Some(preview.as_str()))
        {
            model
                .meta
                .update(|meta| meta.last_message_preview = Some(preview));
        }
        // Persist when the session id changes / a new session finishes a turn.
        self.save_state();
        if !finished.is_error {
            self.maybe_refine_title_after_turn(session_id, model);
        }
        let active = self.active_session().map(|s| s.id) == Some(session_id);
        let focused = true;
        if !focused || !active {
            model.attention.set(true);
        }
        let name = model.meta.get_untracked().provider.display_name();
        self.maybe_notify(
            session_id,
            &format!("agent-done-{session_id}"),
            &format!("{name} {}", tr("finished a turn", "已完成本轮")),
            &model.meta.get_untracked().title,
        );
        self.resume_permission_mode_after_turn(session_id, model);
        if finished.is_error {
            self.finish_automation_run_for_session(
                session_id,
                AutomationRunStatus::Failed,
                Some(super::super::automations::automation_turn_error(
                    &finished.result_text,
                )),
            );
        } else {
            self.finish_automation_run_for_session(
                session_id,
                AutomationRunStatus::Succeeded,
                None,
            );
        }
        turn_had_no_usage
    }

    /// Context window precedence: the turn's own report (Claude's
    /// `modelUsage.contextWindow`), the selected/observed model entry, the
    /// provider catalog, then the model's catalog metadata.
    pub(in crate::state) fn resolve_context_window(
        &self,
        model: SessionModel,
        reported: Option<u64>,
    ) -> Option<u64> {
        if let Some(window) = reported.filter(|window| *window > 0) {
            return Some(window);
        }
        let meta = model.meta.get_untracked();
        if let Some(window) = meta
            .model
            .as_ref()
            .and_then(|selected| selected.context_window)
            .filter(|window| *window > 0)
        {
            return Some(window);
        }
        let selected = meta.model.as_ref().map(ModelInfo::key);
        let by_catalog = model.models.with_untracked(|catalog| {
            catalog
                .iter()
                .find(|entry| {
                    selected.as_deref() == Some(entry.key().as_str())
                        || meta
                            .model
                            .as_ref()
                            .is_some_and(|current| current.id == entry.id)
                })
                .and_then(|entry| entry.context_window)
        });
        by_catalog.filter(|window| *window > 0)
    }

    /// Record streamed output text for the live token-speed estimate.
    pub(super) fn record_stream_chunk(
        &self,
        session_id: SessionId,
        model: SessionModel,
        chars: u64,
        delta: bool,
    ) {
        if chars == 0 {
            return;
        }
        let now = Instant::now();
        let live = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&session_id)?;
            if !delta && rt.turn_metrics.streamed_chars > 0 {
                return None;
            }
            let metrics = &mut rt.turn_metrics;
            if let Some(last) = metrics.last_delta_at {
                let gap_ms = now.duration_since(last).as_secs_f64() * 1000.0;
                if gap_ms <= 1500.0 {
                    metrics.active_ms += gap_ms;
                }
            }
            metrics.last_delta_at = Some(now);
            metrics.streamed_chars = metrics.streamed_chars.saturating_add(chars);
            let tokens = ((metrics.streamed_chars as f64) / 4.0).max(1.0);
            let tps = (metrics.active_ms >= 50.0).then_some(tokens / (metrics.active_ms / 1000.0));
            Some((tokens.round() as u64, metrics.active_ms.round() as u64, tps))
        });
        if let Some((tokens, active_ms, tps)) = live {
            model.stats.update(|stats| {
                stats.live_output_tokens = Some(tokens);
                stats.live_active_ms = Some(active_ms);
                stats.live_speed_tps = tps;
            });
        }
    }

    /// Turn the streamed metrics of a finishing turn into token speed.
    pub(super) fn take_finished_metrics(
        &self,
        session_id: SessionId,
        finished: &TurnFinished,
    ) -> Option<FinishedTurnMetrics> {
        let (metrics, started_at) = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&session_id)?;
            let metrics = std::mem::take(&mut rt.turn_metrics);
            let started_at = rt.turn_started_at.take();
            Some((metrics, started_at))
        })?;
        let estimated = ((metrics.streamed_chars as f64) / 4.0).ceil() as u64;
        let output_tokens = if finished.usage.output_tokens > 0 {
            finished.usage.output_tokens
        } else {
            estimated
        };
        let fallback_ms = finished
            .duration_ms
            .or_else(|| started_at.map(|started| started.elapsed().as_millis() as u64))
            .unwrap_or(0);
        let generation_ms = if metrics.active_ms >= 50.0 {
            metrics.active_ms.round() as u64
        } else {
            fallback_ms
        };
        let speed_tps = (generation_ms > 0 && output_tokens > 0)
            .then_some(output_tokens as f64 / (generation_ms as f64 / 1000.0));
        Some(FinishedTurnMetrics {
            output_tokens,
            generation_ms,
            speed_tps,
        })
    }

    pub(in crate::state) fn clear_live_speed(&self, session_id: SessionId, model: SessionModel) {
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get_mut(&session_id) {
                rt.turn_metrics = TurnMetrics::default();
                rt.turn_started_at = None;
            }
        });
        model.stats.update(|stats| {
            stats.live_output_tokens = None;
            stats.live_active_ms = None;
            stats.live_speed_tps = None;
        });
    }
}
