//! Agents settings tab state and commands.

use nsh_core::element::computed;
use nsh_core::prelude::*;

use super::store;
use crate::agent::events::PermissionMode;
use crate::agent::provider::{self, LaunchConfig, ProviderKind};
use crate::i18n::chinese;
use crate::state::{AgentStatus, InstallError, InstallPhase, Store, can_install};

/// One permission mode choice.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PermissionChoice {
    /// Stored mode name.
    pub value: String,
    /// Label in the interface language.
    pub label: String,
    /// What the mode allows.
    pub description: String,
    /// The mode skips approvals.
    pub danger: bool,
}

/// One thinking-level choice.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct EffortLevel {
    /// Stored level id.
    pub value: String,
    /// Label in the interface language.
    pub label: String,
}

/// One local agent row.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AgentRow {
    /// Stable provider id.
    pub kind: String,
    /// Display name.
    pub name: String,
    /// Monochrome SVG mark.
    pub icon: String,
    /// Detected version.
    pub version: Option<String>,
    /// A command is installed or configured.
    pub available: bool,
    /// Available and not disabled.
    pub enabled: bool,
    /// A custom launch command is set.
    pub custom: bool,
    /// `idle`, `installing`, `cancelling`, `detecting`, `failed` or `installed`.
    pub phase: String,
    /// Install failure code when `phase` is `failed`.
    pub error: Option<String>,
    /// Peno can install this agent.
    pub can_install: bool,
    /// Custom launch command.
    pub command: String,
    /// Detected command path, or the default command name.
    pub detected_command: String,
    /// Extra launch arguments.
    pub arguments: String,
    /// Environment overrides.
    pub env: String,
    /// Selected thinking level; empty for the default.
    pub effort: String,
    /// Label of `effort`.
    pub effort_label: String,
    /// Thinking levels, without the default.
    pub effort_options: Vec<EffortLevel>,
    /// Where Peno installs the command.
    pub install_path: String,
    /// Package or release the install comes from.
    pub install_source: Option<String>,
    /// Command that signs in after an install.
    pub sign_in_command: String,
    /// Official install guide URL.
    pub install_guide: String,
    /// The model list is refreshing.
    pub models_loading: bool,
    /// The model list was loaded.
    pub models_loaded: bool,
    /// Number of known models.
    pub model_count: u32,
    /// Last model refresh error.
    pub model_error: Option<String>,
}

/// What the Agents tab shows.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AgentsState {
    /// At least one agent can start a session.
    pub has_agent: bool,
    /// At least one agent has a command.
    pub has_command: bool,
    /// Every agent has a command.
    pub all_commands: bool,
    /// Provider id used by new sessions.
    pub default_agent: String,
    /// Default permission mode of `default_agent`.
    pub permission: String,
    /// Permission modes of `default_agent`.
    pub permissions: Vec<PermissionChoice>,
    /// New sessions reuse the last selection.
    pub remember_last_used: bool,
    /// Local agents in detection order.
    pub agents: Vec<AgentRow>,
}

fn install_path(kind: ProviderKind) -> String {
    let path = kind.install_relative_path();
    if cfg!(windows) {
        format!(r"$HOME\{path}")
    } else {
        format!("~/{path}")
    }
}

fn sign_in_command(kind: ProviderKind) -> String {
    let path = install_path(kind);
    #[cfg(windows)]
    let path = format!(r#"& "{path}""#);
    format!("{path}{}", kind.sign_in_args())
}

fn error_code(error: InstallError) -> &'static str {
    match error {
        InstallError::NodeMissing => "nodeMissing",
        InstallError::NodeVersion => "nodeVersion",
        InstallError::Verification => "verification",
        InstallError::Network => "network",
        InstallError::Permission => "permission",
        InstallError::Conflict => "conflict",
        InstallError::NotDetected => "notDetected",
        InstallError::Rescan => "rescan",
        InstallError::Failed => "failed",
    }
}

fn agent_row(store: Store, status: &AgentStatus) -> AgentRow {
    let kind = status.kind;
    let config = store
        .agent_launch_signal()
        .with(|launches| launches.get(&kind).cloned().unwrap_or_default());
    let custom = LaunchConfig::has_command(&config);
    let available = status.installed || custom;
    let (phase, error) = match store.install_phase(kind).get() {
        InstallPhase::Idle => ("idle", None),
        InstallPhase::Installing => ("installing", None),
        InstallPhase::Cancelling => ("cancelling", None),
        InstallPhase::Detecting => ("detecting", None),
        InstallPhase::Failed(error) => ("failed", Some(error_code(error).to_owned())),
        InstallPhase::Installed => ("installed", None),
    };
    let catalog = store.agent_model_catalog(kind);
    let effort_label = if config.effort.is_empty() {
        crate::i18n::tr("Default", "默认")
    } else {
        peno_chat_presentation::effort_label(&config.effort, None, chinese())
    };
    AgentRow {
        kind: kind.as_str().to_owned(),
        name: kind.display_name().to_owned(),
        icon: peno_provider_icons::svg(kind.as_str())
            .expect("every ProviderKind has a bundled provider icon")
            .to_owned(),
        version: status.version.clone(),
        available,
        enabled: available && status.enabled,
        custom,
        phase: phase.to_owned(),
        error,
        can_install: can_install(kind),
        detected_command: status
            .path
            .clone()
            .unwrap_or_else(|| kind.command().to_owned()),
        effort_options: store
            .agent_launch_effort_options(kind)
            .into_iter()
            .map(|option| EffortLevel {
                label: peno_chat_presentation::effort_label(&option.id, None, chinese()),
                value: option.id,
            })
            .collect(),
        effort_label,
        command: config.command,
        arguments: config.arguments,
        env: config.env,
        effort: config.effort,
        install_path: install_path(kind),
        install_source: can_install(kind).then(|| match kind.native_release() {
            Some(release) => release.source().to_owned(),
            None => format!("npm · {}", kind.npm_package().unwrap_or_default()),
        }),
        sign_in_command: sign_in_command(kind),
        install_guide: kind.install_guide().to_owned(),
        models_loading: catalog.loading,
        models_loaded: catalog.loaded,
        model_count: u32::try_from(catalog.models.len()).unwrap_or(u32::MAX),
        model_error: catalog.last_error,
    }
}

fn permission_choice(mode: PermissionMode) -> PermissionChoice {
    PermissionChoice {
        value: mode.as_str().to_owned(),
        label: peno_chat_presentation::permission_mode_label(mode.as_str(), chinese()),
        description: peno_chat_presentation::permission_mode_description(mode.as_str(), chinese()),
        danger: mode == PermissionMode::FullAccess,
    }
}

fn agents_state(store: Store) -> AgentsState {
    let statuses = store.agents_signal().get();
    let default = store.effective_default_agent();
    AgentsState {
        has_agent: statuses.iter().any(|s| store.is_status_selectable(s)),
        has_command: statuses.iter().any(|s| store.has_agent_command(s)),
        all_commands: statuses.iter().all(|s| store.has_agent_command(s)),
        default_agent: default.as_str().to_owned(),
        permission: store
            .default_permission_mode_for(default)
            .as_str()
            .to_owned(),
        permissions: provider::provider(default)
            .permission_modes()
            .iter()
            .copied()
            .map(permission_choice)
            .collect(),
        remember_last_used: store.remember_last_used_signal().get(),
        agents: statuses.iter().map(|s| agent_row(store, s)).collect(),
    }
}

/// Runs `command` for a known provider id; unknown ids are ignored.
fn with_kind(kind: &str, command: impl FnOnce(Store, ProviderKind)) {
    if let Some(kind) = ProviderKind::from_name(kind) {
        command(store(), kind);
    }
}

/// Agents tab state and commands.
#[module]
pub struct Agents;

#[module]
impl Agents {
    /// The tab's live state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<AgentsState> {
        let store = store();
        computed(move || agents_state(store))
    }

    /// Detects local agents again.
    pub fn rescan(_cx: &mut ModuleCx) {
        store().refresh_agents();
    }

    /// Sets whether new sessions reuse the last selection.
    pub fn set_remember_last_used(next: bool, _cx: &mut ModuleCx) {
        store().set_remember_last_used(next);
    }

    /// Sets the default permission mode of one agent.
    pub fn set_permission_mode(kind: String, mode: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| {
            if let Some(mode) = PermissionMode::from_name(&mode) {
                store.set_default_permission_mode(kind, mode);
            }
        });
    }

    /// Enables or disables an available agent.
    pub fn set_enabled(kind: String, enabled: bool, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| store.set_agent_enabled(kind, enabled));
    }

    /// Saves one launch override: `command`, `args`, `env` or `effort`.
    pub fn set_launch(kind: String, field: String, value: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| match field.as_str() {
            "command" => store.set_agent_launch_command(kind, value),
            "args" => store.set_agent_launch_arguments(kind, value),
            "env" => store.set_agent_launch_env(kind, value),
            "effort" => store.set_agent_launch_effort(kind, value),
            _ => {}
        });
    }

    /// Loads the model list once.
    pub fn ensure_models(kind: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| store.ensure_agent_models_loaded(kind));
    }

    /// Probes the model list again.
    pub fn refresh_models(kind: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| store.refresh_agent_models(kind));
    }

    /// Installs an agent.
    pub fn install(kind: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| store.install_agent(kind));
    }

    /// Cancels a running install.
    pub fn cancel_install(kind: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| store.cancel_install(kind));
    }

    /// Hides the sign-in instructions shown after an install.
    pub fn dismiss_sign_in(kind: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| {
            store.install_phase(kind).set(InstallPhase::Idle);
        });
    }
}
