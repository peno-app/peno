//! Shared controls for the workspace and its session list.
use super::*;
use nsh_base::{ButtonElement, MenuPresentation, menu, menu_item};
use probe::app::{AgentOption, Session, Status};

pub(crate) const ICON_PLUS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M12 5v14"/><path d="M5 12h14"/></svg>"#;
pub(crate) const ICON_SEARCH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>"#;
pub(super) const FOLDER: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 20a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2z"/></svg>"#;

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
        Status::Running => GREEN,
        Status::Loading => BLUE,
        Status::Approval => RED,
    }
}

// Match the compact agent_icon_tile in desktop Settings.
fn agent_icon_tile(src: ImageSrc) -> impl IntoElement {
    const SIZE: f32 = 24.;
    view()
        .test_id("chat-agent-icon")
        .accessibility_elements_hidden(true)
        .flex_none()
        .size(px(SIZE))
        .rounded(px(SIZE * 0.28))
        .bg(|| nsh_base::theme().muted.opacity(0.8))
        .items_center()
        .justify_center()
        .text_color(|| nsh_base::theme().foreground)
        .child(svg(src).flex_none().size(px(SIZE * 0.66)))
}

pub(crate) fn session_row(
    session: ReadSignal<Session>,
    source: Memo<Option<ImageSrc>>,
    age: Memo<Option<i18n::SessionAge>>,
) -> ButtonElement {
    let status = move || session.with(|s| i18n::session_access(s.status, s.writable));
    let tint = move || session.with(|s| status_color(s.status));
    let title = view()
        .flex_row()
        .items_center()
        .gap_4()
        .child(
            view()
                .test_id("chat-status-dot")
                .accessibility_elements_hidden(true)
                .flex_none()
                .size_2()
                .rounded_full()
                .bg(tint),
        )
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
        .child(dynamic(move || source.get().map(agent_icon_tile)));
    let details = view()
        .ps_6() // Align with the title after the status dot and its gap.
        .flex_row()
        .items_start()
        .gap_3()
        .child(
            view()
                .flex_1()
                .min_w_0()
                .flex_row()
                .flex_wrap()
                .gap_x_2()
                .child(when(
                    move || session.with(|s| s.last_message.is_some() || s.status == Status::Idle),
                    move || {
                        text(move || {
                            session.with(|s| {
                                s.last_message
                                    .as_deref()
                                    .unwrap_or_else(|| i18n::preview_unavailable())
                                    .to_owned()
                            })
                        })
                        .test_id("chat-last-message")
                        .flex_auto()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .text_color(MUTED)
                    },
                ))
                .child(when(
                    move || session.with(|s| !s.writable || s.status != Status::Idle),
                    move || text(status).text_sm().text_color(tint),
                ))
                .child(when(
                    move || session.with(|s| s.pinned),
                    || text(|| tr("Pinned", "已置顶")).text_sm().text_color(BLUE),
                )),
        )
        .child(when(
            move || age.with(Option::is_some),
            move || {
                text(move || age.get().map(|a| a.compact).unwrap_or_default())
                    .flex_none()
                    .tabular_nums()
                    .text_sm()
                    .text_color(MUTED)
            },
        ));
    control(&format!("chat-open-{}", session.with_untracked(|s| s.id)))
        .w_full()
        .px_5()
        .py_2p5()
        .flex_col()
        .items_stretch()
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
        .child(title)
        .child(details)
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
    // Match the row insets and start after the status dot, at the title edge.
    view()
        .px_5()
        .child(hairline().ms_6().test_id("chat-session-divider"))
}

pub(crate) fn workspace(
    name: Signal<String>,
    count: Signal<usize>,
    sessions: Memo<Option<String>>,
    open: impl Fn() + 'static,
) -> impl IntoElement {
    let title = move || {
        let title = name.get();
        if title.is_empty() {
            i18n::current_workstation().to_owned()
        } else {
            title
        }
    };
    let workstations = computed(move || i18n::workstation_count(count.get()));
    let large = move || font_scale() > 1.3;
    control("chat-devices")
        .w_full()
        .px_5()
        .py_3()
        .gap_2()
        .bg(PAPER)
        .accessibility_label(move || {
            Some(
                i18n::workspace_label(&title(), sessions.get().as_deref(), &workstations.get())
                    .into(),
            )
        })
        .accessibility_hint(i18n::view_workstations())
        .on_press(open)
        .child(
            view()
                .flex_none()
                .size_10()
                .rounded_xl()
                .bg(BLUE.opacity(0.10))
                .items_center()
                .justify_center()
                .me_1()
                .child(icon(FOLDER, 24., BLUE)),
        )
        .child(
            view()
                .flex_1()
                .min_w_0()
                .flex_row()
                .items_center()
                .gap_2()
                .style_when(large, |s| s.flex_col().items_start().gap_1())
                .child(
                    view()
                        .flex_auto()
                        .min_w_0()
                        .style_when(large, |s| s.flex_none().w_full())
                        .child(
                            text(title)
                                .truncate()
                                .style_when(large, |s| s.number_of_lines(2))
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(INK),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .flex_wrap()
                                .gap_x_3()
                                .child(when(
                                    move || sessions.with(Option::is_some),
                                    move || {
                                        text(move || sessions.get().unwrap_or_default())
                                            .tabular_nums()
                                            .text_sm()
                                            .text_color(MUTED)
                                    },
                                ))
                                .child(text(i18n::connected).text_sm().text_color(GREEN)),
                        ),
                )
                .child(
                    text(move || workstations.get())
                        .flex_none()
                        .tabular_nums()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(BLUE),
                ),
        )
        .child(icon(ICON_CHEVRON_RIGHT, 16., BLUE))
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
    let trigger = move || {
        icon_button("chat-new", i18n::new_session(), ICON_PLUS)
            .disabled(move || pending.get() || agents.with(Vec::is_empty))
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
