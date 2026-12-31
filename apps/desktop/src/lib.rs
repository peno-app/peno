//! The app's Rust: daemon client state and the native module the TSX entry
//! (`App.tsx`) imports from `peno/native`.

pub use peno_daemon::agent;
mod bridge;
pub mod host_info;
pub mod i18n;
#[cfg(target_os = "macos")]
mod macos_window_drag;
pub mod state;
#[cfg(test)]
pub(crate) mod test_support;
pub mod ui;
pub mod update;

use nsh_core::prelude::*;

/// The app's UI set (`nsh.json` `"rust"`): what `App.tsx` imports from
/// `peno/native`.
#[native_module("peno/native")]
fn native(registry: &mut Registry) {
    registry.tokens_from(ui::theme::tokens_source);
    registry
        .register::<Shell>()
        .register::<ui::AgentsTab>()
        .register::<ui::AboutTab>();
    bridge::register(registry);
    registry.assets(assets!());
}

/// The window content not yet ported to TSX. Owns the client store.
#[component]
pub fn Shell() -> impl IntoElement {
    let store = bridge::store();
    provide_context(store);
    ui::shell(store)
}
