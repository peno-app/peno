//! Shared controls for the workspace and its session list.
use super::*;
use nsh_base::{ButtonElement, MenuPresentation, menu, menu_item};
use probe::app::{AgentOption, Session, Status};

pub(crate) const ICON_PLUS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M12 5v14"/><path d="M5 12h14"/></svg>"#;
pub(crate) const ICON_SEARCH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>"#;

fn feedback() -> f32 {
    if reduce_motion() { 0. } else { INSTANT_MS }
}

pub(super) fn control(id: &str) -> ButtonElement {
    button()
        .test_id(id)
        .min_h_12()
        .items_center()
        .flex_row()
        .transition_colors()
        .duration(feedback)
        .ease_out()
        .hover(|s| s.bg(BLUE.opacity(0.06)))
        .active(|s| s.bg(BLUE.opacity(0.14)))
        .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
        .disabled_style(|s| s.opacity(0.4))
}

pub(crate) fn status_color(status: Status) -> AdaptiveColor {
    match status {
        Status::Idle => MUTED,
        Status::Running => BRAND_ORANGE,
        Status::Loading => BLUE,
        Status::Approval => RED,
    }
}

/// Leading 34 pt agent icon tile in the session card row.
fn agent_icon_tile(src: ImageSrc) -> impl IntoElement {
    const SIZE: f32 = 34.;
    view()
        .test_id("chat-agent-icon")
        .accessibility_elements_hidden(true)
        .flex_none()
        .size(px(SIZE))
        .rounded(px(10.))
        .bg(MUTED.opacity(0.10))
        .items_center()
        .justify_center()
        .text_color(INK)
        .child(svg(src).flex_none().size(px(21.)))
}

pub(crate) fn session_row(
    session: ReadSignal<Session>,
    source: Memo<Option<ImageSrc>>,
    age: Memo<Option<i18n::SessionAge>>,
) -> ButtonElement {
    let status = move || session.with(|s| i18n::session_access(s.status, s.writable));
    let badge_text = move || session.with(|s| i18n::session_badge_label(s.status, s.writable));
    let tint = move || session.with(|s| status_color(s.status));
    let initial = move || {
        session.with(|s| {
            s.agent
                .chars()
                .next()
                .map(|c| c.to_uppercase().collect::<String>())
                .filter(|c| !c.trim().is_empty())
                .unwrap_or_else(|| "A".into())
        })
    };
    let leading_tile = view().flex_none().size(px(34.)).child(
        when(
            move || source.get().is_some(),
            move || {
                view()
                    .w(px(34.))
                    .h(px(34.))
                    .child(dynamic(move || source.get().map(agent_icon_tile)))
            },
        )
        .otherwise(move || {
            view()
                .test_id("chat-agent-icon")
                .accessibility_elements_hidden(true)
                .size(px(34.))
                .rounded(px(10.))
                .bg(ACCENT_TINT)
                .items_center()
                .justify_center()
                .child(
                    text(initial)
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(BLUE),
                )
        }),
    );

    let title_row = view()
        .flex_row()
        .items_center()
        .gap(px(7.))
        .child(
            view()
                .test_id("chat-status-dot")
                .accessibility_elements_hidden(true)
                .flex_none()
                .size(px(7.))
                .rounded_full()
                .bg(tint),
        )
        .child(
            text(move || session.with(|s| s.title.clone()))
                .flex_1()
                .min_w_0()
                .truncate()
                .style_when(|| font_scale() > 1.3, |s| s.number_of_lines(2))
                .text_size(px(15.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(INK),
        )
        .child(when(
            move || age.with(Option::is_some),
            move || {
                text(move || age.get().map(|a| a.compact).unwrap_or_default())
                    .flex_none()
                    .tabular_nums()
                    .text_xs()
                    .text_color(MUTED)
            },
        ));

    let details = view()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .child(when(
            move || badge_text().is_some(),
            move || {
                let fg_color = move || {
                    let status = session.with(|s| s.status);
                    if status == Status::Approval {
                        RED
                    } else {
                        BLUE
                    }
                };
                view()
                    .flex_none()
                    .py(px(1.5))
                    .px(px(6.))
                    .rounded(px(6.))
                    .bg(move || fg_color().opacity(0.10))
                    .child(
                        text(move || badge_text().unwrap_or(""))
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(fg_color),
                    )
            },
        ))
        .child(when(
            move || session.with(|s| s.pinned),
            || {
                view()
                    .flex_none()
                    .py(px(1.5))
                    .px(px(6.))
                    .rounded(px(6.))
                    .bg(ACCENT_TINT)
                    .child(
                        text(|| tr("Pinned", "已置顶"))
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(BLUE),
                    )
            },
        ))
        .child(
            text(move || {
                session.with(|s| {
                    s.last_message
                        .as_deref()
                        .unwrap_or_else(|| i18n::preview_unavailable())
                        .to_owned()
                })
            })
            .test_id("chat-last-message")
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(px(13.))
            .text_color(MUTED),
        );

    control(&format!("chat-open-{}", session.with_untracked(|s| s.id)))
        .w_full()
        .px(px(14.))
        .py(px(11.))
        .border_l(px(3.))
        .border_l_color(move || {
            if session.with(|s| s.status == Status::Running) {
                BRAND_ORANGE
            } else {
                PANEL.opacity(0.)
            }
        })
        .bg(move || {
            if session.with(|s| s.status == Status::Running) {
                ACCENT_TINT.opacity(0.28)
            } else {
                PANEL
            }
        })
        .flex_row()
        .items_center()
        .gap(px(11.))
        .accessibility_label(move || {
            session.with(|s| {
                let mut parts = vec![s.title.clone(), s.agent.clone()];
                if let Some(preview) = &s.last_message {
                    parts.push(preview.clone());
                }
                parts.push(status().into());
                if s.pinned {
                    parts.push(tr("Pinned", "已置顶").into());
                }
                if let Some(age) = age.get() {
                    parts.push(age.spoken);
                }
                Some(SharedString::from(parts.join(", ")))
            })
        })
        .child(leading_tile)
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap(px(5.))
                .child(title_row)
                .child(details),
        )
}

fn hairline() -> View {
    view()
        .accessibility_elements_hidden(true)
        .h(|| px(1. / pixel_ratio().max(1.)))
        .bg(MUTED.opacity(0.35))
}

pub(crate) fn separator() -> impl IntoElement {
    hairline().ms_5()
}

pub(crate) fn session_separator() -> impl IntoElement {
    // Aligns with the title after card inset (14) + icon tile (34) + gap (11) = 59 pt.
    view().ps(px(62.)).w_full().child(
        view()
            .w_full()
            .h(|| px(1. / pixel_ratio().max(1.)))
            .bg(MUTED.opacity(0.2))
            .test_id("chat-session-divider"),
    )
}

/// Primary or secondary action button inside an empty-state card.
/// Multi-agent mode opens the same sheet menu as the navigation bar's `+`.
pub(crate) fn empty_new_session_button(
    id: &'static str,
    primary: bool,
    agents: Signal<Vec<AgentOption>>,
    pending: Signal<bool>,
    create: impl Fn(&str) + Copy + 'static,
) -> impl IntoElement {
    let trigger = move || {
        button()
            .test_id(id)
            .accessibility_label(i18n::new_session())
            .w_full()
            .h(px(48.))
            .rounded(px(14.))
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .transition_colors()
            .duration(feedback())
            .ease_out()
            .bg(if primary {
                BLUE_BUTTON
            } else {
                BLUE.opacity(0.09)
            })
            .hover(|s| {
                s.bg(if primary {
                    BLUE_BUTTON.opacity(0.9)
                } else {
                    BLUE.opacity(0.15)
                })
            })
            .active(|s| {
                s.bg(if primary {
                    BLUE_BUTTON.opacity(0.82)
                } else {
                    BLUE.opacity(0.2)
                })
            })
            .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
            .disabled(move || pending.get() || agents.with(Vec::is_empty))
            .disabled_style(|s| s.opacity(0.45))
            .child(icon(
                ICON_PLUS,
                18.,
                if primary { BUTTON_TEXT } else { BLUE },
            ))
            .child(
                text(i18n::new_session())
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if primary { BUTTON_TEXT } else { BLUE }),
            )
    };
    when(
        move || agents.with(Vec::len) > 1,
        move || {
            menu()
                .presentation(MenuPresentation::Sheet)
                .backdrop_style(|s| s.bg(INK.opacity(0.32)))
                .popup_class("rounded-t-2xl")
                .popup_style(|s| {
                    s.bg(PANEL)
                        .pt_2()
                        .pl_safe_area()
                        .pr_safe_area()
                        .pb_safe_area()
                })
                .trigger(trigger().has_popup(true))
                .child(each(
                    agents,
                    |entry: &AgentOption| entry.id.clone(),
                    move |entry, _| {
                        menu_item()
                            .test_id(&format!("chat-empty-agent-{}", entry.get_untracked().id))
                            .disabled(pending)
                            .on_select(move || create(&entry.get_untracked().id))
                            .w_full()
                            .min_h_12()
                            .px_5()
                            .py_3()
                            .justify_center()
                            .transition_colors()
                            .duration(feedback())
                            .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
                            .hover(|s| s.bg(BLUE.opacity(0.06)))
                            .active(|s| s.bg(BLUE.opacity(0.14)))
                            .child(text(move || entry.get().name).text_base().text_color(INK))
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

fn icon_button(id: &str, label: &'static str, glyph: &'static str) -> ButtonElement {
    control(id)
        .w_12()
        .justify_center()
        .rounded_full()
        .accessibility_label(label)
        .child(icon(glyph, 22., BLUE))
}

pub(crate) fn search_button(open: impl Fn() + 'static) -> impl IntoElement {
    icon_button("chat-search-open", i18n::search_sessions(), ICON_SEARCH).on_press(open)
}

fn new_session_trigger() -> ButtonElement {
    icon_button("chat-new", i18n::new_session(), ICON_PLUS)
        .size(px(38.))
        .bg(ACCENT_TINT)
}

pub(crate) fn cancel_button(cancel: impl Fn() + 'static) -> impl IntoElement {
    control("chat-search-cancel")
        .px_2()
        .rounded_xl()
        .on_press(cancel)
        .child(text(i18n::cancel).text_base().text_color(BLUE))
}

pub(crate) fn search_field(query: Signal<Option<String>>) -> impl IntoElement {
    let field = element_ref();
    // Request the available title slot. NavPage caps it at the space left
    // by the system insets and the localized Cancel button.
    let android = os() == nsh_core::platform::Os::Android;
    let target = if android { px(48.) } else { px(44.) };
    let keyboard_focus =
        move || input_modality() == Some(nsh_core::platform::InputModality::Keyboard);
    view()
        .test_id("chat-search-bar")
        .min_w_0()
        // The iOS bar draws the native Cancel capsule beyond its text bounds.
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
                .h_10()
                .flex_row()
                .items_center()
                .gap_2()
                .ps_3()
                .rounded_full()
                .bg(MUTED.opacity(0.10))
                .focus_within(move |s| {
                    s.outline(px(1.)).outline_color(move || {
                        if keyboard_focus() {
                            BLUE
                        } else {
                            BLUE.opacity(0.)
                        }
                    })
                })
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
                            .w(target)
                            .h(target)
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .transition_opacity()
                            .duration(feedback)
                            .ease_out()
                            .hover(|s| s.opacity(0.85))
                            .active(|s| s.opacity(0.55))
                            .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
                            .on_press(move || {
                                query.set(Some(String::new()));
                                // Apply the cleared value even while an IME has marked text.
                                field.commit_composition();
                                field.focus();
                            })
                            .child(
                                view()
                                    .w_5()
                                    .h_5()
                                    .rounded_full()
                                    .bg(MUTED)
                                    .items_center()
                                    .justify_center()
                                    .child(icon(ICON_CLOSE, 16., PANEL)),
                            )
                    },
                )),
        )
}

/// Android and headless fallback for the native iOS bar menu. Each item is
/// a creation command, not a preference that has to be confirmed afterwards.
pub(crate) fn new_session_button(
    agents: Signal<Vec<AgentOption>>,
    pending: Signal<bool>,
    create: impl Fn(&str) + Copy + 'static,
) -> impl IntoElement {
    let trigger =
        move || new_session_trigger().disabled(move || pending.get() || agents.with(Vec::is_empty));
    when(
        move || agents.with(Vec::len) > 1,
        move || {
            menu()
                .presentation(MenuPresentation::Sheet)
                .backdrop_style(|s| s.bg(INK.opacity(0.32)))
                .popup_class("rounded-t-2xl")
                .popup_style(|s| {
                    s.bg(PANEL)
                        .pt_2()
                        .pl_safe_area()
                        .pr_safe_area()
                        .pb_safe_area()
                })
                .trigger(trigger().has_popup(true))
                .child(each(
                    agents,
                    |entry: &AgentOption| entry.id.clone(),
                    move |entry, _| {
                        menu_item()
                            .test_id(&format!("chat-agent-{}", entry.get_untracked().id))
                            .disabled(pending)
                            .on_select(move || create(&entry.get_untracked().id))
                            .w_full()
                            .min_h_12()
                            .px_5()
                            .py_3()
                            .justify_center()
                            .transition_colors()
                            .duration(feedback)
                            .ease_out()
                            .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
                            .hover(|s| s.bg(BLUE.opacity(0.06)))
                            .active(|s| s.bg(BLUE.opacity(0.14)))
                            .child(text(move || entry.get().name).text_base().text_color(INK))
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
