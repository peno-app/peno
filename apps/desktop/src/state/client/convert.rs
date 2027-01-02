use super::*;

pub(super) fn convert_status(status: peno_daemon_api::state::SessionStatus) -> SessionStatus {
    match status {
        peno_daemon_api::state::SessionStatus::Idle => SessionStatus::Idle,
        peno_daemon_api::state::SessionStatus::Running => SessionStatus::Running,
        peno_daemon_api::state::SessionStatus::WaitingPermission => {
            SessionStatus::WaitingPermission
        }
    }
}

pub(super) fn convert_title_source(source: peno_daemon_api::state::TitleSource) -> TitleSource {
    match source {
        peno_daemon_api::state::TitleSource::Default => TitleSource::Default,
        peno_daemon_api::state::TitleSource::Auto => TitleSource::Auto,
        peno_daemon_api::state::TitleSource::User => TitleSource::User,
    }
}

pub(super) fn convert_title_stage(stage: peno_daemon_api::state::TitleStage) -> TitleStage {
    match stage {
        peno_daemon_api::state::TitleStage::Seed => TitleStage::Seed,
        peno_daemon_api::state::TitleStage::Refined => TitleStage::Refined,
    }
}

pub(super) fn convert_meta(meta: peno_daemon_api::state::SessionMeta) -> SessionMeta {
    SessionMeta {
        title: meta.title,
        title_source: convert_title_source(meta.title_source),
        title_stage: convert_title_stage(meta.title_stage),
        status: convert_status(meta.status),
        provider: meta.provider,
        session_id: meta.session_id,
        started: meta.started,
        draft: meta.draft,
        model: meta.model,
        permission_mode: meta.permission_mode,
        cost_usd: meta.cost_usd,
        context_tokens: meta.context_tokens,
        context_window: meta.context_window,
        context_ratio: meta.context_ratio,
        updated_at: meta.updated_at,
        pinned: meta.pinned,
        archived: meta.archived,
        automation_id: meta.automation_id,
        bot_id: meta.bot_id,
        bot_home: meta.bot_home,
    }
}

pub(super) fn convert_stats(stats: peno_daemon_api::state::SessionStats) -> SessionStats {
    SessionStats {
        turns: stats.turns,
        input_tokens: stats.input_tokens,
        output_tokens: stats.output_tokens,
        cache_read_tokens: stats.cache_read_tokens,
        cache_creation_tokens: stats.cache_creation_tokens,
        generation_ms: stats.generation_ms,
        last_output_tokens: stats.last_output_tokens,
        last_generation_ms: stats.last_generation_ms,
        last_speed_tps: stats.last_speed_tps,
        peak_speed_tps: stats.peak_speed_tps,
        live_output_tokens: stats.live_output_tokens,
        live_active_ms: stats.live_active_ms,
        live_speed_tps: stats.live_speed_tps,
    }
}

pub(super) fn convert_agent_status(status: peno_daemon_api::state::AgentStatus) -> AgentStatus {
    AgentStatus {
        kind: status.kind,
        installed: status.installed,
        path: status.path,
        enabled: status.enabled,
        version: status.version,
    }
}

pub(super) fn convert_catalog(
    catalog: peno_daemon_api::state::AgentModelCatalog,
) -> AgentModelCatalog {
    AgentModelCatalog {
        models: catalog.models,
        efforts: catalog.efforts,
        effort_config_id: catalog.effort_config_id,
        effort_selected: catalog.effort_selected,
        effort_allow_default: catalog.effort_allow_default,
        model_efforts: catalog.model_efforts,
        loaded: catalog.loaded,
        loading: catalog.loading,
        fetched_at: catalog.fetched_at,
        input_stamp: catalog.input_stamp,
        cli_version: catalog.cli_version,
        failed_at: catalog.failed_at,
        last_attempt_at: catalog.last_attempt_at,
        last_error: catalog.last_error,
        consecutive_failures: catalog.consecutive_failures,
        next_retry_at: catalog.next_retry_at,
        probe_generation: catalog.probe_generation,
    }
}

pub(super) fn convert_checkout(checkout: peno_daemon_api::state::GitCheckout) -> GitCheckout {
    match checkout {
        peno_daemon_api::state::GitCheckout::Branch(name) => GitCheckout::Branch(name),
        peno_daemon_api::state::GitCheckout::Detached(short) => GitCheckout::Detached(short),
    }
}

pub(super) fn convert_serde<T: serde::Serialize, U: for<'de> serde::Deserialize<'de>>(
    value: T,
) -> U {
    serde_json::from_value(serde_json::to_value(value).expect("serialize daemon snapshot value"))
        .expect("deserialize client snapshot value")
}

pub(super) fn convert_item_data(data: DaemonTimelineItemData, base: Instant) -> ItemData {
    match data {
        DaemonTimelineItemData::User { text, attachments } => ItemData::User { text, attachments },
        DaemonTimelineItemData::Assistant { text, streaming } => {
            ItemData::Assistant { text, streaming }
        }
        DaemonTimelineItemData::Thinking {
            text,
            streaming,
            started_ago_ms,
            duration_ms,
        } => ItemData::Thinking {
            text,
            streaming,
            started_at: started_ago_ms.map(|ms| base - Duration::from_millis(ms)),
            duration_ms,
        },
        DaemonTimelineItemData::Tool(tool) => ItemData::Tool(tool),
        DaemonTimelineItemData::Notice { text, tone } => ItemData::Notice { text, tone },
        DaemonTimelineItemData::TurnResult(summary) => ItemData::TurnResult(summary),
        DaemonTimelineItemData::ModelSwitch { from, to } => ItemData::ModelSwitch { from, to },
    }
}
