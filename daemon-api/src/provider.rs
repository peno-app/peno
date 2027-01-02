//! Provider identifiers and launch capabilities shared by the daemon and its clients.

use serde::{Deserialize, Serialize};

use crate::agent::events::{EffortOption, EffortState, PermissionMode};

/// Identifies a provider (stored on sessions and in persisted state).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    Claude,
    Pi,
    Codex,
    Qoder,
    CodeBuddy,
    Antigravity,
    CommandCode,
    OpenCode,
    Dsh,
    Fx,
}

/// Every provider the app knows about.
pub const ALL_PROVIDERS: &[ProviderKind] = &[
    ProviderKind::Claude,
    ProviderKind::Pi,
    ProviderKind::Codex,
    ProviderKind::Qoder,
    ProviderKind::CodeBuddy,
    ProviderKind::Antigravity,
    ProviderKind::CommandCode,
    ProviderKind::OpenCode,
    ProviderKind::Dsh,
    ProviderKind::Fx,
];

/// The provider used for new sessions unless the user picks another.
pub const DEFAULT_PROVIDER: ProviderKind = ProviderKind::Claude;

impl ProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderKind::Claude => "claude",
            ProviderKind::Pi => "pi",
            ProviderKind::Codex => "codex",
            ProviderKind::Qoder => "qoder",
            ProviderKind::CodeBuddy => "codebuddy",
            ProviderKind::Antigravity => "antigravity",
            ProviderKind::CommandCode => "commandcode",
            ProviderKind::OpenCode => "opencode",
            ProviderKind::Dsh => "dsh",
            ProviderKind::Fx => "fx",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            ProviderKind::Claude => "Claude Code",
            ProviderKind::Pi => "Pi",
            ProviderKind::Codex => "Codex",
            ProviderKind::Qoder => "Qoder",
            ProviderKind::CodeBuddy => "CodeBuddy",
            ProviderKind::Antigravity => "Antigravity",
            ProviderKind::CommandCode => "Command Code",
            ProviderKind::OpenCode => "OpenCode",
            ProviderKind::Dsh => "DeepSeek Harness",
            ProviderKind::Fx => "fx",
        }
    }

    /// Default CLI command name on the local machine.
    pub fn command(self) -> &'static str {
        match self {
            ProviderKind::Claude => "claude",
            ProviderKind::Pi => "pi",
            ProviderKind::Codex => "codex",
            ProviderKind::Qoder => "qodercli",
            ProviderKind::CodeBuddy => "codebuddy",
            ProviderKind::Antigravity => "agy",
            ProviderKind::CommandCode => "command-code",
            ProviderKind::OpenCode => "opencode",
            ProviderKind::Dsh => "dsh",
            ProviderKind::Fx => "fx",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        ALL_PROVIDERS
            .iter()
            .copied()
            .find(|kind| kind.as_str() == name)
    }

    /// How long a listed catalog is trusted before another probe is due.
    /// Dynamic agents list models from external configs/accounts/services, so
    /// they need a shorter window than static local CLI catalogs.
    pub fn model_catalog_ttl_ms(self) -> u64 {
        match self {
            ProviderKind::Pi | ProviderKind::Codex | ProviderKind::OpenCode => 15 * 60 * 1000,
            ProviderKind::CommandCode | ProviderKind::Antigravity => 60 * 60 * 1000,
            ProviderKind::Claude
            | ProviderKind::Qoder
            | ProviderKind::CodeBuddy
            | ProviderKind::Dsh
            | ProviderKind::Fx => 6 * 60 * 60 * 1000,
        }
    }

    /// Exponential backoff after a failed/empty catalog probe, capped at 15m.
    pub fn catalog_failure_delay_ms(self, consecutive_failures: u32) -> u64 {
        const BASE_MS: u64 = 30 * 1000;
        const MAX_MS: u64 = 15 * 60 * 1000;
        let exponent = consecutive_failures.saturating_sub(1).min(10);
        BASE_MS.saturating_mul(1u64 << exponent).min(MAX_MS)
    }

    /// Launch and handshake capability flags for this provider kind.
    pub fn capabilities(self) -> ProviderCapabilities {
        match self {
            ProviderKind::Claude => ProviderCapabilities {
                permission_mode_at_start: true,
                effort_in_launch_args: true,
                ..ProviderCapabilities::NONE
            },
            ProviderKind::Pi => ProviderCapabilities::NONE,
            ProviderKind::Codex => ProviderCapabilities {
                permission_mode_at_start: true,
                ..ProviderCapabilities::NONE
            },
            ProviderKind::Qoder | ProviderKind::CodeBuddy => ProviderCapabilities {
                effort_tracks_model_config: true,
                ..ProviderCapabilities::ACP
            },
            ProviderKind::Antigravity => ProviderCapabilities::ACP,
            ProviderKind::CommandCode
            | ProviderKind::OpenCode
            | ProviderKind::Dsh
            | ProviderKind::Fx => ProviderCapabilities {
                effort_tracks_model_config: true,
                ..ProviderCapabilities::ACP
            },
        }
    }
}

/// Launch and handshake capabilities shared by every provider of one kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderCapabilities {
    pub reports_effort_with_models: bool,
    pub permission_mode_at_start: bool,
    pub defers_permission_mode_until_session: bool,
    pub effort_in_launch_args: bool,
    pub defers_effort_until_session: bool,
    pub effort_tracks_model_config: bool,
    pub defers_model_until_session: bool,
    pub defers_prompt_until_session_ready: bool,
}

impl ProviderCapabilities {
    const NONE: Self = Self {
        reports_effort_with_models: false,
        permission_mode_at_start: false,
        defers_permission_mode_until_session: false,
        effort_in_launch_args: false,
        defers_effort_until_session: false,
        effort_tracks_model_config: false,
        defers_model_until_session: false,
        defers_prompt_until_session_ready: false,
    };

    /// ACP profile: the catalog probe also lists efforts and every session
    /// mutation waits for the session handshake.
    const ACP: Self = Self {
        reports_effort_with_models: true,
        permission_mode_at_start: false,
        defers_permission_mode_until_session: true,
        effort_in_launch_args: false,
        defers_effort_until_session: true,
        effort_tracks_model_config: false,
        defers_model_until_session: true,
        defers_prompt_until_session_ready: true,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_wire_names_round_trip() {
        for kind in ALL_PROVIDERS {
            assert_eq!(ProviderKind::from_name(kind.as_str()), Some(*kind));
            assert_eq!(
                serde_json::from_value::<ProviderKind>(serde_json::to_value(kind).unwrap())
                    .unwrap(),
                *kind
            );
        }
        assert_eq!(ProviderKind::from_name("unknown"), None);
    }
}

/// Native archive layouts published by the official CLI installers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeRelease {
    Antigravity,
    Fx,
}

impl NativeRelease {
    pub fn source(self) -> &'static str {
        match self {
            Self::Antigravity => "antigravity.google",
            Self::Fx => "releases.fx.sh",
        }
    }

    pub fn member(self) -> &'static str {
        match self {
            Self::Antigravity => "antigravity",
            Self::Fx => "fx",
        }
    }

    /// Match the vendor scripts' platform spellings, not Rust target triples.
    pub fn platform(self) -> Option<String> {
        let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
        if !matches!(os, "macos" | "linux") || !matches!(arch, "aarch64" | "x86_64") {
            return None;
        }
        match self {
            Self::Antigravity if cfg!(all(target_os = "linux", not(target_env = "gnu"))) => None,
            Self::Antigravity => {
                let os = if os == "macos" { "darwin" } else { "linux" };
                let arch = if arch == "aarch64" { "arm64" } else { "amd64" };
                Some(format!("{os}_{arch}"))
            }
            Self::Fx => Some(format!("{os}-{arch}")),
        }
    }
}

impl ProviderKind {
    pub fn native_release(self) -> Option<NativeRelease> {
        match self {
            Self::Antigravity => Some(NativeRelease::Antigravity),
            Self::Fx => Some(NativeRelease::Fx),
            _ => None,
        }
    }

    /// Official packages exposing the executable returned by `command()`.
    pub fn npm_package(self) -> Option<&'static str> {
        match self {
            Self::Claude => Some("@anthropic-ai/claude-code"),
            Self::Pi => Some("@earendil-works/pi-coding-agent"),
            Self::Codex => Some("@openai/codex"),
            Self::Qoder => Some("@qoder-ai/qodercli"),
            Self::CodeBuddy => Some("@tencent-ai/codebuddy-code"),
            Self::CommandCode => Some("command-code"),
            Self::OpenCode => Some("@opencode/cli"),
            Self::Dsh => Some("@deepseek-ai/dsh"),
            Self::Antigravity | Self::Fx => None,
        }
    }

    /// Relative to the user profile. Windows keeps the original npm shim beside
    /// node_modules, without requiring symlinks, Developer Mode or a PATH edit.
    pub fn install_relative_path(self) -> String {
        let command = self.command();
        if cfg!(windows) {
            format!(r".local\share\peno\agents\{command}\{command}.cmd")
        } else {
            format!(".local/bin/{command}")
        }
    }

    pub fn install_guide(self) -> &'static str {
        match self {
            Self::Claude => "https://code.claude.com/docs/en/setup",
            Self::Pi => "https://pi.dev/download",
            Self::Codex => "https://developers.openai.com/codex/cli/",
            Self::Qoder => "https://docs.qoder.com/cli/installation",
            Self::CodeBuddy => "https://www.codebuddy.ai/docs/cli/installation",
            Self::Antigravity => "https://antigravity.google/download/#antigravity-cli",
            Self::CommandCode => "https://commandcode.ai/docs/quickstart",
            Self::OpenCode => "https://opencode.ai/docs/",
            Self::Dsh => "https://www.deepseek.com/en/harness/",
            Self::Fx => "https://fx.sh/docs/getting-started/installation",
        }
    }

    /// Terminal command to copy, never executed by the settings window. Pi and
    /// CodeBuddy present authentication in their interactive UI.
    pub fn sign_in_args(self) -> &'static str {
        match self {
            Self::Claude | Self::OpenCode => " auth login",
            Self::Pi | Self::CodeBuddy => "",
            Self::Codex | Self::Qoder | Self::Antigravity | Self::CommandCode | Self::Fx => {
                " login"
            }
            Self::Dsh => " web",
        }
    }
}

/// UI-facing permission mode tables, shared with clients. Provider wire
/// encoding and protocol quirks stay inside `peno-daemon`.
pub const PERMISSION_MODES_ALL: &[PermissionMode] = &[
    PermissionMode::Ask,
    PermissionMode::AcceptEdits,
    PermissionMode::Auto,
    PermissionMode::FullAccess,
];
pub const PERMISSION_MODES_CODE: &[PermissionMode] = &[
    PermissionMode::Ask,
    PermissionMode::Auto,
    PermissionMode::FullAccess,
];
pub const PERMISSION_MODES_ACP: &[PermissionMode] = &[
    PermissionMode::Ask,
    PermissionMode::AcceptEdits,
    PermissionMode::FullAccess,
];
pub const PERMISSION_MODES_MINIMAL: &[PermissionMode] =
    &[PermissionMode::Ask, PermissionMode::FullAccess];
pub const PERMISSION_MODES_NONE: &[PermissionMode] = &[];

/// Permission modes offered by a provider's UI controls.
pub fn permission_modes(kind: ProviderKind) -> &'static [PermissionMode] {
    match kind {
        ProviderKind::Claude
        | ProviderKind::Qoder
        | ProviderKind::CodeBuddy
        | ProviderKind::Antigravity => PERMISSION_MODES_ALL,
        ProviderKind::Codex | ProviderKind::Fx => PERMISSION_MODES_CODE,
        ProviderKind::CommandCode => PERMISSION_MODES_ACP,
        ProviderKind::Dsh | ProviderKind::OpenCode => PERMISSION_MODES_MINIMAL,
        ProviderKind::Pi => PERMISSION_MODES_NONE,
    }
}

/// Permission mode for new sessions unless the user picks another.
pub fn default_permission_mode(_kind: ProviderKind) -> PermissionMode {
    PermissionMode::Auto
}

/// Effort choices known before the provider reports any.
pub fn default_effort_state(kind: ProviderKind) -> EffortState {
    let level = |id: &str| EffortOption {
        id: id.to_owned(),
        label: id.to_owned(),
    };
    match kind {
        ProviderKind::Claude => EffortState {
            options: ["low", "medium", "high", "xhigh", "max"]
                .into_iter()
                .map(level)
                .collect(),
            selected: None,
            allow_default: true,
            config_id: None,
        },
        ProviderKind::Pi => EffortState {
            options: ["off", "minimal", "low", "medium", "high", "xhigh", "max"]
                .into_iter()
                .map(level)
                .collect(),
            selected: None,
            allow_default: false,
            config_id: None,
        },
        _ => EffortState::default(),
    }
}

/// Whether the effort option is tied to the active model.
pub fn effort_tracks_model_config(kind: ProviderKind) -> bool {
    kind.capabilities().effort_tracks_model_config
}

/// Environment variable that overrides the provider's CLI program.
pub fn program_env_var(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::Claude => "NSH_CLAUDE_BIN",
        ProviderKind::Pi => "NSH_PI_BIN",
        ProviderKind::Codex => "NSH_CODEX_BIN",
        ProviderKind::Qoder => "NSH_QODER_BIN",
        ProviderKind::CodeBuddy => "NSH_CODEBUDDY_BIN",
        ProviderKind::Antigravity => "NSH_ANTIGRAVITY_BIN",
        ProviderKind::CommandCode => "NSH_COMMAND_CODE_BIN",
        ProviderKind::OpenCode => "NSH_OPENCODE_BIN",
        ProviderKind::Dsh => "NSH_DSH_BIN",
        ProviderKind::Fx => "NSH_FX_BIN",
    }
}

/// Executable to launch for `kind`, honoring its `NSH_*_BIN` override.
pub fn program(kind: ProviderKind) -> String {
    crate::env_overrides::var(program_env_var(kind))
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| kind.command().to_owned())
}
