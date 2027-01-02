//! The mobile app as users run it: `apps/mobile/App.tsx` built by `nsh build`
//! and mounted on the mobile crate's native modules. Desktop Link v2 e2e tests
//! pair against this entry so they exercise the same UI as the phone.

use std::path::Path;
use std::sync::OnceLock;

use nsh_engine::{Bundle, EngineConfig};

pub fn app_config() -> EngineConfig {
    static APP: OnceLock<Bundle> = OnceLock::new();
    let app = APP.get_or_init(build);
    EngineConfig {
        ui_sets: crate::tsx_app::ui_sets(),
        ..EngineConfig::new(app.clone())
    }
}

fn build() -> Bundle {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../mobile");
    let out = root
        .join("target/tsx-test")
        .join(format!("desktop-e2e-{}", std::process::id()));
    let status = std::process::Command::new("nsh")
        .arg("build")
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .status()
        .expect("run `nsh build`: install the nsh CLI named in .nsh_version");
    assert!(status.success(), "`nsh build` failed for the mobile app");
    let bundle = Bundle::read(&out.join("bundle.js")).expect("read the mobile bundle");
    let _ = std::fs::remove_dir_all(&out);
    bundle
}
