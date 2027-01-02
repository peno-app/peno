//! Provider-neutral agent DTOs and pure helpers shared by the daemon and its clients.

pub mod detect;
pub mod events;
pub mod launch;
pub mod reducer;
pub mod title;

pub mod install {
    pub use crate::provider::NativeRelease;
}

pub mod provider {
    pub use crate::agent::launch::LaunchConfig;
    pub use crate::provider::{
        ALL_PROVIDERS, DEFAULT_PROVIDER, NativeRelease, ProviderCapabilities, ProviderKind,
        default_effort_state, default_permission_mode, effort_tracks_model_config,
        permission_modes,
    };
}
