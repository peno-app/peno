//! Draft workspace/agent pages and the composer's option pills.

#[cfg(test)]
use super::controls::option_radio;
use super::*;
use crate::ui::row_control;
#[cfg(test)]
use crate::ui::{ICON_CHECK, ICON_FOLDER, feedback_ms};
#[cfg(test)]
use nsh_core::element::AnyElement;

const ICON_CHEVRON_DOWN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;

impl Chat {
    #[cfg(test)]
    pub(super) fn options_workspace_page(self) -> impl IntoElement {
        let query = signal(String::new());
        let show_search = move || self.workspaces.with(|list| list.len() > 5);
        let disabled = move || self.pending.get() || self.phase.get() != Phase::Online;
        let filtered = computed(move || {
            let needle = query.get().trim().to_lowercase();
            let active = self.active_workspace.get();
            let mut list: Vec<probe::app::Workspace> = self.workspaces.with(|items| {
                items
                    .iter()
                    .filter(|w| needle.is_empty() || w.name.to_lowercase().contains(&needle))
                    .cloned()
                    .collect()
            });
            // Keep the selected workspace visible at the top even in a long directory.
            if let Some(at) = list.iter().position(|w| w.id == active) {
                let selected = list.remove(at);
                list.insert(0, selected);
            }
            list
        });
        scroll()
            .test_id("chat-options-workspaces")
            .w_full()
            .max_h(move || px((window().height.0 - safe_area().top.0 - 190.).max(160.)))
            .child(
                view()
                    .w_full()
                    .child(when(show_search, move || {
                        view().w_full().pb_2().child(
                            input()
                                .test_id("chat-draft-workspace-search")
                                .label(i18n::search_workspaces())
                                .placeholder(i18n::search_workspaces())
                                .placeholder_color(|| color(MUTED))
                                .caret_color(|| color(FOCUS))
                                .value(move || query.get())
                                .on_change(move |value: &str| query.set(value.to_owned()))
                                .auto_capitalize(AutoCapitalize::None)
                                .auto_correct(false)
                                .w_full()
                                .min_h(px(48.))
                                .px_3()
                                .rounded_xl()
                                .bg(PANEL)
                                .border_1()
                                .border_color(OUTLINE)
                                .text_base()
                                .text_color(INK),
                        )
                    }))
                    .child(
                        when(
                            move || filtered.with(Vec::is_empty),
                            || {
                                text(i18n::no_matching_workspaces())
                                    .w_full()
                                    .px_4()
                                    .py_6()
                                    .text_center()
                                    .text_base()
                                    .text_color(MUTED)
                            },
                        )
                        .otherwise(move || {
                            nsh_base::radio_group()
                                .w_full()
                                .accessibility_label(i18n::workspace())
                                .child(each(
                                    move || filtered.get(),
                                    |w: &probe::app::Workspace| w.id,
                                    move |workspace, _| {
                                        let id = workspace.get_untracked().id;
                                        let checked = move || self.active_workspace.get() == id;
                                        let title = move || workspace.with(|w| w.name.clone());
                                        option_radio(
                                            format!("chat-draft-workspace-{id}"),
                                            checked,
                                            disabled,
                                            title,
                                            String::new,
                                            Some(ICON_FOLDER),
                                            move || {
                                                self.close_options();
                                                self.switch_draft_workspace(id);
                                            },
                                        )
                                    },
                                ))
                        }),
                    ),
            )
    }

    #[cfg(test)]
    pub(super) fn options_agent_page(self) -> impl IntoElement {
        let disabled = move || self.pending.get() || self.phase.get() != Phase::Online;
        let ordered = computed(move || {
            let current = self
                .current
                .with(|s| s.as_ref().map(|s| (s.agent_id.clone(), s.agent.clone())));
            let mut agents = self.agents.get();
            if let Some((id, name)) = current
                && let Some(at) = agents.iter().position(|a| {
                    id.as_deref() == Some(a.id.as_str())
                        || a.name == name
                        || id.as_deref() == Some(name.as_str())
                })
            {
                let selected = agents.remove(at);
                agents.insert(0, selected);
            }
            agents
        });
        scroll()
            .test_id("chat-options-agents")
            .w_full()
            .max_h(move || px((window().height.0 - safe_area().top.0 - 150.).max(160.)))
            .child(
                nsh_base::radio_group()
                    .w_full()
                    .accessibility_label(i18n::agent())
                    .child(each(
                        move || ordered.get(),
                        |entry: &AgentOption| entry.id.clone(),
                        move |entry, _| {
                            let id = entry.get_untracked().id;
                            let checked = move || {
                                entry.with(|e| {
                                    self.current.with(|s| {
                                        s.as_ref().is_some_and(|s| {
                                            s.agent_id.as_deref() == Some(e.id.as_str())
                                                || s.agent == e.id
                                        })
                                    })
                                })
                            };
                            let press_id = id.clone();
                            let mark = peno_provider_icons::svg(&id).map(ImageSrc::svg_markup);
                            nsh_base::radio()
                                .test_id(&format!("chat-draft-agent-{id}"))
                                .checked(checked)
                                .disabled(disabled)
                                .on_change(move |_: &bool| {
                                    self.close_options();
                                    self.switch_draft_agent(press_id.clone());
                                })
                                .w_full()
                                .min_h(px(64.))
                                .mb_1()
                                .px_4()
                                .py_2()
                                .rounded(px(14.))
                                .flex_row()
                                .items_center()
                                .gap_3()
                                .transition_colors()
                                .duration(feedback_ms)
                                .ease_out()
                                .hover(|s| s.bg(QUIET))
                                .active(|s| s.bg(OUTLINE))
                                .checked_style(|s| s.bg(ACCENT_TINT))
                                .focus_visible(|s| s.outline(px(2.)).outline_color(FOCUS))
                                .child(
                                    view()
                                        .test_id("chat-agent-icon")
                                        .flex_none()
                                        .size(px(40.))
                                        .rounded(px(11.))
                                        .bg(SIDE)
                                        .items_center()
                                        .justify_center()
                                        .child(dynamic(move || match mark.clone() {
                                            Some(src) => svg(src)
                                                .test_id("chat-agent-svg")
                                                .size(px(22.))
                                                .text_color(INK)
                                                .into_element(),
                                            None => text(move || {
                                                entry.with(|e| {
                                                    e.name
                                                        .trim()
                                                        .chars()
                                                        .next()
                                                        .map(|c| c.to_uppercase().collect())
                                                        .unwrap_or_else(|| "?".to_owned())
                                                })
                                            })
                                            .text_base()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(INK)
                                            .into_element(),
                                        })),
                                )
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_1()
                                        .child(
                                            text(move || entry.with(|e| e.name.clone()))
                                                .min_w_0()
                                                .truncate()
                                                .text_base()
                                                .text_color(INK),
                                        )
                                        .child(when(
                                            move || {
                                                entry.with(|e| {
                                                    self.agent.with(|value| {
                                                        value.as_ref().is_some_and(|v| {
                                                            v == &e.name || v == &e.id
                                                        })
                                                    })
                                                })
                                            },
                                            || {
                                                text(i18n::default_agent)
                                                    .text_sm()
                                                    .text_color(MUTED)
                                            },
                                        )),
                                )
                                .child(when(checked, || icon(ICON_CHECK, 20., BLUE)))
                        },
                    )),
            )
    }

    /// Single composer pill: agent mark + model + reasoning effort opens Chat options.
    /// The draft workspace stays visible in the header subtitle and the first Chat options row.
    pub(super) fn composer_pills(self) -> impl IntoElement {
        let disabled = move || self.pending.get() || self.phase.get() != Phase::Online;
        let options_label = move || {
            if self.controls.with(|c| !c.models.is_empty()) {
                let model = self.model_summary();
                if self
                    .controls
                    .with(|c| c.allow_default_effort || !c.effort_options.is_empty())
                {
                    format!("{} · {}", model, self.effort_summary())
                } else {
                    model
                }
            } else if self.controls.with(|c| !c.permission_modes.is_empty()) {
                self.permission_summary()
            } else {
                self.current
                    .with(|s| s.as_ref().map(|s| s.agent.clone()).unwrap_or_default())
            }
        };
        view()
            .test_id("chat-composer-pills")
            .flex_1()
            .min_w_0()
            .flex_row()
            .items_center()
            .gap_2()
            .child(when(
                move || self.has_options(),
                move || {
                    composer_pill(
                        "chat-options-pill",
                        Some(
                            view()
                                .test_id("chat-pill-agent-icon")
                                .flex_none()
                                .size(px(16.))
                                .items_center()
                                .justify_center()
                                .accessibility_elements_hidden(true)
                                .child(rows::agent_mark(self, 16.))
                                .into_element(),
                        ),
                        options_label,
                        move || format!("{}: {}", tr("Chat options", "聊天选项"), options_label()),
                        disabled,
                        move || self.open_options(OptionsPage::Home),
                    )
                },
            ))
    }
}

fn composer_pill(
    id: &'static str,
    leading: Option<AnyElement>,
    label: impl Fn() -> String + Copy + 'static,
    accessibility: impl Fn() -> String + Copy + 'static,
    disabled: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + Copy + 'static,
) -> impl IntoElement {
    let pill = row_control(id)
        .flex_shrink(1.)
        .min_w_0()
        .max_w(px(220.))
        .min_h(px(44.))
        .px_3()
        .gap_2()
        .rounded_full()
        .bg(SIDE)
        .accessibility_label(move || Some(SharedString::from(accessibility())))
        .disabled(disabled)
        .on_press(on_press);
    let pill = match leading {
        Some(mark) => pill.child(mark),
        None => pill,
    };
    pill.child(
        text(label)
            .test_id("chat-pill-label")
            .flex_1()
            .min_w_0()
            .truncate()
            .accessibility_elements_hidden(true)
            .text_size(px(15.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(INK),
    )
    .child(
        view()
            .accessibility_elements_hidden(true)
            .child(icon(ICON_CHEVRON_DOWN, 14., MUTED)),
    )
}
