//! Desktop sessions over a confirmed Link v2 pairing.
mod chat;
mod device_name;
mod i18n;
mod push;
mod scan;
mod speech_prefs;
mod ui;
use peno_link as probe;

use std::time::Duration;

use i18n::tr;
use nsh_base::{button, nav_page, nav_stack};
use nsh_core::element::{AutoFill, ImageSrc, Tokens, input, svg};
use nsh_core::prelude::*;
use probe::Failure;
use tokio::sync::oneshot;

#[native_module("peno-mobile/native")]
fn native(registry: &mut Registry) {
    push::install();
    registry.tokens_from(theme_tokens);
    registry.register::<Shell>();
    registry.assets(assets!());
}

/// The palette `App.tsx` draws with (`nsh.json` `"theme"`). The constants below
/// mirror it for the screens still drawn by Rust.
const THEME: &str = include_str!("../../peno-ui/theme.json");

fn theme_tokens(json: Option<&str>) -> Result<(Tokens, Vec<String>), String> {
    let tokens = nsh_base::tokens_of(Some(json.unwrap_or(THEME))).map_err(|e| e.to_string())?;
    Ok((tokens, Vec::new()))
}

// Peno logo brand palette: charcoal #312F2C, ivory #FFF9EF, warm orange #FF8001.
// Surface and text tokens adapt to light/dark appearance; action buttons invert
// (charcoal on light, ivory on dark) so button labels keep >=12:1 contrast.
const PAPER: AdaptiveColor = AdaptiveColor::rgb(0xfffefc, 0x232220);
const PANEL: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0x302e2b);
const INK: AdaptiveColor = AdaptiveColor::rgb(0x312f2c, 0xfff9ef);
const MUTED: AdaptiveColor = AdaptiveColor::rgb(0x68645d, 0xc3bdb3);
const SIDE: AdaptiveColor = AdaptiveColor::rgb(0xf6f4ee, 0x292825);
const SOFT: AdaptiveColor = AdaptiveColor::rgb(0xf9f8f4, 0x2c2a27);
const SUBTLE: AdaptiveColor = AdaptiveColor::rgb(0x716b62, 0xb4aea4);
const CODE_BG: AdaptiveColor = AdaptiveColor::rgb(0xfaf9f6, 0x2c2a27);
const SUCCESS_BG: AdaptiveColor = AdaptiveColor::rgb(0xe3f3e9, 0x233d32);
const INVERSE_AMBER: AdaptiveColor = AdaptiveColor::rgb(0xffae58, 0xffae58);
const QUIET: AdaptiveColor = AdaptiveColor::rgb(0xefede7, 0x403d38);
const BORDER: AdaptiveColor = AdaptiveColor::rgb(0xe4e1d9, 0x48453f);
const OUTLINE: AdaptiveColor = AdaptiveColor::rgb(0xd5d1c7, 0x615b53);
const FOCUS: AdaptiveColor = AdaptiveColor::rgb(0xad5509, 0xff9f44);
const DANGER_BG: AdaptiveColor = AdaptiveColor::rgb(0xfcebe8, 0x4e2d2b);
const IVORY: AdaptiveColor = AdaptiveColor::rgb(0xfff9ef, 0xfff9ef);
const FOG: AdaptiveColor = AdaptiveColor::rgb(0xc9c3b9, 0xc9c3b9);
// Accent foregrounds (links, icons, selected labels) use deep amber on light
// paper and bright orange on dark surfaces for readable text contrast.
const BLUE: AdaptiveColor = AdaptiveColor::rgb(0x8c4306, 0xffb369);
// Solid primary action fill: deep charcoal on light, ivory on dark.
pub(crate) const BLUE_BUTTON: AdaptiveColor = AdaptiveColor::rgb(0x312f2c, 0xfff9ef);
// Foreground drawn on top of BLUE_BUTTON.
pub(crate) const BUTTON_TEXT: AdaptiveColor = AdaptiveColor::rgb(0xfff9ef, 0x312f2c);
// Pure logo orange reserved for non-text accents (dots, active bars, progress tracks, scan frame).
pub(crate) const BRAND_ORANGE: AdaptiveColor = AdaptiveColor::rgb(0xff8001, 0xff8001);
// Soft orange highlight wash behind badges and selected tiles.
pub(crate) const ACCENT_TINT: AdaptiveColor = AdaptiveColor::rgb(0xffebd2, 0x4a3523);
// The desktop switcher, scanner and image viewer keep a dark surface in both modes.
pub(crate) const HERO_DARK: AdaptiveColor = AdaptiveColor::rgb(0x312f2c, 0x312f2c);
const GREEN: AdaptiveColor = AdaptiveColor::rgb(0x276949, 0x95dab5);
const RED: AdaptiveColor = AdaptiveColor::rgb(0xad3733, 0xffada5);
const AMBER: AdaptiveColor = AdaptiveColor::rgb(0x905000, 0xf2c14e);
const WHITE: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0xffffff);
pub(crate) const VIEWER: AdaptiveColor = AdaptiveColor::rgb(0x201f1d, 0x201f1d);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Route {
    Home,
    Conversation(u64),
    Devices,
}

/// Page identity for the navigation stack: a draft switch changes the conversation id
/// without remounting (or flashing) the mounted chat page.
pub(crate) fn route_key(route: &Route) -> u8 {
    match route {
        Route::Home => 0,
        Route::Conversation(_) => 1,
        Route::Devices => 2,
    }
}

fn header_style(page: NavPage) -> NavPage {
    page.header_style_with(|s| s.bg(PAPER).text_color(INK).tint_color(INK))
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

/// The screens not yet ported to TSX: the navigation stack, its pages and the
/// scanner sheet. Owns the client state.
#[component]
pub fn Shell() -> impl IntoElement {
    speech_prefs::capture_system_locale_early();
    device_name::capture_system_identity();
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
            route_key,
            move |route, _| match route.get_untracked() {
                Route::Home => chat.home_page(routes),
                Route::Conversation(_) => chat.conversation_page(),
                Route::Devices => chat.devices_page(),
            },
        )))
        .child(chat.scan_overlay())
}

#[cfg(test)]
mod theme_tests {
    use super::*;

    #[test]
    fn theme_file_matches_the_rust_palette() {
        let theme: serde_json::Value = serde_json::from_str(THEME).unwrap();
        for (name, color) in [
            ("background", PAPER),
            ("card", PANEL),
            ("foreground", INK),
            ("muted-foreground", MUTED),
            ("side", SIDE),
            ("soft", SOFT),
            ("subtle", SUBTLE),
            ("code-surface", CODE_BG),
            ("success-bg", SUCCESS_BG),
            ("inverse-amber", INVERSE_AMBER),
            ("muted", QUIET),
            ("border", BORDER),
            ("input", OUTLINE),
            ("ring", FOCUS),
            ("danger-bg", DANGER_BG),
            ("ivory", IVORY),
            ("fog", FOG),
            ("accent-ink", BLUE),
            ("primary", BLUE_BUTTON),
            ("primary-foreground", BUTTON_TEXT),
            ("brand", BRAND_ORANGE),
            ("accent", ACCENT_TINT),
            ("hero-dark", HERO_DARK),
            ("success", GREEN),
            ("destructive", RED),
            ("warning", AMBER),
            ("viewer", VIEWER),
        ] {
            for (mode, expected) in [("light", color.light), ("dark", color.dark)] {
                let value = theme["cssVars"][mode][name].as_str().unwrap_or_default();
                assert_eq!(
                    value.to_ascii_lowercase(),
                    expected.to_hex().to_ascii_lowercase(),
                    "theme.json {mode} `{name}`"
                );
            }
        }
    }
}
