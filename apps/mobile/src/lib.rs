//! Desktop sessions over a confirmed link, plus separate one-shot diagnostics.
mod chat;
mod diagnostics;
mod i18n;
mod push;
mod ui;
use relay_probe as probe;

use std::time::Duration;

use i18n::{problem, tr};
use nsh_base::{button, nav_page, nav_stack};
use nsh_core::element::{AutoFill, ImageSrc, input, svg};
use nsh_core::prelude::*;
use probe::Failure;
use tokio::sync::oneshot;

#[native_module("native-agent-mobile/native")]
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
const WHITE: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0xffffff);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Route {
    Home,
    Conversation(u64),
    Workspaces,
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
struct Model {
    owner: Owner,
    address: Signal<String>,
    desktop: Signal<bool>,
    ticket: Signal<String>,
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
                    let Some(link) = probe::parse_pair_link(&url) else {
                        continue;
                    };
                    if probe::sessions::is_session_invitation(&link.ticket) {
                        close_diagnostics(routes);
                        chat.accept_link(link);
                    } else if probe::is_test_invitation(&link.ticket) {
                        self.address.set(link.relay);
                        self.desktop.set(true);
                        self.ticket.set(link.ticket);
                        open_diagnostics(routes);
                        self.run();
                    }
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
        let ticket = self.desktop.get().then(|| self.ticket.get());
        self.owner.run(|| {
            spawn(async move {
                let mut step = 0;
                let result = probe::run(
                    &address,
                    ticket.as_deref(),
                    |elapsed| {
                        self.report
                            .update(|report| report.timings[step] = Some(elapsed));
                        step += 1;
                    },
                    rx,
                )
                .await;
                self.cancel.replace(None);
                self.ticket.set(String::new());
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
        address: signal(probe::default_url()),
        desktop: signal(false),
        ticket: signal(String::new()),
        report,
        cancel: stored(None),
        links: stored(false),
    };
    let routes = signal(vec![Route::Home]);
    let chat = chat::Chat::new(signal(probe::default_url()), routes);
    chat.start();
    model.listen(chat, routes);
    // The opt-in integration test launches the simulator app with a one-use invitation.
    // Never accept a relay URL or a command from the environment.
    #[cfg(all(target_os = "ios", target_env = "sim"))]
    if app_info().is_some_and(|info| info.development)
        && let Ok(ticket) = std::env::var("NSH_RELAY_TEST_INVITATION")
    {
        open_diagnostics(routes);
        model.desktop.set(true);
        model.ticket.set(ticket);
        model.run();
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
                Route::Workspaces => chat.workspaces_page(),
                Route::Devices => chat.devices_page(),
                Route::Diagnostics => diagnostics::diagnostic_page(model, routes),
            },
        )))
}
