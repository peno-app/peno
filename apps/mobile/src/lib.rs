//! Desktop sessions over a confirmed Link v2 pairing, plus relay self-test diagnostics.
mod chat;
mod diagnostics;
mod i18n;
mod push;
mod scan;
mod ui;
use peno_link as probe;
use peno_link::probe as relay_probe;

use std::time::Duration;

use i18n::{problem, tr};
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
    Diagnostics,
}

fn open_diagnostics(routes: Signal<Vec<Route>>) {
    if !routes.with(|routes| routes.contains(&Route::Diagnostics)) {
        routes.update(|routes| routes.push(Route::Diagnostics));
    }
}

fn close_diagnostics(routes: Signal<Vec<Route>>) {
    routes.update(|routes| routes.retain(|route| *route != Route::Diagnostics));
}

fn header_style(page: NavPage) -> NavPage {
    page.header_style_with(|s| s.bg(PAPER).text_color(INK).tint_color(BLUE))
}

#[derive(Clone, Copy, PartialEq, Default)]
enum State {
    #[default]
    Ready,
    Running,
    Passed,
    Stopped(Failure),
}

#[derive(Clone, Copy, PartialEq, Default)]
struct Report {
    state: State,
    timings: [Option<Duration>; 4],
}

impl Report {
    fn title(self) -> &'static str {
        match self.state {
            State::Ready => tr("Relay test", "中继测试"),
            State::Running => tr("Testing relay…", "正在测试…"),
            State::Passed => tr("Round trip passed", "往返测试通过"),
            State::Stopped(Failure::Cancelled) => problem(Failure::Cancelled),
            State::Stopped(_) => tr("Test failed", "测试失败"),
        }
    }

    fn step_color(self, index: usize) -> AdaptiveColor {
        if self.timings[index].is_some() {
            return GREEN;
        }
        if index == 0 || self.timings[index - 1].is_some() {
            match self.state {
                State::Running => return BLUE,
                State::Stopped(Failure::Cancelled) => (),
                State::Stopped(_) => return RED,
                _ => (),
            }
        }
        MUTED
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    owner: Owner,
    address: Signal<String>,
    report: Signal<Report>,
    cancel: Stored<Option<oneshot::Sender<()>>>,
    links: Stored<bool>,
}

impl Model {
    fn running(self) -> bool {
        self.report.get().state == State::Running
    }

    fn listen(self, chat: chat::Chat, routes: Signal<Vec<Route>>) {
        if self.links.replace(true) {
            return;
        }
        self.owner.run(|| {
            spawn(async move {
                loop {
                    let url = next_url_scheme_open().await;
                    if probe::Invite::parse(&url).is_err() {
                        continue;
                    }
                    close_diagnostics(routes);
                    chat.close_scan();
                    chat.close_add();
                    chat.accept_invitation(url);
                }
            });
        });
    }

    fn run(self) {
        if self.running() {
            return;
        }
        dismiss_keyboard();
        let address = self.address.get();
        let (tx, rx) = oneshot::channel();
        self.cancel.replace(Some(tx));
        self.report.set(Report {
            state: State::Running,
            ..Report::default()
        });
        self.owner.run(|| {
            spawn(async move {
                let mut step = 0;
                let result = relay_probe::run(
                    &address,
                    |elapsed| {
                        self.report
                            .update(|report| report.timings[step] = Some(elapsed));
                        step += 1;
                    },
                    rx,
                )
                .await;
                self.cancel.replace(None);
                self.report.update(|report| {
                    report.state = match result {
                        Ok(()) => State::Passed,
                        Err(error) => State::Stopped(error),
                    }
                });
            })
        });
    }
}

#[component]
pub fn App() -> impl IntoElement {
    let report = signal(Report::default());
    let model = Model {
        owner: Owner::current(),
        address: signal(probe::default_relay_url()),
        report,
        cancel: stored(None),
        links: stored(false),
    };
    let routes = signal(vec![Route::Home]);
    let chat = chat::Chat::new(signal(probe::default_relay_url()), routes);
    chat.set_diag_model(model);
    chat.start();
    model.listen(chat, routes);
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
                Route::Diagnostics => diagnostics::diagnostic_page(model, routes, None),
            },
        )))
        .child(chat.scan_overlay())
}
