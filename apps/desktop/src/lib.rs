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

use nsh_core::desktop::{Backdrop, TitleBarOptions, TitleBarStyle, WindowAttributes, WindowKind};
use nsh_core::platform::Os;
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

/// The window content not yet ported to TSX. Owns the client store.
#[component]
pub fn Shell() -> impl IntoElement {
    let store = bridge::store();
    provide_context(store);
    ui::shell(store)
}
