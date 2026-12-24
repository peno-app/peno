use super::*;
use crate::ui::sessions as ui;

fn session_row(
    row: ReadSignal<Session>,
    agent_icons: Memo<BTreeMap<String, ImageSrc>>,
    clock: Signal<u64>,
    open: impl Fn() + 'static,
) -> impl IntoElement {
    let status = move || row.with(|s| i18n::session_access(s.status, s.writable));
    let age = computed(move || i18n::session_age(row.with(|s| s.updated_at_ms), clock.get()));
    let large = move || font_scale() > 1.3;
    ui::row(&format!("chat-open-{}", row.get_untracked().id))
        .accessibility_label(move || {
            row.with(|s| {
                let mut parts = vec![s.title.clone(), s.agent.clone(), status().into()];
                if s.pinned {
                    parts.push(tr("Pinned", "已置顶").into());
                }
                if !age.with(String::is_empty) {
                    parts.push(age.get());
                }
                Some(SharedString::from(parts.join(", ")))
            })
        })
        .on_press(open)
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_baseline()
                        .gap_2()
                        .style_when(large, |s| s.flex_col().items_start().gap_1())
                        .child(
                            text(move || row.with(|s| s.title.clone()))
                                .flex_auto()
                                .min_w_0()
                                .truncate()
                                .style_when(large, |s| s.flex_none().w_full().number_of_lines(2))
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(INK),
                        )
                        .child(when(
                            move || !age.with(String::is_empty),
                            move || {
                                text(move || age.get())
                                    .flex_none()
                                    .tabular_nums()
                                    .text_sm()
                                    .text_color(MUTED)
                            },
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(crate::ui::session_agent(
                            move || row.with(|s| s.agent.clone()),
                            move || {
                                row.with(|s| {
                                    let id = s.agent_id.as_ref()?;
                                    agent_icons.with(|icons| icons.get(id).cloned())
                                })
                            },
                        ))
                        .child(
                            text(move || format!("· {}", status()))
                                .text_sm()
                                .text_color(move || row.with(|s| tint(s.status))),
                        )
                        .child(when(
                            move || row.with(|s| s.pinned),
                            || text(|| tr("Pinned", "已置顶")).text_sm().text_color(BLUE),
                        )),
                ),
        )
        .child(icon(ICON_CHEVRON_RIGHT, 16., MUTED))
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
        let session_count = computed(move || {
            let count = self.sessions.with(Vec::len);
            if count == 0 && self.pending.get() {
                return None;
            }
            Some(i18n::session_count(count, self.sessions_truncated.get()))
        });
        let limited_search = move || searching.get() && self.sessions_truncated.get();
        let no_agent =
            move || self.agents.with(Vec::is_empty) && !self.sessions.with(Vec::is_empty);
        view()
            .w_full()
            .child(when(
                move || !searching.get(),
                move || {
                    ui::workspace(
                        self.workspace,
                        self.workspace_count,
                        session_count,
                        move || self.open_workspaces(),
                    )
                },
            ))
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
                self.sessions.with(Vec::is_empty) && self.pending.get(),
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
        view()
            .w_full()
            .flex_1()
            .child(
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
                                session_row(row, agent_icons, clock, move || {
                                    dismiss_keyboard();
                                    self.request(Command::Open { session });
                                })
                            },
                        )
                    },
                )
                .test_id("chat-sessions")
                .key_at(move |i| filtered.with(|rows| rows.get(i).map(|&(_, id)| id)))
                .estimated_item_size(px(72.))
                .keyboard_taps(KeyboardTaps::Handled)
                .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
                .header(self.session_list_header(searching))
                .separator(ui::separator)
                .empty(self.empty_list())
                .footer(view().pb_safe_area())
                .flex_1()
                .w_full(),
            )
            .child(when(
                move || !self.error.with(String::is_empty),
                move || view().px_5().pb_safe_area().child(self.error_view()),
            ))
    }
}

#[cfg(test)]
mod tests;
