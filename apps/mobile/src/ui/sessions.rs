//! Shared controls for the workspace and its session list.
use super::*;
use nsh_base::{ButtonElement, MenuPresentation, menu, menu_item};
use probe::app::{AgentOption, Session, Status};
use std::collections::BTreeMap;

pub(crate) const ICON_PLUS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M12 5v14M5 12h14"/></svg>"#;
pub(crate) const ICON_SEARCH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="10.3" cy="10.3" r="6.8"/><path d="M15.5 15.5 21 21"/></svg>"#;
const ICON_PIN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3h12M8 3v7l-4 5h16l-4-5V3M12 15v7"/></svg>"#;
const ICON_CHAT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 18V6a3 3 0 0 1 3-3h11a3 3 0 0 1 3 3v9a3 3 0 0 1-3 3H9l-5 3zM8 8h9m-9 5h5"/></svg>"#;
pub(super) const ICON_SIGNAL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M14.5 3.65A8.6 8.6 0 1 0 20.4 11"/><circle cx="18.6" cy="6.2" r="2.4" stroke="none" fill="currentColor"/></svg>"#;

pub(crate) fn status_color(status: Status) -> AdaptiveColor {
    match status {
        Status::Idle => MUTED,
        Status::Running => BRAND_ORANGE,
        Status::Loading => BLUE,
        Status::Approval => RED,
    }
}

const TILE: f32 = 40.;
const ROW_GAP: f32 = 14.;

fn agent_tile(
    source: impl Fn() -> Option<ImageSrc> + 'static,
    initial: impl Fn() -> String + Copy + 'static,
) -> impl IntoElement {
    view()
        .test_id("chat-agent-icon")
        .accessibility_elements_hidden(true)
        .flex_none()
        .size(px(TILE))
        .rounded(px(11.))
        .bg(SIDE)
        .items_center()
        .justify_center()
        .child(dynamic(move || match source() {
            Some(src) => svg(src)
                .test_id("chat-agent-svg")
                .size(px(22.))
                .text_color(INK)
                .into_element(),
            None => text(initial)
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(INK)
                .into_element(),
        }))
}

fn monogram(name: &str) -> String {
    name.trim()
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".into())
}

fn flag(glyph: &'static str, label: &'static str) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .child(
            view()
                .test_id(if glyph == ICON_PIN {
                    "chat-pin-mark"
                } else {
                    "chat-status-dot"
                })
                .accessibility_elements_hidden(true)
                .child(icon(glyph, 16., BLUE)),
        )
        .child(
            text(label)
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(BLUE),
        )
}

pub(crate) fn session_row(
    session: ReadSignal<Session>,
    source: Memo<Option<ImageSrc>>,
    age: Memo<Option<i18n::SessionAge>>,
) -> ButtonElement {
    let title_row = view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            text(move || session.with(|s| s.title.clone()))
                .flex_1()
                .min_w_0()
                .truncate()
                .style_when(|| font_scale() > 1.3, |s| s.number_of_lines(2))
                .text_base()
                .font_weight(FontWeight::MEDIUM)
                .text_color(INK),
        )
        .child(when(
            move || age.with(Option::is_some),
            move || {
                text(move || age.get().map(|a| a.compact).unwrap_or_default())
                    .flex_none()
                    .tabular_nums()
                    .text_size(px(13.))
                    .text_color(SUBTLE)
            },
        ));
    let status = computed(move || {
        session.with(|s| {
            i18n::session_badge_label(s.status, s.writable).map(|label| {
                let glyph = match s.status {
                    Status::Approval => ICON_SHIELD_CHECK,
                    Status::Running | Status::Loading => ICON_SIGNAL,
                    Status::Idle => ICON_WARNING,
                };
                (glyph, label)
            })
        })
    });
    let pinned = move || session.with(|s| s.pinned);
    let preview = computed(move || {
        session.with(|s| {
            s.last_message
                .as_deref()
                .and_then(peno_chat_presentation::message_preview)
        })
    });
    // With two flags or larger text, keep a full line available for the preview.
    let stacked = move || font_scale() > 1.3 || (status.get().is_some() && pinned());
    let details = view()
        .flex_row()
        .items_center()
        .gap_2()
        .style_when(stacked, |s| s.flex_col().items_start().gap_1())
        .child(when(
            move || status.get().is_some() || pinned(),
            move || {
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(dynamic(move || {
                        status.get().map(|(glyph, label)| flag(glyph, label))
                    }))
                    .child(when(pinned, || {
                        view()
                            .test_id("chat-pin-indicator")
                            .child(flag(ICON_PIN, tr("Pinned", "已置顶")))
                    }))
            },
        ))
        .child(
            text(move || {
                preview
                    .get()
                    .unwrap_or_else(|| i18n::preview_unavailable().to_owned())
            })
            .test_id("chat-last-message")
            .min_w_0()
            .style_when(move || !stacked(), |s| s.flex_1())
            .style_when(stacked, |s| s.w_full())
            .truncate()
            .text_sm()
            .text_color(MUTED),
        );
    row_control(&format!("chat-open-{}", session.with_untracked(|s| s.id)))
        .w_full()
        .px_1()
        .py_3()
        .min_h(px(75.))
        .gap(px(ROW_GAP))
        .accessibility_label(move || {
            session.with(|s| {
                let mut parts = vec![s.title.clone(), s.agent.clone()];
                if let Some(preview) = &s.last_message {
                    parts.push(preview.clone());
                }
                parts.push(i18n::session_access(s.status, s.writable).into());
                if s.pinned {
                    parts.push(tr("Pinned", "已置顶").into());
                }
                if let Some(age) = age.get() {
                    parts.push(age.spoken);
                }
                Some(SharedString::from(parts.join(", ")))
            })
        })
        .child(agent_tile(
            move || source.get(),
            move || session.with(|s| monogram(&s.agent)),
        ))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(title_row)
                .child(details),
        )
}

pub(super) fn hairline() -> View {
    view()
        .accessibility_elements_hidden(true)
        .h(|| px(1. / pixel_ratio().max(1.)))
        .bg(BORDER)
}

pub(crate) fn session_separator() -> impl IntoElement {
    view().px_1().w_full().child(
        hairline()
            .ms(px(TILE + ROW_GAP))
            .test_id("chat-session-divider"),
    )
}

#[derive(Clone, Copy)]
pub(crate) enum Empty {
    Search,
    Workspaces,
    Sessions,
}

// Layers share one viewBox so the orbit, dots and illustration scale together.
const ORBIT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-130 -70 260 140" fill="none" stroke="currentColor" stroke-linecap="round"><path stroke-width="2.3" stroke-dasharray="0.1 19.9" d="M-60 -60h121M-100 -40h201M-120 -20h241M-120 0h241M-120 20h241M-100 40h201M-60 60h121"/><path stroke-width="1.5" stroke-dasharray="3 5" d="M-66 38C-113 32-101-30-38-45S79-45 84-16"/></svg>"#;
const ORBIT_DOTS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-130 -70 260 140" fill="currentColor"><circle cx="-85" cy="-22" r="5"/><circle cx="77" cy="-37" r="9"/></svg>"#;
const FOLDER_BACK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-130 -70 260 140" fill="currentColor"><path d="M-57 26v-51q0-9 9-9h28l11 12h57q9 0 9 9v39Z"/></svg>"#;
const FOLDER_FRONT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-130 -70 260 140" fill="currentColor"><path d="M-56 34l-6-36q-1-7 6-7H56q7 0 6 7l-6 36q-1 8-10 8h-92q-9 0-10-8Z"/></svg>"#;

fn illustration(empty: Empty) -> impl IntoElement {
    let layer = |src, tint| {
        view()
            .absolute()
            .inset_0()
            .items_center()
            .justify_center()
            .child(icon(src, 240., tint))
    };
    view()
        .w(px(240.))
        .h(px(128.))
        .items_center()
        .justify_center()
        .accessibility_elements_hidden(true)
        .child(layer(ORBIT, OUTLINE))
        .child(layer(ORBIT_DOTS, BRAND_ORANGE))
        .child(match empty {
            Empty::Workspaces => view()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .child(layer(FOLDER_BACK, HERO_DARK))
                .child(
                    view()
                        .size(px(66.))
                        .rounded_md()
                        .bg(IVORY)
                        .border_1()
                        .border_color(OUTLINE)
                        .rotate(deg(-9.))
                        .mb_3()
                        .items_center()
                        .pt_2()
                        .child(icon(ICON_COMMAND, 20., HERO_DARK)),
                )
                .child(layer(FOLDER_FRONT, BRAND_ORANGE))
                .child(
                    view()
                        .absolute()
                        .top(px(68.))
                        .child(icon(ICON_PLUS, 22., HERO_DARK)),
                ),
            Empty::Sessions | Empty::Search => view()
                .w(px(84.))
                .h(px(76.))
                .rounded(px(18.))
                .bg(PANEL)
                .border_1()
                .border_color(OUTLINE)
                .items_center()
                .justify_center()
                .child(icon(
                    if matches!(empty, Empty::Search) {
                        ICON_SEARCH
                    } else {
                        ICON_CHAT
                    },
                    40.,
                    INK,
                )),
        })
}

pub(crate) fn empty_state(
    empty: Empty,
    title: impl Fn() -> &'static str + 'static,
    hint: impl Fn() -> &'static str + 'static,
    action: impl IntoElement,
) -> impl IntoElement {
    let compact = || window().height < px(740.) || font_scale() > 1.3 || keyboard_height() > px(0.);
    view()
        .w_full()
        .items_center()
        .px_6()
        .pt_8()
        .pb_4()
        .gap_6()
        .style_when(compact, |s| s.pt_2().gap_3().px_3())
        .child(when(move || !compact(), move || illustration(empty)))
        .child(
            view()
                .w_full()
                .items_center()
                .gap_3()
                .child(
                    text(title)
                        .role(AccessibilityRole::Header)
                        .text_2xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_center()
                        .text_color(INK),
                )
                .child(text(hint).text_base().text_center().text_color(MUTED)),
        )
        .child(action)
}

pub(crate) fn directory_loading() -> impl IntoElement {
    view()
        .test_id("chat-directory-loading")
        .w_full()
        .pt_8()
        .px_1()
        .gap_4()
        .items_center()
        .child(
            view()
                .role(AccessibilityRole::Status)
                .accessible(true)
                .label(i18n::loading_workspaces)
                .accessibility_state(AccessibilityState {
                    busy: true,
                    ..Default::default()
                })
                .accessibility_live_region(|| nsh_core::LiveRegion::Polite)
                .items_center()
                .py_6()
                .gap_4()
                .child(link_progress(36.))
                .child(text(i18n::loading_workspaces).text_base().text_color(MUTED)),
        )
        .children((0..4).map(|i| {
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(ROW_GAP))
                .py_3()
                .accessibility_elements_hidden(true)
                .child(view().size(px(TILE)).rounded_xl().bg(QUIET))
                .child(
                    view()
                        .flex_1()
                        .gap_3()
                        .child(
                            view()
                                .w(relative(if i % 2 == 0 { 0.54 } else { 0.65 }))
                                .h_3()
                                .rounded_full()
                                .bg(QUIET),
                        )
                        .child(view().w(relative(0.9)).h_2().rounded_full().bg(QUIET)),
                )
        }))
}

fn primary_action(id: &str, glyph: &'static str, label: &'static str) -> ButtonElement {
    action_button(id, move || label, Some(glyph), || ActionStyle::Primary)
        .accessibility_label(label)
}

pub(crate) fn empty_desktops(open: impl Fn() + 'static) -> impl IntoElement {
    primary_action("chat-empty-desktops", ICON_MONITOR, i18n::my_desktops()).on_press(open)
}

pub(crate) fn clear_results(clear: impl Fn() + 'static) -> impl IntoElement {
    primary_action("chat-empty-search-clear", ICON_SEARCH, i18n::clear_search()).on_press(clear)
}
#[derive(Clone, Copy)]
pub(crate) enum NewSession {
    Header,
    Empty,
}

#[derive(Clone, Copy)]
pub(crate) struct AgentMenu {
    pub agents: Signal<Vec<AgentOption>>,
    pub default: Signal<Option<String>>,
    pub workspace: Signal<String>,
    pub icons: Signal<BTreeMap<String, String>>,
    pub pending: Signal<bool>,
}

// The header and the empty action share exactly the same agent commands.
pub(crate) fn new_session_button(
    location: NewSession,
    options: AgentMenu,
    create: impl Fn(&str) + Copy + 'static,
) -> impl IntoElement {
    let AgentMenu {
        agents,
        default,
        workspace,
        icons,
        pending,
    } = options;
    let trigger = move || {
        match location {
            NewSession::Header => button()
                .test_id("chat-new")
                .accessibility_label(i18n::new_session())
                .w_12()
                .h_12()
                .items_center()
                .justify_center()
                .rounded_full()
                .transition_opacity()
                .duration(feedback_ms)
                .ease_out()
                .hover(|s| s.opacity(0.92))
                .active(|s| s.opacity(0.82))
                .disabled_style(|s| s.opacity(0.45))
                .focus_visible(|s| s.outline(px(2.)).outline_color(FOCUS))
                .child(
                    view()
                        .size(px(42.))
                        .rounded_full()
                        .bg(BLUE_BUTTON)
                        .items_center()
                        .justify_center()
                        .child(icon(ICON_PLUS, 22., BUTTON_TEXT)),
                ),
            NewSession::Empty => primary_action("chat-new-empty", ICON_PLUS, i18n::new_session())
                .accessibility_label(move || {
                    Some(SharedString::from(if agents.with(Vec::len) > 1 {
                        i18n::new_session_empty_action()
                    } else {
                        i18n::new_session()
                    }))
                }),
        }
        .disabled(move || pending.get() || agents.with(Vec::is_empty))
    };
    when(
        move || agents.with(Vec::len) > 1,
        move || {
            let open = signal(false);
            let prefix = match location {
                NewSession::Header => "chat-agent",
                NewSession::Empty => "chat-empty-agent",
            };
            menu()
                .open(move || Some(open.get()))
                .on_open_change(move |event: &nsh_base::MenuEvent| {
                    if let nsh_base::MenuEvent::OpenChange(next, _) = event {
                        open.set(*next);
                    }
                })
                .presentation(MenuPresentation::Sheet)
                .backdrop_style(|s| s.bg(VIEWER.opacity(0.46)))
                .popup_style(|s| {
                    s.bg(PAPER)
                        .rounded_t(px(26.))
                        .pl_safe_area()
                        .pr_safe_area()
                        .pb_safe_area_plus(px(12.))
                })
                .grabber(true)
                .grabber_style(|s| s.w_full().items_center().pt(px(10.)).pb_1())
                .grabber_content(view().w_10().h(px(5.)).rounded_full().bg(OUTLINE))
                .trigger(trigger().has_popup(true).expanded(move || Some(open.get())))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .ps_5()
                        .pe_3()
                        .pb_2()
                        .child(
                            text(move || {
                                workspace.with(|name| {
                                    if name.is_empty() {
                                        i18n::new_session().to_owned()
                                    } else {
                                        format!("{} · {name}", i18n::new_session())
                                    }
                                })
                            })
                            .role(AccessibilityRole::Header)
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(INK),
                        )
                        .child(close_icon_button(
                            "chat-new-close",
                            tr("Close", "关闭"),
                            move || open.set(false),
                        )),
                )
                .child(each(
                    agents,
                    |entry: &AgentOption| entry.id.clone(),
                    move |entry, _| {
                        let source = move || {
                            entry.with(|e| {
                                icons.with(|items| {
                                    items
                                        .get(&e.id)
                                        .filter(|svg| nsh_core::svg::size(svg.as_bytes()).is_ok())
                                        .map(|svg| ImageSrc::svg_markup(svg))
                                })
                            })
                        };
                        let is_default = move || {
                            entry.with(|e| {
                                default.with(|value| {
                                    value.as_ref().is_some_and(|v| v == &e.name || v == &e.id)
                                })
                            })
                        };
                        menu_item()
                            .test_id(&format!("{prefix}-{}", entry.get_untracked().id))
                            .disabled(pending)
                            .on_select(move || create(&entry.get_untracked().id))
                            .w_full()
                            .min_h(px(64.))
                            .px_5()
                            .py_2()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .transition_colors()
                            .duration(feedback_ms)
                            .ease_out()
                            .focus_visible(|s| s.outline(px(2.)).outline_color(FOCUS))
                            .hover(|s| s.bg(QUIET))
                            .active(|s| s.bg(ACCENT_TINT))
                            .child(agent_tile(source, move || {
                                entry.with(|e| monogram(&e.name))
                            }))
                            .child(
                                view()
                                    .min_w_0()
                                    .flex_1()
                                    .gap_1()
                                    .child(
                                        text(move || entry.with(|e| e.name.clone()))
                                            .text_base()
                                            .text_color(INK),
                                    )
                                    .child(when(is_default, || {
                                        text(i18n::default_agent).text_sm().text_color(MUTED)
                                    })),
                            )
                            .child(icon(ICON_CHEVRON_RIGHT, 18., MUTED))
                    },
                ))
        },
    )
    .otherwise(move || {
        trigger().on_press(move || {
            if let [agent] = agents.get_untracked().as_slice() {
                create(&agent.id);
            }
        })
    })
}
pub(crate) fn search_button(open: impl Fn() + 'static) -> impl IntoElement {
    row_control("chat-search-open")
        .w_12()
        .justify_center()
        .rounded_full()
        .accessibility_label(i18n::search_sessions())
        .on_press(open)
        .child(icon(ICON_SEARCH, 22., INK))
}

pub(crate) fn cancel_button(cancel: impl Fn() + 'static) -> impl IntoElement {
    row_control("chat-search-cancel")
        .px_2()
        .rounded_xl()
        .on_press(cancel)
        .child(text(i18n::cancel).text_base().text_color(BLUE))
}

pub(crate) fn search_field(query: Signal<Option<String>>) -> impl IntoElement {
    let field = element_ref();
    // NavPage caps the title slot at the space left by the localized Cancel button.
    let android = os() == nsh_core::platform::Os::Android;
    let target = if android { px(48.) } else { px(44.) };
    view()
        .test_id("chat-search-bar")
        .min_w_0()
        .when(!android, |v| v.pe_3())
        .h(target)
        .justify_center()
        .when(!reduce_motion(), |v| {
            let reveal = motion().entering(
                MotionSpec::new(KeyframeTiming::new(FAST_MS).easing(Easing::EaseOut))
                    .values(MotionChannel::Opacity, [0., 1.]),
            );
            v.bind_motion(&reveal)
        })
        .child(
            view()
                .w_full()
                .h(target)
                .flex_row()
                .items_center()
                .gap_2()
                .ps_3()
                .rounded(px(9.))
                .bg(PANEL)
                .border_1()
                .border_color(OUTLINE)
                .focus_within(|s| s.outline(px(1.5)).outline_color(FOCUS))
                .child(icon(ICON_SEARCH, 18., MUTED))
                .child(
                    input()
                        .test_id("chat-search")
                        .element_ref(&field)
                        .role(AccessibilityRole::Search)
                        .auto_focus(true)
                        .auto_capitalize(AutoCapitalize::None)
                        .auto_correct(false)
                        .return_key_type(ReturnKeyType::Search)
                        .label(i18n::search_sessions)
                        .placeholder(i18n::search_sessions)
                        .placeholder_color(|| color(MUTED))
                        .caret_color(|| color(BLUE))
                        .value(move || query.get().unwrap_or_default())
                        .on_change(move |value: &str| query.set(Some(value.to_owned())))
                        .w(|| window().width)
                        .flex_auto()
                        .min_w_0()
                        .h(target)
                        .text_base()
                        .text_color(INK),
                )
                .child(when(
                    move || query.with(|q| q.as_ref().is_some_and(|q| !q.is_empty())),
                    move || {
                        button()
                            .test_id("chat-search-clear")
                            .accessibility_label(i18n::clear_search())
                            .size(target)
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded_lg()
                            .transition_opacity()
                            .duration(feedback_ms)
                            .ease_out()
                            .hover(|s| s.opacity(0.85))
                            .active(|s| s.opacity(0.55))
                            .focus_visible(|s| s.outline(px(2.)).outline_color(FOCUS))
                            .on_press(move || {
                                query.set(Some(String::new()));
                                // Apply the cleared value even while an IME has marked text.
                                field.commit_composition();
                                field.focus();
                            })
                            .child(icon(ICON_CLOSE, 18., MUTED))
                    },
                )),
        )
}
