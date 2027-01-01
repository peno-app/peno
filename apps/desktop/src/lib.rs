//! The app's Rust: daemon client state and the native module the TSX entry
//! (`App.tsx`) imports from `peno/native`.

pub use peno_daemon::agent;
mod bridge;
pub mod host_info;
pub mod i18n;
#[cfg(target_os = "macos")]
mod macos_window_drag;
mod remote;
mod schedule_text;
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
        .register::<ui::WorkspaceDropZone>()
        .register::<ui::ComposerPermissionBar>()
        .register::<ui::ComposerQueueAndVoice>()
        .register::<ui::ComposerReadOnlyCard>()
        .register::<ui::ComposerInputArea>()
        .register::<ui::ComposerAddMenu>()
        .register::<ui::ComposerVoiceControls>()
        .register::<ui::ComposerStatusStrip>()
        .register::<ui::SnapshotAnchor>();
    bridge::register(registry);
    registry.assets(assets!());
}
