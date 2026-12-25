//! Desktop sessions over a confirmed Link v2 pairing.
mod chat;
mod i18n;
mod push;
mod scan;
mod ui;
use peno_link as probe;

use std::time::Duration;

use i18n::tr;
use nsh_base::{button, nav_page, nav_stack};
use nsh_core::element::{AutoFill, ImageSrc, input, svg};
use nsh_core::prelude::*;
use probe::Failure;
use tokio::sync::oneshot;

#[native_module("peno-mobile/native")]
fn native(registry: &mut Registry) {
    push::install();
    registry.register::<App>();
}

const PAPER: AdaptiveColor = AdaptiveColor::rgb(0xf4f6fb, 0x101522);
const PANEL: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0x1c2436);
const INK: AdaptiveColor = AdaptiveColor::rgb(0x15213c, 0xf4f6fb);
const MUTED: AdaptiveColor = AdaptiveColor::rgb(0x606e86, 0xa9b6d0);
const BLUE: AdaptiveColor = AdaptiveColor::rgb(0x3455d9, 0x92abff);
const GREEN: AdaptiveColor = AdaptiveColor::rgb(0x087765, 0x5de0bf);
const RED: AdaptiveColor = AdaptiveColor::rgb(0xb02f47, 0xff91a2);
const AMBER: AdaptiveColor = AdaptiveColor::rgb(0x9a5b00, 0xf2c14e);
const WHITE: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0xffffff);
pub(crate) const BLUE_BUTTON: AdaptiveColor = AdaptiveColor::rgb(0x3455d9, 0x435fd5);
pub(crate) const VIEWER: AdaptiveColor = AdaptiveColor::rgb(0x080a10, 0x080a10);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Route {
    Home,
    Conversation(u64),
    Devices,
}

fn header_style(page: NavPage) -> NavPage {
    page.header_style_with(|s| s.bg(PAPER).text_color(INK).tint_color(BLUE))
}

fn listen_for_links(owner: Owner, chat: chat::Chat) {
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

#[component]
pub fn App() -> impl IntoElement {
    let routes = signal(vec![Route::Home]);
    let chat = chat::Chat::new(routes);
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
    view()
        .flex_1()
        .bg(PAPER)
        .child(nav_stack().flex_1().w_full().child(each(
            move || routes.get(),
            |route: &Route| *route,
            move |route, _| match route.get_untracked() {
                Route::Home => chat.home_page(routes),
                Route::Conversation(_) => chat.conversation_page(),
                Route::Devices => chat.devices_page(),
            },
        )))
        .child(chat.scan_overlay())
}
