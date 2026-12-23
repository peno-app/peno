//! Provider end-to-end tests: Claude, Pi, Codex, Qoder, CodeBuddy, Antigravity, Command Code, OpenCode and DeepSeek Harness.

use std::path::PathBuf;

mod antigravity;
mod claude;
mod codebuddy;
mod commandcode;
mod codex;
mod dsh;
mod opencode;
mod pi;
mod qoder;
mod shared;

fn acp_log(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("nsh-agent-ide-{tag}-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&path);
    unsafe {
        std::env::set_var("NSH_FAKE_ACP_LOG", &path);
    }
    path
}
