use super::*;

// The two bends show the outbound and return paths; light them only after verification.
fn route(report: Signal<Report>) -> impl IntoElement {
    const ROUTE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 296 58" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
      <rect x="10" y="9" width="25" height="40" rx="6"/><path d="M20 44h5M19 14h7"/>
      <path d="M48 24h15l8-8h42m-5-5 5 5-5 5M113 35H97l-8 8H48m5-5-5 5 5 5"/>
      <rect x="129" y="10" width="38" height="15" rx="4"/><rect x="129" y="33" width="38" height="15" rx="4"/>
      <path d="M136 17.5h1m5 0h1m-7 23h1m5 0h1m5-15v8"/>
      <path d="M183 16h42l8 8h15m-5-5 5 5-5 5M248 43h-41l-8-8h-16m5-5-5 5 5 5"/>
      <rect x="256" y="12" width="38" height="27" rx="4"/><path d="M275 39v7m-10 0h20m-20-25 5 5-5 5m10 0h8"/>
    </svg>"#;
    view()
        .w_full()
        .rounded(px(20.))
        .bg(PANEL)
        .border_1()
        .border_color(MUTED.opacity(0.12))
        .p(px(14.))
        .gap(px(8.))
        .child(
            svg(ImageSrc::svg_markup(ROUTE))
                .w_full()
                .h(px(58.0))
                .text_color(move || {
                    if report.get().state == State::Passed {
                        GREEN
                    } else {
                        BLUE
                    }
                }),
        )
        .child(
            view().flex_row().justify_between().child(
                [
                    text(move || tr("Phone", "手机")),
                    text(move || tr("Relay", "中继")),
                    text(move || tr("Test host", "测试主机")),
                ]
                .map(|label| {
                    label
                        .text_color(MUTED)
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                }),
            ),
        )
}

const ICON_CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"><path d="m5 12 4.5 4.5L19 7"/></svg>"#;
const ICON_ALERT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><path d="M12 7v6"/><circle cx="12" cy="17" r="1" fill="currentColor"/></svg>"#;

fn step_row(
    report: Signal<Report>,
    index: usize,
    name: impl Fn() -> &'static str + 'static,
    frame: &'static str,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .py(px(12.0))
        .child(
            view()
                .w(px(30.0))
                .h(px(30.0))
                .rounded_full()
                .items_center()
                .justify_center()
                .bg(move || report.get().step_color(index).opacity(0.1))
                .child(dynamic(move || {
                    let current = report.get();
                    let color = current.step_color(index);
                    if current.timings[index].is_some() {
                        svg(ImageSrc::svg_markup(ICON_CHECK))
                            .w(px(15.0))
                            .h(px(15.0))
                            .text_color(color)
                            .into_element()
                    } else if color == RED {
                        svg(ImageSrc::svg_markup(ICON_ALERT))
                            .w(px(15.0))
                            .h(px(15.0))
                            .text_color(color)
                            .into_element()
                    } else {
                        text(format!("{:02}", index + 1))
                            .tabular_nums()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(12.0))
                            .text_color(color)
                            .into_element()
                    }
                })),
        )
        .child(
            view()
                .flex_1()
                .gap(px(2.0))
                .child(
                    text(name)
                        .text_size(px(15.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(INK),
                )
                .child(
                    text(frame)
                        .font_family("monospace")
                        .text_color(MUTED)
                        .text_size(px(11.5)),
                ),
        )
        .child(
            text(move || match report.get().timings[index] {
                Some(elapsed) => format!("{:.1} ms", elapsed.as_secs_f64() * 1000.),
                None => "—".to_owned(),
            })
            .tabular_nums()
            .text_color(move || report.get().step_color(index))
            .text_size(px(13.0)),
        )
}

fn step_divider() -> impl IntoElement {
    view().w_full().h(px(1.0)).bg(MUTED.opacity(0.10))
}

fn field_label(name: impl Fn() -> &'static str + 'static) -> impl IntoElement {
    text(name)
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(13.0))
        .text_color(MUTED)
}

fn controls(model: Model) -> impl IntoElement {
    view()
        .gap(px(12.0))
        .child(
            view()
                .gap(px(6.0))
                .child(field_label(|| tr("Relay address", "中继地址")))
                .child(
                    input()
                        .test_id("relay-url")
                        .label(move || tr("Relay address", "中继地址"))
                        .value(move || model.address.get())
                        .placeholder("wss://relay.example.com/v2/ws")
                        .bg(PANEL)
                        .text_color(INK)
                        .text_size(px(14.0))
                        .font_family("monospace")
                        .h(px(48.0))
                        .px(px(12.0))
                        .border_1()
                        .border_color(MUTED.opacity(0.16))
                        .rounded(px(14.0))
                        .focus(|s| s.border_color(BLUE))
                        .auto_correct(false)
                        .auto_capitalize(AutoCapitalize::None)
                        .keyboard_type(KeyboardType::Url)
                        .return_key_type(ReturnKeyType::Go)
                        .readonly(move || model.running())
                        .on_change(move |value: &str| {
                            model.address.set(value.to_owned());
                            model.report.set(Report::default());
                        })
                        .on_submit(move |_: &str| model.run()),
                ),
        )
        .child(
            button()
                .test_id("run-probe")
                .h(px(48.0))
                .w_full()
                .rounded(px(16.0))
                .items_center()
                .justify_center()
                .bg(AdaptiveColor::rgb(0x3455d9, 0x435fd5))
                .active(|s| s.opacity(0.78))
                .focus_visible(|s| s.border_2().border_color(INK))
                .on_press(move || {
                    if model.running() {
                        if let Some(cancel) = model.cancel.replace(None) {
                            let _ = cancel.send(());
                        }
                    } else {
                        model.run();
                    }
                })
                .child(
                    text(move || match model.report.get().state {
                        State::Running => tr("Cancel", "取消测试"),
                        State::Ready => tr("Test connection", "测试连接"),
                        _ => tr("Test again", "重新测试"),
                    })
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(16.0))
                    .text_color(WHITE),
                ),
        )
        .child(when(
            move || matches!(model.report.get().state, State::Stopped(error) if error != Failure::Cancelled),
            move || {
                text(move || match model.report.get().state {
                    State::Stopped(error) => problem(error),
                    _ => "",
                })
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(RED)
            },
        ))
}

pub(super) fn diagnostic_page(
    model: Model,
    routes: Signal<Vec<Route>>,
    sheet_open: Option<Signal<bool>>,
) -> NavPage {
    let report = model.report;
    let content = view()
        .w_full()
        .max_w(px(540.0))
        .px(px(20.0))
        .pt(px(14.0))
        .pb_safe_area_plus(px(24.0))
        .gap(px(16.0))
        .child(
            text("PENO  /  NSH")
                .font_family("monospace")
                .font_weight(FontWeight::SEMIBOLD)
                .letter_spacing(px(1.1))
                .text_size(px(11.0))
                .text_color(BLUE),
        )
        .child(route(report))
        .child(controls(model))
        .child(
            view()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px(px(2.0))
                        .child(
                            text(move || tr("Connection steps", "连接步骤"))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(13.0))
                                .text_color(INK),
                        )
                        .child(
                            text("relay / v2")
                                .font_family("monospace")
                                .text_color(MUTED)
                                .text_size(px(11.0)),
                        ),
                )
                .child(
                    view()
                        .w_full()
                        .rounded(px(20.0))
                        .bg(PANEL)
                        .border_1()
                        .border_color(MUTED.opacity(0.12))
                        .px(px(14.0))
                        .py(px(4.0))
                        .child(step_row(report, 0, || tr("Connect to relay", "建立连接"), "WebSocket"))
                        .child(step_divider())
                        .child(step_row(report, 1, || tr("Register test devices", "注册测试设备"), "hello → welcome"))
                        .child(step_divider())
                        .child(step_row(report, 2, || tr("Pair and splice", "配对并绑定"), "pair_confirm → splice"))
                        .child(step_divider())
                        .child(step_row(report, 3, || tr("Verify round trip", "校验往返数据"), "data → echo · 32 B")),
                )
                .child(
                    text(move || tr("Both test devices run here. Only random test packets go through the relay. Sockets close after the test.", "本机模拟手机和主机，仅通过中继收发随机测试包。测试结束后自动断开。")
                    )
                    .text_size(px(12.5))
                    .line_height(px(19.0))
                    .text_color(MUTED),
                ),
        );
    header_style(
        nav_page()
            .title(move || report.get().title())
            .header_title(
                text(move || report.get().title())
                    .test_id("result")
                    .text_size(px(17.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(INK),
            )
            .pop_on_back(move || !model.running())
            .on_dismiss(move || {
                model.report.set(Report::default());
                match sheet_open {
                    Some(open) => open.set(false),
                    None => close_diagnostics(routes),
                }
            }),
    )
    .child(
        scroll()
            .flex_1()
            .w_full()
            .keyboard_taps(KeyboardTaps::Handled)
            .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
            .child(
                view()
                    .w_full()
                    .items_center()
                    .pl_safe_area()
                    .pr_safe_area()
                    .child(content),
            ),
    )
}
