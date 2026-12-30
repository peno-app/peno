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

use nsh_core::desktop::{Backdrop, TitleBarOptions, TitleBarStyle, WindowAttributes, WindowKind};
use nsh_core::element::desktop::{on_reopen, window as app_window};
use nsh_core::platform::Os;
use nsh_core::prelude::*;

/// The app's UI set (`nsh.json` `"rust"`): what a TSX entry may import from
/// `peno/native` (`README.md`, "Adding a TSX entry").
#[native_module("peno/native")]
fn native(registry: &mut Registry) {
    registry.tokens_from(ui::theme::tokens_source);
    registry.register::<App>();
    registry.assets(assets!());
}

fn window_chrome(kind: WindowKind) -> WindowAttributes {
    let mut bar = TitleBarOptions::default();
    bar.style = TitleBarStyle::Hidden;
    bar.height = Some(px(48.0));
    let mut attributes = WindowAttributes::default();
    // Transparent Win32 windows lose their frame, shadow and caption buttons.
    // The traffic-light offset would also shrink their hit area on Windows.
    let platform = os();
    attributes.transparent = Some(platform != Os::Windows);
    if platform == Os::MacOs {
        let dialog = kind == WindowKind::Dialog;
        bar.controls_offset = Some(Point {
            // Center the 60 pt traffic lights in the main window's 76 pt rail.
            x: px(if dialog { 17.0 } else { 8.0 }),
            y: px(17.0),
        });
        if dialog {
            attributes.backdrop = Some(Backdrop::Sidebar);
        }
    }
    attributes.title_bar = Some(bar);
    attributes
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
    let mut attributes = window_chrome(WindowKind::Normal);
    attributes.min_size = Some(Some(Size {
        width: px(880.0),
        height: px(560.0),
    }));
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
