//! The seam between the TSX screens and the Rust Link v2 client state.
//!
//! Rust owns every value: the client, its pairing/transport, E2EE keys, push
//! registration and offline cache all stay here. TSX reads a `state()` memo and
//! calls commands; the Rust components here render content and header slots for
//! the screens TSX has not yet ported.

use super::*;
use nsh_core::element::{Registry, computed, create_root, global};

mod add_desktop;
mod composer;
mod conversation;
mod devices;
mod header;
mod home;
mod notices;
mod pairing;
mod progress;
mod scan;
mod sheets;
mod timeline;
mod usage;
mod workspace_settings;

/// The one client of this surface, shared by TSX modules and the Rust screens
/// not yet ported. It lives in its own root so no screen owns it.
pub(crate) fn chat() -> Chat {
    let slot = global::<Option<Chat>>();
    if let Some(chat) = slot.get_untracked() {
        return chat;
    }
    let (_, chat) = create_root(|| {
        speech_prefs::capture_system_locale_early();
        device_name::capture_system_identity();
        let routes = signal(vec![Route::Home]);
        home::init_home_ui();
        sheets::init_options_ui();
        let chat = Chat::new(routes);
        workspace_settings::init_settings_ui(chat);
        chat.picker.replace(Some(skills::Picker::new(chat)));
        chat.start();
        listen_for_links(Owner::current(), chat);
        // The opt-in integration test launches the simulator app with a one-use invitation.
        // Never accept a relay URL or a command from the environment.
        #[cfg(all(target_os = "ios", target_env = "sim"))]
        if app_info().is_some_and(|info| info.development)
            && let Ok(invitation) = std::env::var("NSH_RELAY_TEST_INVITATION")
            && probe::Invite::parse(&invitation).is_ok()
        {
            chat.accept_invitation(invitation);
        }
        chat
    });
    slot.set(Some(chat));
    chat
}

fn listen_for_links(owner: Owner, chat: Chat) {
    owner.run(|| {
        spawn(async move {
            loop {
                let url = next_url_scheme_open().await;
                if probe::Invite::parse(&url).is_err() {
                    continue;
                }
                chat.close_scan();
                chat.close_add();
                chat.accept_invitation(url);
            }
        });
    });
}

/// The navigation stack shown by TSX.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ShellState {
    /// Routes bottom to top: `home`, `conversation:<id>` or `devices`.
    pub routes: Vec<String>,
    /// The QR scanner sheet is open.
    pub scan_open: bool,
    /// System title of the home page.
    pub home_title: String,
    /// System title of the conversation page.
    pub conversation_title: String,
    /// System title of the devices page.
    pub devices_title: String,
    /// Home shows the offline pairing form instead of the sessions directory.
    pub home_offline: bool,
}

fn route_name(route: &Route) -> String {
    match route {
        Route::Home => "home".to_owned(),
        Route::Conversation(id) => format!("conversation:{id}"),
        Route::Devices => "devices".to_owned(),
    }
}

fn parse_route(name: &str) -> Option<Route> {
    match name {
        "home" => Some(Route::Home),
        "devices" => Some(Route::Devices),
        _ => name
            .strip_prefix("conversation:")
            .and_then(|id| id.parse::<u64>().ok())
            .map(Route::Conversation),
    }
}

/// Navigation state and commands.
#[module]
pub struct MobileShell;

#[module]
impl MobileShell {
    /// The live navigation stack.
    pub fn state(_cx: &mut ModuleCx) -> Memo<ShellState> {
        let chat = chat();
        computed(move || ShellState {
            routes: chat.routes.get().iter().map(route_name).collect(),
            scan_open: chat.scan.open.get(),
            home_title: chat.home_title(),
            conversation_title: chat.conversation_title(),
            devices_title: i18n::my_desktops().to_owned(),
            home_offline: !chat.home_show_directory(),
        })
    }

    /// A page was popped natively; run its Leave cleanup and drop it and
    /// everything above it. Rust owns the route stack, so TSX never writes
    /// routes back into it (that would race with native dismissal).
    pub fn dismiss_route(route: String, _cx: &mut ModuleCx) {
        let chat = chat();
        let Some(target) = parse_route(&route) else {
            return;
        };
        if !chat
            .routes
            .with_untracked(|routes| routes.contains(&target))
        {
            return;
        }
        match target {
            Route::Home => {}
            Route::Conversation(_) => chat.leave_conversation(),
            Route::Devices => chat
                .routes
                .update(|routes| routes.retain(|v| *v != Route::Devices)),
        }
    }

    /// Closes the QR scanner sheet.
    pub fn close_scan(_cx: &mut ModuleCx) {
        chat().close_scan();
    }

    /// Accepts a validated pairing invitation from a URL scheme.
    pub fn accept_invitation(invitation: String, _cx: &mut ModuleCx) {
        chat().accept_invitation(invitation);
    }
}

/// The native QR scanner viewfinder, mounted inside the TSX scanner sheet.
#[component]
pub fn ScanCamera() -> impl IntoElement {
    chat().scan.viewport()
}

/// Registers the TSX-facing modules and native hosts.
pub(crate) fn register(registry: &mut Registry) {
    registry
        .module::<MobileShell>()
        .module::<devices::Devices>()
        .module::<add_desktop::AddDesktop>()
        .module::<pairing::Pairing>()
        .module::<progress::Progress>()
        .module::<home::Home>()
        .module::<usage::Usage>()
        .register::<home::HomeEmptyIllustration>()
        .register::<pairing::PairingArt>()
        .register::<pairing::PairingGuide>()
        .register::<ScanCamera>();
    conversation::register(registry);
    header::register(registry);
    composer::register(registry);
    timeline::register(registry);
    notices::register(registry);
    sheets::register(registry);
    scan::register(registry);
    workspace_settings::register(registry);
}
