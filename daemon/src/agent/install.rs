//! Reviewed local CLI sources. Only the desktop can initiate an installation;
//! no package name, URL or command is accepted from an RPC or workspace.

use super::provider::ProviderKind;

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
