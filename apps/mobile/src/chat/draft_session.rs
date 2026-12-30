//! Workspace and agent pickers on a fresh draft chat page.

use super::controls::sheet_body;
use super::*;
use crate::ui::{ICON_CHECK, ICON_CHEVRON_RIGHT, ICON_FOLDER, icon_control, row_control};

impl Chat {
    pub(super) fn open_draft_picker(self, picker: DraftPicker) {
        if self.pending.get_untracked() || self.phase.get_untracked() != Phase::Online {
            return;
        }
        dismiss_keyboard();
        self.draft_picker.set(Some(picker));
    }

    /// The two inline selectors shown above the composer on an untouched draft.
    pub(super) fn draft_selectors(self) -> impl IntoElement {
        when(
            move || {
                self.current
                    .with(|s| s.as_ref().is_some_and(|s| s.draft && s.writable))
            },
            move || {
                let workspace_name = move || self.workspace.get();
                let agent_name = move || {
                    self.current
                        .with(|s| s.as_ref().map(|s| s.agent.clone()).unwrap_or_default())
                };
                let offline = move || self.pending.get() || self.phase.get() != Phase::Online;
                view()
                    .test_id("chat-draft-selectors")
                    .w_full()
                    .gap_2()
                    .child(
                        row_control("chat-draft-workspace")
                            .w_full()
                            .min_h(px(56.))
                            .px_4()
                            .py_2()
                            .gap_3()
                            .rounded_xl()
                            .bg(PANEL)
                            .border_1()
                            .border_color(OUTLINE)
                            .accessibility_label(move || {
                                Some(SharedString::from(format!(
                                    "{}: {}",
                                    i18n::workspace(),
                                    workspace_name()
                                )))
                            })
                            .accessibility_hint(tr("Change workspace", "切换工作区"))
                            .disabled(offline)
                            .on_press(move || self.open_draft_picker(DraftPicker::Workspace))
                            .child(icon(ICON_FOLDER, 20., MUTED))
                            .child(
                                text(i18n::workspace)
                                    .flex_none()
                                    .text_sm()
                                    .text_color(MUTED),
                            )
                            .child(
                                text(workspace_name)
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_base()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(INK),
                            )
                            .child(icon(ICON_CHEVRON_RIGHT, 18., MUTED)),
                    )
                    .child(
                        row_control("chat-draft-agent")
                            .w_full()
                            .min_h(px(56.))
                            .px_4()
                            .py_2()
                            .gap_3()
                            .rounded_xl()
                            .bg(PANEL)
                            .border_1()
                            .border_color(OUTLINE)
                            .accessibility_label(move || {
                                Some(SharedString::from(format!(
                                    "{}: {}",
                                    i18n::agent(),
                                    agent_name()
                                )))
                            })
                            .accessibility_hint(tr("Change agent", "切换智能体"))
                            .disabled(offline)
                            .on_press(move || self.open_draft_picker(DraftPicker::Agent))
                            .child(
                                view()
                                    .flex_none()
                                    .size(px(20.))
                                    .items_center()
                                    .justify_center()
                                    .child(rows::agent_mark(self, 20.)),
                            )
                            .child(text(i18n::agent).flex_none().text_sm().text_color(MUTED))
                            .child(
                                text(agent_name)
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_base()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(INK),
                            )
                            .child(icon(ICON_CHEVRON_RIGHT, 18., MUTED)),
                    )
            },
        )
    }

    pub(super) fn draft_picker_sheet(self) -> impl IntoElement {
        let open = computed(move || self.draft_picker.with(Option::is_some));
        sheet()
            .test_id("chat-draft-picker-sheet")
            .open(move || Some(open.get()))
            .on_open_change(move |event: &SheetEvent| {
                if let SheetEvent::OpenChange(next, _) = event
                    && !*next
                {
                    self.draft_picker.set(None);
                }
            })
            .close_on_swipe(true)
            .accessibility_label(move || {
                Some(SharedString::from(match self.draft_picker.get() {
                    Some(DraftPicker::Agent) => i18n::choose_agent(),
                    _ => i18n::choose_workspace(),
                }))
            })
            .backdrop_style(|s| s.bg(VIEWER.opacity(0.46)))
            .child(when(
                move || self.draft_picker.with(Option::is_some),
                move || self.draft_picker_content(),
            ))
    }

    fn draft_picker_content(self) -> impl IntoElement {
        match self.draft_picker.get_untracked() {
            Some(DraftPicker::Agent) => self.agent_picker_content().into_element(),
            _ => self.workspace_picker_content().into_element(),
        }
    }

    fn picker_heading(self, title: &'static str, close_id: &'static str) -> impl IntoElement {
        view()
            .w_full()
            .flex_row()
            .items_center()
            .pl(px(6.))
            .gap_2()
            .pb_3()
            .child(
                text(title)
                    .flex_1()
                    .min_w_0()
                    .role(AccessibilityRole::Header)
                    .text_size(px(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(INK),
            )
            .child(
                icon_control(close_id)
                    .accessibility_label(tr("Close", "关闭"))
                    .on_press(move || self.draft_picker.set(None))
                    .child(
                        view()
                            .size(px(34.))
                            .rounded_full()
                            .bg(QUIET)
                            .items_center()
                            .justify_center()
                            .child(icon(crate::ui::ICON_CLOSE, 17., MUTED)),
                    ),
            )
    }

    fn workspace_picker_content(self) -> impl IntoElement {
        let query = signal(String::new());
        let show_search = move || self.workspaces.with(|list| list.len() > 5);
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
        sheet_body()
            .test_id("chat-draft-workspace-picker")
            .child(self.picker_heading(i18n::choose_workspace(), "chat-draft-workspace-close"))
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
                scroll()
                    .test_id("chat-draft-workspaces")
                    .w_full()
                    .max_h(move || px((window().height.0 - safe_area().top.0 - 190.).max(160.)))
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
                            view().w_full().gap_1().child(each(
                                move || filtered.get(),
                                |w: &probe::app::Workspace| w.id,
                                move |workspace, _| {
                                    let id = workspace.get_untracked().id;
                                    let selected = move || self.active_workspace.get() == id;
                                    row_control(&format!("chat-draft-workspace-{id}"))
                                        .w_full()
                                        .min_h(px(56.))
                                        .px_4()
                                        .py_2()
                                        .gap_3()
                                        .rounded_xl()
                                        .selected(selected)
                                        .selected_style(|s| s.bg(ACCENT_TINT))
                                        .accessibility_label(move || {
                                            Some(SharedString::from(
                                                workspace.with(|w| w.name.clone()),
                                            ))
                                        })
                                        .on_press(move || {
                                            self.draft_picker.set(None);
                                            self.switch_draft_workspace(id);
                                        })
                                        .child(icon(ICON_FOLDER, 20., MUTED))
                                        .child(
                                            text(move || workspace.with(|w| w.name.clone()))
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_base()
                                                .text_color(INK),
                                        )
                                        .child(when(
                                            move || self.active_workspace.get() == id,
                                            || icon(ICON_CHECK, 20., BLUE),
                                        ))
                                },
                            ))
                        }),
                    ),
            )
    }

    fn agent_picker_content(self) -> impl IntoElement {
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
        sheet_body()
            .test_id("chat-draft-agent-picker")
            .child(self.picker_heading(i18n::choose_agent(), "chat-draft-agent-close"))
            .child(
                scroll()
                    .test_id("chat-draft-agents")
                    .w_full()
                    .max_h(move || px((window().height.0 - safe_area().top.0 - 150.).max(160.)))
                    .child(view().w_full().gap_1().child(each(
                        move || ordered.get(),
                        |entry: &AgentOption| entry.id.clone(),
                        move |entry, _| {
                            let id = entry.get_untracked().id;
                            let selected_id = id.clone();
                            let selected = move || {
                                self.current.with(|s| {
                                    s.as_ref().is_some_and(|s| {
                                        s.agent_id.as_deref() == Some(selected_id.as_str())
                                            || s.agent == selected_id
                                    })
                                })
                            };
                            let check_id = id.clone();
                            let press_id = id.clone();
                            let mark = peno_provider_icons::svg(&id).map(ImageSrc::svg_markup);
                            row_control(&format!("chat-draft-agent-{id}"))
                                .w_full()
                                .min_h(px(64.))
                                .px_4()
                                .py_2()
                                .gap_3()
                                .rounded_xl()
                                .selected(selected)
                                .selected_style(|s| s.bg(ACCENT_TINT))
                                .accessibility_label(move || {
                                    Some(SharedString::from(entry.with(|e| e.name.clone())))
                                })
                                .on_press(move || {
                                    self.draft_picker.set(None);
                                    self.switch_draft_agent(press_id.clone());
                                })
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
                                .child(when(
                                    move || {
                                        self.current.with(|s| {
                                            s.as_ref().is_some_and(|s| {
                                                s.agent_id.as_deref() == Some(check_id.as_str())
                                                    || s.agent == check_id
                                            })
                                        })
                                    },
                                    || icon(ICON_CHECK, 20., BLUE),
                                ))
                        },
                    ))),
            )
    }
}
