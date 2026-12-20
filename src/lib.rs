//! The app's Rust UI: its root component, which `nsh run`, `nsh package`
//! and `cargo run` mount.

pub mod agent;
pub mod i18n;
pub mod state;
pub mod ui;

use nsh_core::element::desktop::window as app_window;
use nsh_core::prelude::*;

/// The app's UI set (`nsh.json` `"rust"`): what a TSX entry may import from
/// `native-agent-ide/native` (`README.md`, "Adding a TSX entry").
#[native_module("native-agent-ide/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// The application's root component.
#[component]
pub fn App() -> impl IntoElement {
    let store = state::Store::new();
    provide_context(store);
    let size = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    app_window()
        .id("main")
        .title("Native Agent IDE")
        .default_size(size)
        .restore_bounds(true)
        .content(move || ui::shell(store))
}
