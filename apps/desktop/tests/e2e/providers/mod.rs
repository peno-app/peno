//! Provider end-to-end tests: Claude, Pi, Codex, Qoder, CodeBuddy, Antigravity, Command Code, OpenCode, DeepSeek Harness and fx.

use super::support::{TestLog, temp_log};

mod antigravity;
mod claude;
mod codebuddy;
mod codex;
mod commandcode;
mod dsh;
mod fx;
mod opencode;
mod pi;
mod qoder;
mod shared;

fn acp_log(tag: &str) -> TestLog {
    let log = temp_log(tag);
    unsafe {
        std::env::set_var("NSH_FAKE_ACP_LOG", &log);
    }
    log
}
