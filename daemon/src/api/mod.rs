//! Transport-agnostic command dispatcher shared by the local desktop transport
//! and the relay link. The daemon owns a headless `Store`; this module maps
//! method-style calls to its operations and returns JSON results.

pub mod engine;

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::agent::events::{ModelInfo, PermissionMode};
use crate::agent::provider::ProviderKind;
use crate::i18n::LanguagePreference;
use crate::state::ThemePreference;
use crate::state::composer::ComposerDraft;
use crate::state::skills::{self, AgentSkill};
use crate::state::{
    AutomationInput, BotInput, BranchBlocker, BranchEnvironment, BranchSwitchError, BranchTarget,
    FollowUpBehavior, PermissionDecision, SendMode, SessionId, SessionModel, Store, WorkspaceId,
    WorkspaceModel, composer,
};

fn arg<T: for<'de> serde::Deserialize<'de>>(args: &Value, key: &str) -> Result<T, String> {
    let value = args
        .get(key)
        .cloned()
        .ok_or_else(|| format!("missing argument `{key}`"))?;
    serde_json::from_value(value).map_err(|error| format!("invalid argument `{key}`: {error}"))
}

fn opt_arg<T: for<'de> serde::Deserialize<'de>>(
    args: &Value,
    key: &str,
) -> Result<Option<T>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => serde_json::from_value(value.clone())
            .map(Some)
            .map_err(|error| format!("invalid argument `{key}`: {error}")),
    }
}

fn workspace(store: &Store, args: &Value) -> Result<WorkspaceModel, String> {
    let id: WorkspaceId = arg(args, "workspace")?;
    store
        .workspace_by_id(id)
        .ok_or_else(|| format!("unknown workspace {id}"))
}

fn session(store: &Store, args: &Value) -> Result<SessionModel, String> {
    let id: SessionId = arg(args, "session")?;
    store
        .session_model(id)
        .ok_or_else(|| format!("unknown session {id}"))
}

fn ok() -> Result<Value, String> {
    Ok(Value::Null)
}

fn to_value<T: serde::Serialize>(value: T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|error| error.to_string())
}

/// Blocking work that can run on `spawn_blocking` without touching thread-local
/// daemon signals. Results are applied back on the engine thread.
pub enum BlockingWork {
    BranchEnvironment {
        path: PathBuf,
    },
    SwitchBranch {
        workspace: WorkspaceId,
        path: PathBuf,
        target: BranchTarget,
    },
    WorkspaceFiles {
        path: PathBuf,
    },
    SearchWorkspaceFiles {
        path: PathBuf,
        query: String,
    },
    AgentSkills {
        path: PathBuf,
        kind: ProviderKind,
    },
    WorkspaceIconFromGithub {
        workspace: WorkspaceId,
        owner: String,
        proxy: Option<crate::proxy::ProxyConfig>,
    },
}

pub enum BlockingResult {
    BranchEnvironment(Result<BranchEnvironment, String>),
    SwitchBranch {
        workspace: WorkspaceId,
        result: Result<(), BranchSwitchError>,
    },
    WorkspaceFiles {
        path: PathBuf,
        files: Vec<String>,
    },
    SearchWorkspaceFiles {
        path: PathBuf,
        query: String,
        files: Vec<String>,
    },
    AgentSkills {
        path: PathBuf,
        kind: ProviderKind,
        skills: Vec<AgentSkill>,
    },
    WorkspaceIconFromGithub {
        workspace: WorkspaceId,
        result: Result<Vec<u8>, String>,
    },
    Failed(String),
}

pub enum BlockingPlan {
    Immediate(Result<Value, String>),
    Spawn(BlockingWork),
}

/// Ask whether `method` can avoid blocking the engine thread. Cache hits and
/// validation failures still resolve synchronously; process/FS work is handed
/// to [`run_blocking`].
pub fn prepare_blocking(store: &Store, method: &str, args: &Value) -> Option<BlockingPlan> {
    let args = if args.is_null() {
        json!({})
    } else {
        args.clone()
    };
    match method {
        "load_branch_environment" => Some(match workspace(store, &args) {
            Ok(workspace) => BlockingPlan::Spawn(BlockingWork::BranchEnvironment {
                path: PathBuf::from(workspace.path.get_untracked().as_ref()),
            }),
            Err(error) => BlockingPlan::Immediate(Err(error)),
        }),
        "switch_branch" => Some(
            match (
                workspace(store, &args),
                arg::<BranchTarget>(&args, "target"),
            ) {
                (Ok(workspace), Ok(target)) => {
                    if store.workspace_has_running_agent(workspace) {
                        BlockingPlan::Immediate(to_value(BranchSwitchError::Blocked(
                            BranchBlocker::AgentRunning,
                        )))
                    } else {
                        BlockingPlan::Spawn(BlockingWork::SwitchBranch {
                            workspace: workspace.id,
                            path: PathBuf::from(workspace.path.get_untracked().as_ref()),
                            target,
                        })
                    }
                }
                (Err(error), _) | (_, Err(error)) => BlockingPlan::Immediate(Err(error)),
            },
        ),
        "workspace_files" => Some(match workspace(store, &args) {
            Ok(workspace) => {
                let path = PathBuf::from(workspace.path.get_untracked().as_ref());
                match store.cached_workspace_files(&path) {
                    Some(files) => BlockingPlan::Immediate(to_value(files)),
                    None => BlockingPlan::Spawn(BlockingWork::WorkspaceFiles { path }),
                }
            }
            Err(error) => BlockingPlan::Immediate(Err(error)),
        }),
        "search_workspace_files" => Some(
            match (workspace(store, &args), arg::<String>(&args, "query")) {
                (Ok(workspace), Ok(query)) => {
                    let path = PathBuf::from(workspace.path.get_untracked().as_ref());
                    match store.cached_workspace_files(&path) {
                        Some(files) => BlockingPlan::Immediate(to_value(
                            composer::mention_candidates(&files, &query),
                        )),
                        None => {
                            BlockingPlan::Spawn(BlockingWork::SearchWorkspaceFiles { path, query })
                        }
                    }
                }
                (Err(error), _) | (_, Err(error)) => BlockingPlan::Immediate(Err(error)),
            },
        ),
        "agent_skills" => Some(
            match (
                workspace(store, &args),
                arg::<ProviderKind>(&args, "provider"),
            ) {
                (Ok(workspace), Ok(kind)) => {
                    let path = PathBuf::from(workspace.path.get_untracked().as_ref());
                    match store.cached_agent_skills(&path, kind) {
                        Some(found) => BlockingPlan::Immediate(to_value(found)),
                        None => BlockingPlan::Spawn(BlockingWork::AgentSkills { path, kind }),
                    }
                }
                (Err(error), _) | (_, Err(error)) => BlockingPlan::Immediate(Err(error)),
            },
        ),
        "refresh_workspace_icon_from_github" => Some(match workspace(store, &args) {
            Ok(workspace) => match store.workspace_github_owner(workspace.id) {
                Some(owner) => BlockingPlan::Spawn(BlockingWork::WorkspaceIconFromGithub {
                    workspace: workspace.id,
                    owner,
                    proxy: store.proxy_config(),
                }),
                None => BlockingPlan::Immediate(to_value(false)),
            },
            Err(error) => BlockingPlan::Immediate(Err(error)),
        }),
        _ => None,
    }
}

/// Execute prepared blocking work on a worker thread.
pub fn run_blocking(work: BlockingWork) -> BlockingResult {
    match work {
        BlockingWork::BranchEnvironment { path } => {
            BlockingResult::BranchEnvironment(crate::state::load_branch_environment(&path))
        }
        BlockingWork::SwitchBranch {
            workspace,
            path,
            target,
        } => BlockingResult::SwitchBranch {
            workspace,
            result: crate::state::switch_branch(&path, &target),
        },
        BlockingWork::WorkspaceFiles { path } => {
            let files = composer::collect_workspace_files(&path, composer::workspace_file_limit());
            BlockingResult::WorkspaceFiles { path, files }
        }
        BlockingWork::SearchWorkspaceFiles { path, query } => {
            let files = composer::collect_workspace_files(&path, composer::workspace_file_limit());
            BlockingResult::SearchWorkspaceFiles { path, query, files }
        }
        BlockingWork::AgentSkills { path, kind } => {
            let found = skills::discover_skills(&path, kind);
            BlockingResult::AgentSkills {
                path,
                kind,
                skills: found,
            }
        }
        BlockingWork::WorkspaceIconFromGithub {
            workspace,
            owner,
            proxy,
        } => BlockingResult::WorkspaceIconFromGithub {
            workspace,
            result: crate::state::fetch_github_avatar(&owner, proxy),
        },
    }
}

/// Apply a blocking result's cache updates and git checkout refresh on the
/// engine thread, then serialize the RPC result.
pub fn finish_blocking(store: &Store, result: BlockingResult) -> Result<Value, String> {
    match result {
        BlockingResult::BranchEnvironment(result) => match result {
            Ok(environment) => to_value(environment),
            Err(error) => Err(error),
        },
        BlockingResult::SwitchBranch { workspace, result } => {
            if let Some(workspace) = store.workspace_by_id(workspace) {
                store.refresh_git_checkout(workspace);
            }
            match result {
                Ok(()) => ok(),
                Err(error) => to_value(error),
            }
        }
        BlockingResult::WorkspaceFiles { path, files } => {
            let value = to_value(files.clone());
            store.cache_workspace_files_at(path, files);
            value
        }
        BlockingResult::SearchWorkspaceFiles { path, query, files } => {
            let value = to_value(composer::mention_candidates(&files, &query));
            store.cache_workspace_files_at(path, files);
            value
        }
        BlockingResult::AgentSkills { path, kind, skills } => {
            let value = to_value(skills.clone());
            store.cache_agent_skills_at(path, kind, skills);
            value
        }
        BlockingResult::WorkspaceIconFromGithub { workspace, result } => match result {
            Ok(bytes) => {
                store.set_workspace_icon_from_bytes(workspace, &bytes, "png")?;
                to_value(true)
            }
            Err(error) => Err(error),
        },
        BlockingResult::Failed(error) => Err(error),
    }
}

/// Execute one state call. Unknown methods return an error rather than
/// panicking so a misbehaving client cannot take the daemon down.
pub fn dispatch(store: &Store, method: &str, args: Value) -> Result<Value, String> {
    let args = if args.is_null() { json!({}) } else { args };
    match method {
        // Workspaces
        "add_workspace" => {
            let path: String = arg(&args, "path")?;
            to_value(store.add_workspace(std::path::PathBuf::from(path)))
        }
        "rename_workspace" => {
            let workspace = workspace(store, &args)?;
            let name: Option<String> = opt_arg(&args, "name")?;
            store.rename_workspace(workspace.id, name);
            ok()
        }
        "remove_workspace" => {
            let workspace = workspace(store, &args)?;
            store.remove_workspace(workspace.id);
            ok()
        }
        "set_workspace_collapsed" => {
            let workspace = workspace(store, &args)?;
            let collapsed: bool = arg(&args, "collapsed")?;
            store.set_workspace_collapsed(workspace.id, collapsed);
            ok()
        }
        "set_all_workspaces_collapsed" => {
            let collapsed: bool = arg(&args, "collapsed")?;
            store.set_all_workspaces_collapsed(collapsed);
            ok()
        }
        "set_workspace_icon_builtin" => {
            let workspace = workspace(store, &args)?;
            let icon: String = arg(&args, "icon")?;
            store.set_workspace_icon_builtin(workspace.id, &icon);
            ok()
        }
        "set_workspace_icon_from_file" => {
            let workspace = workspace(store, &args)?;
            let path: String = arg(&args, "path")?;
            store.set_workspace_icon_from_file(workspace.id, std::path::Path::new(&path))?;
            ok()
        }
        "clear_workspace_icon" => {
            let workspace = workspace(store, &args)?;
            store.clear_workspace_icon(workspace.id);
            ok()
        }
        "refresh_git_checkout" => {
            let workspace = workspace(store, &args)?;
            store.refresh_git_checkout(workspace);
            ok()
        }
        "load_branch_environment" => {
            let workspace = workspace(store, &args)?;
            to_value(store.branch_environment(workspace)?)
        }
        "switch_branch" => {
            let workspace = workspace(store, &args)?;
            let target: BranchTarget = arg(&args, "target")?;
            match store.switch_git_branch(workspace, &target) {
                Ok(()) => ok(),
                Err(error) => to_value(error),
            }
        }
        "refresh_workspace_icon_from_github" => {
            let workspace = workspace(store, &args)?;
            let Some(owner) = store.workspace_github_owner(workspace.id) else {
                return to_value(false);
            };
            let proxy = store.proxy_config();
            let bytes = crate::state::fetch_github_avatar(&owner, proxy)?;
            store.set_workspace_icon_from_bytes(workspace.id, &bytes, "png")?;
            to_value(true)
        }
        "workspace_github_owner" => {
            let workspace = workspace(store, &args)?;
            to_value(store.workspace_github_owner(workspace.id))
        }
        "workspace_files" => {
            let workspace = workspace(store, &args)?;
            to_value(store.workspace_files(workspace))
        }
        "search_workspace_files" => {
            let workspace = workspace(store, &args)?;
            let query: String = arg(&args, "query")?;
            to_value(store.search_workspace_files(workspace, &query))
        }
        "agent_skills" => {
            let workspace = workspace(store, &args)?;
            let kind: ProviderKind = arg(&args, "provider")?;
            to_value(store.agent_skills(workspace, kind))
        }
        "workspace_has_running_agent" => {
            let workspace = workspace(store, &args)?;
            to_value(store.workspace_has_running_agent(workspace))
        }
        "any_workspace_expanded" => to_value(store.any_workspace_expanded()),

        // Sessions and chat
        "new_session" => {
            store.new_session();
            ok()
        }
        "new_session_in_workspace" => {
            let workspace = workspace(store, &args)?;
            store.new_session_in_workspace(workspace);
            ok()
        }
        "select_in_workspace" => {
            let workspace = workspace(store, &args)?;
            let session = session(store, &args)?;
            store.select_in_workspace(workspace, session.id);
            ok()
        }
        "focus_session" => {
            let session: SessionId = arg(&args, "session")?;
            to_value(store.focus_session(session))
        }
        "delete_session_in" => {
            let workspace = workspace(store, &args)?;
            let session = session(store, &args)?;
            store.delete_session_in(workspace, session.id);
            ok()
        }
        "rename_session" => {
            let workspace = workspace(store, &args)?;
            let session = session(store, &args)?;
            let title: String = arg(&args, "title")?;
            store.rename_session(workspace, session.id, title);
            ok()
        }
        "regenerate_session_title" => {
            let workspace = workspace(store, &args)?;
            let session = session(store, &args)?;
            to_value(store.regenerate_session_title(workspace, session.id))
        }
        "set_session_pinned" => {
            let workspace = workspace(store, &args)?;
            let session = session(store, &args)?;
            let pinned: bool = arg(&args, "pinned")?;
            store.set_session_pinned(workspace, session.id, pinned);
            ok()
        }
        "set_session_archived" => {
            let workspace = workspace(store, &args)?;
            let session = session(store, &args)?;
            let archived: bool = arg(&args, "archived")?;
            store.set_session_archived(workspace, session.id, archived);
            ok()
        }
        "ensure_history_loaded" => {
            let session = session(store, &args)?;
            store.ensure_history_loaded(session.id);
            ok()
        }
        "session_cwd" => {
            let session = session(store, &args)?;
            to_value(
                store
                    .session_cwd(session.id)
                    .map(|path| path.to_string_lossy().into_owned()),
            )
        }
        "set_draft" => {
            let session = session(store, &args)?;
            let draft: ComposerDraft = arg(&args, "draft")?;
            session.draft.set(draft);
            ok()
        }
        "send_composer" => {
            let draft: ComposerDraft = arg(&args, "draft")?;
            let mode: SendMode = opt_arg(&args, "mode")?.unwrap_or_default();
            let outcome = send_composer(store, draft, mode);
            to_value(outcome)
        }
        "send_message" => {
            let session = session(store, &args)?;
            let text: String = arg(&args, "text")?;
            to_value(store.send_message(session.id, &text))
        }
        "queue_message" => {
            let session = session(store, &args)?;
            let text: String = arg(&args, "text")?;
            to_value(store.queue_message(session.id, &text))
        }
        "withdraw_queued" => {
            let session = session(store, &args)?;
            let id: u64 = arg(&args, "id")?;
            to_value(store.withdraw_queued(session.id, id))
        }
        "remove_queued" => {
            let session = session(store, &args)?;
            let id: u64 = arg(&args, "id")?;
            to_value(store.remove_queued(session.id, id))
        }
        "promote_queued" => {
            let session = session(store, &args)?;
            let id: u64 = arg(&args, "id")?;
            to_value(store.promote_queued(session.id, id))
        }
        "resume_queue" => {
            let session = session(store, &args)?;
            to_value(store.resume_queue(session.id))
        }
        "set_follow_up_behavior" => {
            let behavior: String = arg(&args, "behavior")?;
            let behavior = FollowUpBehavior::from_name(&behavior)
                .ok_or_else(|| format!("unknown follow-up behavior `{behavior}`"))?;
            store.set_follow_up_behavior(behavior);
            ok()
        }
        "stop_active" => {
            store.stop_active();
            ok()
        }
        "stop_session" => {
            let session = session(store, &args)?;
            store.stop_session(session.id);
            ok()
        }
        "respond_permission" => {
            let session = session(store, &args)?;
            let decision: String = arg(&args, "decision")?;
            let decision = match decision.as_str() {
                "allow_once" => PermissionDecision::AllowOnce,
                "allow_always" => PermissionDecision::AllowAlways,
                "deny" => PermissionDecision::Deny,
                "select" => {
                    let options = match args.get("options") {
                        Some(Value::Array(items)) => items
                            .iter()
                            .map(|item| {
                                item.as_str().map(str::to_owned).ok_or_else(|| {
                                    "invalid argument `options`: expected strings".to_owned()
                                })
                            })
                            .collect::<Result<Vec<_>, _>>()?,
                        Some(Value::String(option)) => vec![option.clone()],
                        Some(_) => {
                            return Err(
                                "invalid argument `options`: expected a string array".to_owned()
                            );
                        }
                        None => return Err("missing argument `options`".to_owned()),
                    };
                    PermissionDecision::Select(options)
                }
                other => return Err(format!("unknown decision `{other}`")),
            };
            store.respond_permission(session.id, decision);
            ok()
        }
        "set_session_permission_mode" => {
            let session = session(store, &args)?;
            let mode: String = arg(&args, "mode")?;
            let mode = crate::agent::events::PermissionMode::from_name(&mode)
                .ok_or_else(|| format!("unknown permission mode `{mode}`"))?;
            store.set_session_permission_mode(session.id, mode);
            ok()
        }
        "request_session_permission_mode" => {
            let session = session(store, &args)?;
            let mode: String = arg(&args, "mode")?;
            let mode = crate::agent::events::PermissionMode::from_name(&mode)
                .ok_or_else(|| format!("unknown permission mode `{mode}`"))?;
            store.request_session_permission_mode(session.id, mode);
            ok()
        }
        "set_session_model" => {
            let session = session(store, &args)?;
            let chosen: ModelInfo = arg(&args, "model")?;
            store.set_session_model(session.id, chosen);
            ok()
        }
        "set_session_model_effort" => {
            let session = session(store, &args)?;
            let chosen: ModelInfo = arg(&args, "model")?;
            let effort: Option<String> = opt_arg(&args, "effort")?;
            store.set_session_model_effort(session.id, chosen, effort);
            ok()
        }
        "set_session_effort" => {
            let session = session(store, &args)?;
            let effort: Option<String> = opt_arg(&args, "effort")?;
            store.set_session_effort(session.id, effort);
            ok()
        }
        "set_session_provider" => {
            let session = session(store, &args)?;
            let kind: ProviderKind = arg(&args, "provider")?;
            store.set_session_provider(session.id, kind);
            ok()
        }
        "ensure_models_loaded" => {
            let session = session(store, &args)?;
            store.ensure_models_loaded(session.id);
            ok()
        }
        "ensure_agent_models_loaded" => {
            let kind: ProviderKind = arg(&args, "provider")?;
            store.ensure_agent_models_loaded(kind);
            ok()
        }
        "refresh_agent_models" => {
            let kind: ProviderKind = arg(&args, "provider")?;
            let force = opt_arg::<bool>(&args, "force")?.unwrap_or(true);
            store.refresh_agent_models(kind, force);
            ok()
        }
        "ensure_agent_model_efforts_loaded" => {
            let kind: ProviderKind = arg(&args, "provider")?;
            let model: ModelInfo = arg(&args, "model")?;
            store.ensure_agent_model_efforts_loaded(kind, &model);
            ok()
        }

        // Settings and agent detection
        "refresh_agents" => {
            store.refresh_agents();
            ok()
        }
        "toggle_agent" => {
            let kind: ProviderKind = arg(&args, "provider")?;
            store.toggle_agent(kind);
            ok()
        }
        "set_agent_enabled" => {
            let kind: ProviderKind = arg(&args, "provider")?;
            let enabled: bool = arg(&args, "enabled")?;
            store.set_agent_enabled(kind, enabled);
            ok()
        }
        "set_default_agent" => {
            let kind: ProviderKind = arg(&args, "provider")?;
            store.set_default_agent(kind);
            ok()
        }
        "set_default_model" => {
            let kind: ProviderKind = arg(&args, "provider")?;
            let model: Option<ModelInfo> = opt_arg(&args, "model")?;
            store.set_default_model(kind, model);
            ok()
        }
        "set_remember_last_used" => {
            let enabled: bool = arg(&args, "enabled")?;
            store.set_remember_last_used(enabled);
            ok()
        }
        "clear_workspace_selection" => {
            let workspace = workspace(store, &args)?;
            store.clear_workspace_selection(workspace.id);
            ok()
        }
        "set_default_permission_mode" => {
            let kind: ProviderKind = arg(&args, "provider")?;
            let mode_name: String = arg(&args, "mode")?;
            let mode = PermissionMode::from_name(&mode_name)
                .ok_or_else(|| format!("unknown permission mode `{mode_name}`"))?;
            store.set_default_permission_mode(kind, mode);
            ok()
        }
        "set_agent_launch_command" => {
            let kind: ProviderKind = arg(&args, "provider")?;
            let value: String = arg(&args, "value")?;
            store.set_agent_launch_command(kind, value);
            ok()
        }
        "set_agent_launch_arguments" => {
            let kind: ProviderKind = arg(&args, "provider")?;
            let value: String = arg(&args, "value")?;
            store.set_agent_launch_arguments(kind, value);
            ok()
        }
        "set_agent_launch_env" => {
            let kind: ProviderKind = arg(&args, "provider")?;
            let value: String = arg(&args, "value")?;
            store.set_agent_launch_env(kind, value);
            ok()
        }
        "set_agent_launch_effort" => {
            let kind: ProviderKind = arg(&args, "provider")?;
            let value: String = arg(&args, "value")?;
            store.set_agent_launch_effort(kind, value);
            ok()
        }
        "set_theme" => {
            let value: String = arg(&args, "theme")?;
            let theme = ThemePreference::from_name(&value)
                .ok_or_else(|| format!("unknown theme `{value}`"))?;
            store.set_theme(theme);
            ok()
        }
        "set_language" => {
            let value: String = arg(&args, "language")?;
            let language = LanguagePreference::from_name(&value)
                .ok_or_else(|| format!("unknown language `{value}`"))?;
            store.set_language(language);
            ok()
        }
        "set_auto_title_summary" => {
            let enabled: bool = arg(&args, "enabled")?;
            store.set_auto_title_summary(enabled);
            ok()
        }
        "set_prevent_sleep" => {
            let enabled: bool = arg(&args, "enabled")?;
            store.set_prevent_sleep(enabled);
            ok()
        }
        "set_lan_access" => {
            let enabled: bool = arg(&args, "enabled")?;
            store.set_lan_access(enabled);
            ok()
        }
        "set_http_proxy" => {
            let value: String = arg(&args, "value")?;
            store.set_http_proxy(&value)?;
            ok()
        }
        "set_http_proxy_bypass" => {
            let value: String = arg(&args, "value")?;
            store.set_http_proxy_bypass(&value);
            ok()
        }
        "set_sidebar_width" => {
            let width: f32 = arg(&args, "width")?;
            store.set_sidebar_width(width);
            ok()
        }

        // Usage and quotas
        "refresh_quotas" => {
            let provider: Option<ProviderKind> = opt_arg(&args, "provider")?;
            store.request_quota_refresh(provider);
            ok()
        }
        "set_quota_provider_enabled" => {
            let kind: ProviderKind = arg(&args, "provider")?;
            let enabled: bool = arg(&args, "enabled")?;
            store.set_quota_provider_enabled(kind, enabled);
            ok()
        }

        // Automations
        "create_automation" => {
            let input: AutomationInput = arg(&args, "input")?;
            to_value(store.create_automation(input)?)
        }
        "update_automation" => {
            let id: u64 = arg(&args, "id")?;
            let input: AutomationInput = arg(&args, "input")?;
            store.update_automation(id, input)?;
            ok()
        }
        "delete_automation" => {
            let id: u64 = arg(&args, "id")?;
            store.delete_automation(id);
            ok()
        }
        "set_automation_enabled" => {
            let id: u64 = arg(&args, "id")?;
            let enabled: bool = arg(&args, "enabled")?;
            store.set_automation_enabled(id, enabled);
            ok()
        }
        "run_automation_now" => {
            let id: u64 = arg(&args, "id")?;
            to_value(store.run_automation_now(id)?)
        }

        // Bots
        "save_bot" => {
            let id: Option<u64> = opt_arg(&args, "id")?;
            let input: BotInput = arg(&args, "input")?;
            to_value(store.save_bot(id, &input)?)
        }
        "delete_bot" => {
            let id: u64 = arg(&args, "id")?;
            store.delete_bot(id);
            ok()
        }
        "open_bot" => {
            let id: u64 = arg(&args, "id")?;
            to_value(store.open_bot(id))
        }
        "bot_docs" => {
            let id: u64 = arg(&args, "id")?;
            let (soul, memory) = store.bot_docs(id);
            to_value(json!([soul, memory]))
        }
        "suggested_bot_avatar" => to_value(store.suggested_bot_avatar()),

        other => Err(format!("unknown method `{other}`")),
    }
}

fn send_composer(store: &Store, draft: ComposerDraft, mode: SendMode) -> crate::state::SendOutcome {
    let Some(workspace) = store.active_workspace() else {
        return crate::state::SendOutcome::Rejected {
            reason: "workspace".into(),
        };
    };
    let Some(session) = store.active_session() else {
        store.new_session();
        return crate::state::SendOutcome::Rejected {
            reason: "session".into(),
        };
    };
    if draft.is_empty() {
        return crate::state::SendOutcome::Rejected {
            reason: "empty".into(),
        };
    }
    let _ = workspace;
    session.draft.set(draft);
    store.send_composer_with(mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{BranchBlocker, BranchEnvironment, BranchSwitchError, GitCheckout};
    use std::path::Path;

    fn git(dir: &Path, args: &[&str]) {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("spawn git");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn temp_git_repo(tag: &str) -> crate::test_support::TestTemp {
        let dir = crate::test_support::temp_dir(&format!("api-git-{tag}"));
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-b", "main"]);
        git(&dir, &["config", "user.email", "test@example.com"]);
        git(&dir, &["config", "user.name", "Peno Test"]);
        git(&dir, &["config", "commit.gpgsign", "false"]);
        std::fs::write(dir.join("README.md"), "hello\n").unwrap();
        git(&dir, &["add", "README.md"]);
        git(&dir, &["commit", "-m", "init"]);
        dir
    }

    #[tokio::test(flavor = "current_thread")]
    async fn switch_branch_and_load_environment_rpc() {
        let _env_guard = crate::env_overrides::test_lock().await;
        crate::env_overrides::replace(std::collections::HashMap::from([(
            "NSH_CLAUDE_BIN".to_owned(),
            "/nonexistent-peno-test/claude".to_owned(),
        )]));
        let repo = temp_git_repo("switch");
        let data_dir = repo.parent().unwrap().join(format!(
            "{}-state",
            repo.file_name().unwrap().to_string_lossy()
        ));

        tokio::task::LocalSet::new()
            .run_until(async {
                crate::compat::set_data_dir(Some(data_dir.clone()));
                let store = Store::new();
                assert!(store.add_workspace(repo.to_path_buf()));
                let ws = store
                    .workspaces_signal()
                    .get_untracked()
                    .into_iter()
                    .next()
                    .expect("workspace added");
                crate::compat::take_dirty();

                let switched = dispatch(
                    &store,
                    "switch_branch",
                    json!({
                        "workspace": ws.id,
                        "target": { "type": "create", "value": "feature/rpc" }
                    }),
                )
                .unwrap();
                assert_eq!(switched, Value::Null);
                assert_eq!(
                    ws.git.get_untracked(),
                    Some(GitCheckout::Branch("feature/rpc".to_owned()))
                );
                assert!(
                    crate::compat::take_dirty(),
                    "checkout update must dirty snapshots"
                );

                let environment_value = dispatch(
                    &store,
                    "load_branch_environment",
                    json!({ "workspace": ws.id }),
                )
                .unwrap();
                let environment: BranchEnvironment =
                    serde_json::from_value(environment_value).unwrap();
                assert!(environment.branches.contains(&"main".to_owned()));
                assert!(environment.branches.contains(&"feature/rpc".to_owned()));
                assert_eq!(environment.status.dirty_files, 0);

                // Switching to the current branch is a structured AlreadyCurrent result.
                let already = dispatch(
                    &store,
                    "switch_branch",
                    json!({
                        "workspace": ws.id,
                        "target": { "type": "existing", "value": "feature/rpc" }
                    }),
                )
                .unwrap();
                assert_eq!(
                    serde_json::from_value::<BranchSwitchError>(already).unwrap(),
                    BranchSwitchError::AlreadyCurrent
                );

                // Invalid branch names are refused with InvalidName.
                let invalid = dispatch(
                    &store,
                    "switch_branch",
                    json!({
                        "workspace": ws.id,
                        "target": { "type": "create", "value": "bad name" }
                    }),
                )
                .unwrap();
                assert_eq!(
                    serde_json::from_value::<BranchSwitchError>(invalid).unwrap(),
                    BranchSwitchError::InvalidName
                );

                // Dirty worktrees are refused with the dirty blocker.
                std::fs::write(repo.join("scratch.txt"), "dirty\n").unwrap();
                let blocked = dispatch(
                    &store,
                    "switch_branch",
                    json!({
                        "workspace": ws.id,
                        "target": { "type": "existing", "value": "main" }
                    }),
                )
                .unwrap();
                assert_eq!(
                    serde_json::from_value::<BranchSwitchError>(blocked).unwrap(),
                    BranchSwitchError::Blocked(BranchBlocker::Dirty(1))
                );

                // Malformed arguments and unknown workspaces return dispatch errors.
                assert!(dispatch(&store, "switch_branch", json!({ "workspace": ws.id }),).is_err());
                assert!(
                    dispatch(
                        &store,
                        "switch_branch",
                        json!({
                            "workspace": 999_999,
                            "target": { "type": "create", "value": "x" }
                        }),
                    )
                    .is_err()
                );
            })
            .await;

        crate::compat::set_data_dir(None);
        crate::env_overrides::replace(std::collections::HashMap::new());
        let _ = std::fs::remove_dir_all(&repo);
        let _ = std::fs::remove_dir_all(&data_dir);
    }
    #[tokio::test(flavor = "current_thread")]
    async fn workspace_file_scan_runs_as_blocking_work_and_then_hits_cache() {
        let _env_guard = crate::env_overrides::test_lock().await;
        crate::env_overrides::replace(std::collections::HashMap::from([(
            "NSH_CLAUDE_BIN".to_owned(),
            "/nonexistent-peno-test/claude".to_owned(),
        )]));
        let repo = temp_git_repo("unused");
        let dir = repo.child("files");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("README.md"), "hi").unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();

        tokio::task::LocalSet::new()
            .run_until(async {
                let store = Store::new();
                assert!(store.add_workspace(dir.to_path_buf()));
                let workspace = store.workspaces_signal().get_untracked()[0];
                let first = prepare_blocking(
                    &store,
                    "workspace_files",
                    &json!({ "workspace": workspace.id }),
                )
                .expect("blocking method");
                let BlockingPlan::Spawn(work) = first else {
                    panic!("uncached scan must run off the engine thread");
                };
                let result = finish_blocking(&store, run_blocking(work)).unwrap();
                let files: Vec<String> = serde_json::from_value(result).unwrap();
                assert!(files.contains(&"README.md".to_owned()));
                assert!(files.contains(&"src/main.rs".to_owned()));

                let second = prepare_blocking(
                    &store,
                    "workspace_files",
                    &json!({ "workspace": workspace.id }),
                )
                .expect("blocking method");
                let BlockingPlan::Immediate(result) = second else {
                    panic!("cached scan must answer without blocking work");
                };
                assert_eq!(result.unwrap(), json!(files));
                let searched = prepare_blocking(
                    &store,
                    "search_workspace_files",
                    &json!({ "workspace": workspace.id, "query": "main" }),
                )
                .expect("blocking method");
                let BlockingPlan::Immediate(result) = searched else {
                    panic!("search over cached files must stay on the engine thread");
                };
                assert_eq!(result.unwrap(), json!(["src/main.rs"]));
            })
            .await;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
