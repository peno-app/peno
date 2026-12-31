//! The app as users run it: `App.tsx` built by `nsh build` and mounted on the
//! crate's native modules.
//!
//! The bundle is built by the CLI, not by `nsh-testing`'s `bundle` feature:
//! that feature pulls in rolldown, which turns on serde_json's
//! `arbitrary_precision` for the whole test build and changes how daemon
//! frames deserialize.

use std::path::Path;
use std::sync::OnceLock;

use nsh_engine::{Bundle, EngineConfig};

/// An engine config for the TSX entry. Built once per test process.
pub fn app_config() -> EngineConfig {
    static APP: OnceLock<Bundle> = OnceLock::new();
    let app = APP.get_or_init(build);
    EngineConfig {
        ui_sets: vec![
            nsh_base::registry(),
            nsh_app_peno::registry(),
            nsh_extra::registry(),
        ],
        ..EngineConfig::new(app.clone())
    }
}

fn build() -> Bundle {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = root
        .join("target/tsx-test")
        .join(std::process::id().to_string());
    let status = std::process::Command::new("nsh")
        .arg("build")
        .arg(root)
        .arg("--out")
        .arg(&out)
        .status()
        .expect("run `nsh build`: install the nsh CLI named in .nsh_version");
    assert!(status.success(), "`nsh build` failed");
    let bundle = Bundle::read(&out.join("bundle.js")).expect("read the built bundle");
    let _ = std::fs::remove_dir_all(&out);
    bundle
}
