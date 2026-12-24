use super::*;
use crate::ui::{folders, sessions as ui};
use probe::app::Workspace;

fn session_row(
    row: ReadSignal<Session>,
    agent_icons: Memo<BTreeMap<String, ImageSrc>>,
    clock: Signal<u64>,
    pending: Signal<bool>,
    open: impl Fn() + 'static,
) -> impl IntoElement {
    let source = computed(move || {
        row.with(|s| {
            let id = s.agent_id.as_ref()?;
            agent_icons.with(|icons| icons.get(id).cloned())
        })
    });
    let age = computed(move || i18n::session_age(row.with(|s| s.updated_at_ms), clock.get()));
    ui::session_row(row, source, age)
        .disabled(pending)
        .on_press(open)
}

impl Chat {
    fn begin_search(self) {
        self.query.set(Some(String::new()));
    }

    fn cancel_search(self) {
        dismiss_keyboard();
        self.query.set(None);
    }

    pub(super) fn session_search(self) -> impl IntoElement {
        effect(move || {
            if self.routes.with(|r| r.last() == Some(&Route::Home)) {
                on_key_with(
                    "escape",
                    KeyOptions {
                        when: nsh_core::keymap::When::Always,
                        for_focus: true,
                        ..Default::default()
                    },
                    move |_| self.cancel_search(),
                );
                on_back_press(move || {
                    self.cancel_search();
                    true
                });
            }
        });
        ui::search_field(self.query)
    }

    pub(super) fn session_header_items(self, searching: bool) -> Vec<HeaderItem> {
        if self.phase.get() != Phase::Online {
            return Vec::new();
        }
        if searching {
            return vec![
                HeaderItem::new(i18n::cancel())
                    .key("chat-search-cancel")
                    .on_press(move || self.cancel_search()),
            ];
        }
        let agents = self.agents.get();
        let add = HeaderItem::symbol("plus")
            .key("chat-new")
            .label(i18n::new_session())
            .disabled(self.pending.get() || agents.is_empty());
        let add = match agents.as_slice() {
            [] => add,
            [only] => {
                let id = only.id.clone();
                add.on_press(move || self.create_session(&id))
            }
            _ => {
                let default = self.agent.get();
                add.menu(agents.into_iter().map(|agent| {
                    let is_default = default
                        .as_ref()
                        .is_some_and(|name| name == &agent.name || name == &agent.id);
                    let item =
                        MenuItem::new(agent.name).on_select(move || self.create_session(&agent.id));
                    if is_default {
                        item.subtitle(i18n::default_agent())
                    } else {
                        item
                    }
                }))
            }
        };
        // UIKit places the first trailing item at the outer edge.
        vec![
            add,
            HeaderItem::symbol("magnifyingglass")
                .key("chat-search-open")
                .label(i18n::search_sessions())
                .on_press(move || self.begin_search()),
        ]
    }

    pub(super) fn session_actions(self, searching: Memo<bool>) -> impl IntoElement {
        when(searching, move || {
            ui::cancel_button(move || self.cancel_search())
        })
        .otherwise(move || {
            view()
                .flex_row()
                .items_center()
                .child(ui::search_button(move || self.begin_search()))
                .child(ui::new_session_button(
                    self.agents,
                    self.pending,
                    move |id| self.create_session(id),
                ))
        })
    }

    fn session_list_header(self, searching: Memo<bool>) -> impl IntoElement {
        let limited_search = move || searching.get() && self.sessions_truncated.get();
        let no_agent =
            move || self.agents.with(Vec::is_empty) && !self.sessions.with(Vec::is_empty);
        view()
            .w_full()
            .child(when(limited_search, || {
                text(|| tr("Recent sessions only", "仅显示最近会话"))
                    .px_5()
                    .py_2()
                    .text_sm()
                    .text_color(MUTED)
            }))
            .child(when(no_agent, || {
                text(|| request_error(Problem::NoAgent))
                    .px_5()
                    .py_2()
                    .text_sm()
                    .text_color(MUTED)
            }))
            .child(when(move || limited_search() || no_agent(), ui::separator))
    }

    fn empty_list(self) -> impl IntoElement {
        let copy = computed(move || {
            i18n::empty_session_list(
                self.workspace.with(String::is_empty) && self.pending.get(),
                self.query.with(Option::is_some),
                !self.agents.with(Vec::is_empty),
            )
        });
        view()
            .w_full()
            .items_center()
            .px_5()
            .py_12()
            .gap_2()
            .child(
                text(move || copy.get().0)
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(INK),
            )
            .child(
                text(move || copy.get().1)
                    .text_sm()
                    .text_center()
                    .text_color(MUTED),
            )
    }

    pub(super) fn index(self, searching: Memo<bool>) -> impl IntoElement {
        let now_ms = || chrono::Utc::now().timestamp_millis() as u64;
        let clock = signal(now_ms());
        set_interval(Duration::from_secs(60), move || clock.set(now_ms()));
        // Decode once per provider when the desktop changes the catalog, not per row.
        let agent_icons = computed(move || {
            self.agent_icons.with(|icons| {
                icons
                    .iter()
                    .filter(|(_, svg)| nsh_core::svg::size(svg.as_bytes()).is_ok())
                    .map(|(id, svg)| (id.clone(), ImageSrc::svg_markup(svg)))
                    .collect::<BTreeMap<_, _>>()
            })
        });
        let filtered = computed(move || {
            let query = self
                .query
                .with(|q| q.as_deref().unwrap_or_default().trim().to_lowercase());
            self.sessions.with(|rows| {
                rows.iter()
                    .enumerate()
                    .filter(|(_, session)| {
                        query.is_empty()
                            || session.title.to_lowercase().contains(&query)
                            || session.agent.to_lowercase().contains(&query)
                    })
                    .map(|(index, session)| (index, session.id))
                    .collect::<Vec<_>>()
            })
        });
        let session_list = move || {
            list(
                move || filtered.with(Vec::len),
                move |at| {
                    // A test id is static in NSH. Key the button inside the recycled
                    // cell so it follows its session, including after filtering.
                    each(
                        move || {
                            filtered.with(|rows| {
                                self.sessions.with(|sessions| {
                                    rows.get(at.index())
                                        .and_then(|&(index, _)| sessions.get(index))
                                        .cloned()
                                        .into_iter()
                                        .collect::<Vec<_>>()
                                })
                            })
                        },
                        |s: &Session| s.id,
                        move |row, _| {
                            let session = row.get_untracked().id;
                            session_row(row, agent_icons, clock, self.pending, move || {
                                dismiss_keyboard();
                                self.request(Command::Open { session });
                            })
                        },
                    )
                },
            )
            .viewport(ListViewport::Parent)
            .key_at(move |i| filtered.with(|rows| rows.get(i).map(|&(_, id)| id)))
            // The title and preview scale with Dynamic Type, but the row padding does not.
            .estimated_item_size(|| px(20. + 44. * font_scale().max(1.)))
            .separator(ui::session_separator)
            .header(self.session_list_header(searching))
            .empty(self.empty_list())
            .w_full()
        };
        let groups = move || {
            list(
                move || self.workspaces.with(Vec::len),
                move |at| {
                    each(
                        move || {
                            self.workspaces.with(|items| {
                                items
                                    .get(at.index())
                                    .cloned()
                                    .into_iter()
                                    .collect::<Vec<_>>()
                            })
                        },
                        |item: &Workspace| item.id,
                        move |item, _| {
                            let id = item.with_untracked(|w| w.id);
                            let selected = computed(move || self.active_workspace.get() == id);
                            let expanded =
                                computed(move || selected.get() && !self.workspace_collapsed.get());
                            let detail = computed(move || {
                                if self.workspace_target.get() == Some(id) {
                                    return Some(i18n::loading_sessions().into());
                                }
                                if !selected.get() || self.workspace.with(String::is_empty) {
                                    return None;
                                }
                                Some(i18n::session_count(
                                    self.sessions.with(Vec::len),
                                    self.sessions_truncated.get(),
                                ))
                            });
                            folders::workspace(
                                item,
                                folders::Group {
                                    selected,
                                    expanded,
                                    detail,
                                    pending: self.pending,
                                },
                                move || self.toggle_workspace(id),
                                when(selected, session_list),
                            )
                        },
                    )
                },
            )
            .test_id("chat-folders")
            .element_ref(&self.workspace_list)
            .key_at(move |i| self.workspaces.with(|items| items.get(i).map(|w| w.id)))
            .estimated_item_size(px(48.))
            .viewport(ListViewport::Parent)
            .empty(when(
                move || self.error.with(String::is_empty),
                move || {
                    text(move || {
                        if self.pending.get() {
                            i18n::loading_workspaces()
                        } else {
                            i18n::empty_folders()
                        }
                    })
                    .px_5()
                    .py_4()
                    .text_sm()
                    .text_color(MUTED)
                },
            ))
            .w_full()
        };
        view()
            .w_full()
            .flex_1()
            .child(
                scroll()
                    .test_id("chat-sessions")
                    .keyboard_taps(KeyboardTaps::Handled)
                    .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
                    .flex_1()
                    .w_full()
                    .child(
                        view()
                            .w_full()
                            .pb_safe_area()
                            .child(when(searching, session_list).otherwise(groups)),
                    ),
            )
            .child(when(
                move || !self.error.with(String::is_empty),
                move || view().px_5().pb_safe_area().child(self.error_view()),
            ))
    }
}

#[cfg(test)]
mod tests;
