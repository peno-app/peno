//! The app's Rust UI: its root component, which `nsh run`, `nsh package`
//! and `cargo run` mount.

pub use peno_daemon::agent;
pub mod host_info;
pub mod i18n;
#[cfg(target_os = "macos")]
mod macos_window_drag;
pub mod state;
#[cfg(test)]
pub(crate) mod test_support;
pub mod ui;
pub mod update;

use nsh_core::desktop::{TitleBarOptions, TitleBarStyle, WindowAttributes};
use nsh_core::element::desktop::{on_reopen, window as app_window};
use nsh_core::prelude::*;

/// The app's UI set (`nsh.json` `"rust"`): what a TSX entry may import from
/// `peno/native` (`README.md`, "Adding a TSX entry").
#[native_module("peno/native")]
fn native(registry: &mut Registry) {
    registry.tokens_from(ui::theme::tokens_source);
    registry.register::<App>();
    registry.assets(assets!());
}

/// The application's root component.
#[component]
pub fn App() -> impl IntoElement {
    effect(ui::theme::ensure_installed);
    let store = state::Store::new();
    provide_context(store);
    let open = signal(true);
    on_reopen(move || open.set(true));
    let size = Size {
        width: px(1280.0),
        height: px(840.0),
    };
    let mut bar = TitleBarOptions::default();
    bar.style = TitleBarStyle::Hidden;
    bar.height = Some(px(48.0));
    bar.controls_offset = Some(Point {
        // Center the 60 pt macOS window controls in the 76 pt navigation rail.
        x: Points(8.0),
        y: Points(17.0),
    });
    let mut attributes = WindowAttributes::default();
    attributes.title_bar = Some(bar);
    attributes.min_size = Some(Some(Size {
        width: px(880.0),
        height: px(560.0),
    }));
    attributes.transparent = Some(true);
    app_window()
        .id("main")
        .title("Peno")
        .open(open)
        .on_open_change(move |event| open.set(event.open))
        .default_size(size)
        .restore_bounds(true)
        .attributes(attributes)
        .content(move || ui::shell(store))
}
