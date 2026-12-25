use super::*;
use crate::ui::{folders, sessions as ui};
use probe::app::Workspace;

fn session_row(
    row: ReadSignal<Session>,
    agent_icons: Memo<BTreeMap<String, ImageSrc>>,
    clock: Signal<u64>,
    open: impl Fn() + 'static,
) -> impl IntoElement {
    let source = computed(move || {
        row.with(|s| {
            let id = s.agent_id.as_ref()?;
            agent_icons.with(|icons| icons.get(id).cloned())
        })
    });
    let age = computed(move || i18n::session_age(row.with(|s| s.updated_at_ms), clock.get()));
    ui::session_row(row, source, age).on_press(open)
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
        let selected = computed(move || {
            let id = self.active_workspace.get();
            self.workspaces.with(|items| {
                items
                    .iter()
                    .find(|w| w.id == id)
                    .map(|w| (w.truncated, !w.sessions.is_empty()))
            })
        });
        let limited_search =
            move || searching.get() && selected.get().is_some_and(|(limited, _)| limited);
        let no_agent = move || {
            self.agents.with(Vec::is_empty) && selected.get().is_some_and(|(_, has_rows)| has_rows)
        };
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

    fn empty_list(self, workspace: u64) -> impl IntoElement {
        let filtering = move || self.query.with(Option::is_some);
        let copy = computed(move || {
            let (title, hint) = i18n::empty_session_list(
                filtering(),
                !self.agents.with(Vec::is_empty),
            );
            (
                title,
                if self.active_workspace.get() == workspace || filtering() {
                    hint
                } else {
                    ""
                },
            )
        });
        view()
            .w_full()
            .items_center()
            .px_5()
            .pt(px(20.))
            .pb(px(22.))
            .gap_2()
            .child(when(
                move || !filtering(),
                move || {
                    view()
                        .w(px(52.))
                        .h(px(52.))
                        .rounded(px(16.))
                        .bg(BLUE.opacity(0.08))
                        .items_center()
                        .justify_center()
                        .mb(px(4.))
                        .accessibility_elements_hidden(true)
                        .child(icon(crate::ui::ICON_FOLDER, 26., BLUE))
                },
            ))
            .child(
                text(move || copy.get().0)
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_center()
                    .text_color(INK),
            )
            .child(
                text(move || copy.get().1)
                    .text_sm()
                    .line_height(px(19.))
                    .text_center()
                    .text_color(MUTED),
            )
            .child(when(
                move || {
                    !filtering()
                        && self.active_workspace.get() == workspace
                        && !self.agents.with(Vec::is_empty)
                },
                move || {
                    view()
                        .w_full()
                        .pt(px(8.))
                        .gap(px(10.))
                        .child(
                            text(i18n::new_session_empty_hint())
                                .text_xs()
                                .text_center()
                                .text_color(MUTED),
                        )
                        .child(ui::empty_new_session_button(
                            "chat-new-empty",
                            true,
                            self.agents,
                            self.pending,
                            move |id| self.create_session(id),
                        ))
                },
            ))
    }

    /// Status banner above the directory: desktop identity, live route and switch cue.
    fn online_status_card(self) -> impl IntoElement {
        let name = move || self.active_desktop_label();
        button()
            .test_id("chat-online-status")
            .accessibility_label(move || {
                Some(SharedString::from(format!(
                    "{} · {}",
                    name(),
                    i18n::switch_desktop()
                )))
            })
            .w_full()
            .min_h(px(60.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(16.))
            .bg(PANEL)
            .border_1()
            .border_color(MUTED.opacity(0.13))
            .flex_row()
            .items_center()
            .gap(px(11.))
            .transition_colors()
            .duration(120.)
            .ease_out()
            .hover(|s| s.bg(MUTED.opacity(0.06)))
            .active(|s| s.bg(BLUE.opacity(0.08)))
            .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
            .on_press(move || self.open_devices())
            .child(
                view()
                    .flex_none()
                    .size(px(38.))
                    .rounded(px(11.))
                    .bg(BLUE.opacity(0.10))
                    .items_center()
                    .justify_center()
                    .accessibility_elements_hidden(true)
                    .child(icon(crate::ui::ICON_MONITOR, 20., BLUE)),
            )
            .child(
                view()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        text(name)
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(INK),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                view()
                                    .accessibility_elements_hidden(true)
                                    .size(px(6.))
                                    .rounded_full()
                                    .bg(GREEN),
                            )
                            .child(
                                text(move || {
                                    let relay_url = self
                                        .devices
                                        .with(|d| d.current())
                                        .map(|c| c.url)
                                        .unwrap_or_default();
                                    let route = i18n::connection_route_label(&relay_url);
                                    format!("{} · {}", i18n::online_label(), route)
                                })
                                .text_xs()
                                .text_color(MUTED)
                                .truncate(),
                            ),
                    ),
            )
            .child(
                view()
                    .flex_none()
                    .flex_row()
                    .items_center()
                    .gap(px(3.))
                    .child(
                        text(i18n::switch_action)
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(BLUE),
                    )
                    .child(icon(ICON_CHEVRON_RIGHT, 14., BLUE)),
            )
    }

    /// Short secondary tip card shown only when the connected desktop has no sessions.
    fn capabilities_hint_card(self) -> impl IntoElement {
        let row = |glyph: &'static str, title: &'static str, sub: &'static str| {
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(11.))
                .py(px(4.))
                .child(
                    view()
                        .flex_none()
                        .size(px(30.))
                        .rounded(px(9.))
                        .bg(BLUE.opacity(0.08))
                        .items_center()
                        .justify_center()
                        .accessibility_elements_hidden(true)
                        .child(icon(glyph, 15., BLUE)),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .child(text(title).text_sm().font_weight(FontWeight::MEDIUM).text_color(INK))
                        .child(text(sub).text_xs().text_color(MUTED)),
                )
        };
        view()
            .w_full()
            .mt(px(8.))
            .rounded(px(20.))
            .bg(PANEL)
            .p(px(16.))
            .gap(px(6.))
            .child(
                text(i18n::empty_capabilities_title())
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(INK),
            )
            .child(row(
                crate::ui::ICON_SHIELD_CHECK,
                i18n::empty_capability_agents(),
                i18n::empty_capability_agents_sub(),
            ))
            .child(row(
                crate::ui::ICON_CHECK,
                i18n::empty_capability_approval(),
                i18n::empty_capability_approval_sub(),
            ))
    }

    pub(super) fn index(self, searching: Memo<bool>) -> impl IntoElement {
        let now_ms = || chrono::Utc::now().timestamp_millis() as u64;
        let clock = signal(now_ms());
        set_interval(Duration::from_secs(60), move || clock.set(now_ms()));
        // One decoded catalog serves the entire index, including search results.
        let agent_icons = computed(move || {
            self.workspace_agent_icons.with(|icons| {
                icons
                    .iter()
                    .filter(|(_, svg)| nsh_core::svg::size(svg.as_bytes()).is_ok())
                    .map(|(id, svg)| (id.clone(), ImageSrc::svg_markup(svg)))
                    .collect::<BTreeMap<_, _>>()
            })
        });
        let session_list = move |workspace: u64| {
            let filtered_sessions = computed(move || {
                let query = self
                    .query
                    .with(|q| q.as_deref().unwrap_or_default().trim().to_lowercase());
                self.workspaces.with(|lists| {
                    lists
                        .iter()
                        .find(|w| w.id == workspace)
                        .into_iter()
                        .flat_map(|page| page.sessions.iter())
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
            list(
                move || filtered_sessions.with(Vec::len),
                move |at| {
                    // A test id is static in NSH. Key the button inside the recycled
                    // cell so it follows its session, including after filtering.
                    each(
                        move || {
                            filtered_sessions.with(|filtered| {
                                self.workspaces.with(|lists| {
                                    lists
                                        .iter()
                                        .find(|w| w.id == workspace)
                                        .and_then(|page| {
                                            filtered
                                                .get(at.index())
                                                .and_then(|&(index, _)| page.sessions.get(index))
                                        })
                                        .cloned()
                                        .into_iter()
                                        .collect::<Vec<_>>()
                                })
                            })
                        },
                        |s: &Session| s.id,
                        move |row, _| {
                            session_row(row, agent_icons, clock, move || {
                                dismiss_keyboard();
                                self.open_conversation(workspace, row.get_untracked());
                            })
                        },
                    )
                },
            )
            .viewport(ListViewport::Parent)
            .key_at(move |i| filtered_sessions.with(|rows| rows.get(i).map(|&(_, id)| id)))
            // The title and preview scale with Dynamic Type, but the row padding does not.
            .estimated_item_size(|| px(20. + 46. * font_scale().max(1.)))
            .separator(ui::session_separator)
            .header(when(
                move || !searching.get() && workspace == self.active_workspace.get(),
                move || self.session_list_header(searching),
            ))
            .empty(self.empty_list(workspace))
            .w_full()
        };
        // Cross-workspace search: matches session title/agent and workspace name
        // across every workspace in the directory, regardless of active selection.
        let search_results = move || {
            // Group matches by workspace so identically named sessions stay
            // distinguishable under their folder header.
            let matched_groups = computed(move || {
                let query = self
                    .query
                    .with(|q| q.as_deref().unwrap_or_default().trim().to_lowercase());
                self.workspaces.with(|lists| {
                    lists
                        .iter()
                        .filter_map(|page| {
                            let name_lower = page.name.to_lowercase();
                            let sessions = page
                                .sessions
                                .iter()
                                .enumerate()
                                .filter(|(_, s)| {
                                    query.is_empty()
                                        || s.title.to_lowercase().contains(&query)
                                        || s.agent.to_lowercase().contains(&query)
                                        || name_lower.contains(&query)
                                })
                                .map(|(index, s)| (index, s.id))
                                .collect::<Vec<_>>();
                            (!sessions.is_empty()).then(|| {
                                (
                                    page.id,
                                    page.name.clone(),
                                    sessions.len(),
                                    page.truncated,
                                    sessions,
                                )
                            })
                        })
                        .collect::<Vec<_>>()
                })
            });
            let total_matches = computed(move || {
                matched_groups.with(|groups| groups.iter().map(|g| g.2).sum::<usize>())
            });
            let group_sessions = move |ws_id: u64, filtered: Memo<Vec<(usize, u64)>>| {
                list(
                    move || filtered.with(Vec::len),
                    move |at| {
                        // Key the inner button by session id so recycled cells update.
                        each(
                            move || {
                                filtered.with(|rows| {
                                    self.workspaces.with(|lists| {
                                        lists
                                            .iter()
                                            .find(|w| w.id == ws_id)
                                            .and_then(|page| {
                                                rows.get(at.index())
                                                    .and_then(|&(index, _)| page.sessions.get(index))
                                            })
                                            .cloned()
                                            .into_iter()
                                            .collect::<Vec<_>>()
                                    })
                                })
                            },
                            |s: &Session| s.id,
                            move |row, _| {
                                session_row(row, agent_icons, clock, move || {
                                    dismiss_keyboard();
                                    self.open_conversation(ws_id, row.get_untracked());
                                })
                            },
                        )
                    },
                )
                .viewport(ListViewport::Parent)
                .key_at(move |i| filtered.with(|rows| rows.get(i).map(|&(_, id)| id)))
                .estimated_item_size(|| px(20. + 46. * font_scale().max(1.)))
                .separator(ui::session_separator)
                .w_full()
            };
            list(
                move || matched_groups.with(Vec::len),
                move |at| {
                    each(
                        move || {
                            matched_groups.with(|groups| {
                                groups
                                    .get(at.index())
                                    .map(|(id, name, count, limited, _)| {
                                        (*id, name.clone(), *count, *limited)
                                    })
                                    .into_iter()
                                    .collect::<Vec<_>>()
                            })
                        },
                        |group: &(u64, String, usize, bool)| group.0,
                        move |group, _| {
                            let ws_id = group.with_untracked(|g| g.0);
                            let filtered = computed(move || {
                                self.workspaces.with(|lists| {
                                    lists
                                        .iter()
                                        .find(|w| w.id == ws_id)
                                        .map(|page| {
                                            let query = self
                                                .query
                                                .with(|q| {
                                                    q.as_deref()
                                                        .unwrap_or_default()
                                                        .trim()
                                                        .to_lowercase()
                                                });
                                            let name_lower = page.name.to_lowercase();
                                            page.sessions
                                                .iter()
                                                .enumerate()
                                                .filter(|(_, s)| {
                                                    query.is_empty()
                                                        || s.title.to_lowercase().contains(&query)
                                                        || s.agent.to_lowercase().contains(&query)
                                                        || name_lower.contains(&query)
                                                })
                                                .map(|(index, s)| (index, s.id))
                                                .collect::<Vec<_>>()
                                        })
                                        .unwrap_or_default()
                                })
                            });
                            let has_rows = computed(move || filtered.with(|rows| !rows.is_empty()));
                            view()
                                .w_full()
                                .pb(px(14.))
                                .test_id(&format!("search-group-{ws_id}"))
                                .child(
                                    view()
                                        .w_full()
                                        .rounded(px(20.))
                                        .bg(PANEL)
                                        .border_1()
                                        .border_color(MUTED.opacity(0.12))
                                        .overflow_hidden()
                                        .child(
                                            view()
                                                .w_full()
                                                .min_h(px(54.))
                                                .px(px(14.))
                                                .py(px(11.))
                                                .flex_row()
                                                .items_center()
                                                .gap(px(11.))
                                                .child(
                                                    view()
                                                        .accessibility_elements_hidden(true)
                                                        .flex_none()
                                                        .size(px(34.))
                                                        .rounded(px(10.))
                                                        .bg(BLUE.opacity(0.11))
                                                        .items_center()
                                                        .justify_center()
                                                        .child(icon(
                                                            crate::ui::ICON_FOLDER_OPEN,
                                                            18.,
                                                            BLUE,
                                                        )),
                                                )
                                                .child(
                                                    view()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .flex_row()
                                                        .items_center()
                                                        .flex_wrap()
                                                        .gap_x_2()
                                                        .style_when(
                                                            || font_scale() > 1.3,
                                                            |s| s.flex_col().items_start().gap_1(),
                                                        )
                                                        .child(
                                                            text(move || group.with(|g| g.1.clone()))
                                                                .min_w_0()
                                                                .flex_shrink(1.)
                                                                .truncate()
                                                                .style_when(
                                                                    || font_scale() > 1.3,
                                                                    |s| {
                                                                        s.w_full().number_of_lines(2)
                                                                    },
                                                                )
                                                                .text_size(px(15.))
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(INK),
                                                        )
                                                        .child(
                                                            text(move || {
                                                                let g = group.get();
                                                                i18n::session_count(g.2, g.3)
                                                            })
                                                            .flex_none()
                                                            .tabular_nums()
                                                            .text_xs()
                                                            .text_color(MUTED),
                                                        ),
                                                ),
                                        )
                                        .child(
                                            view()
                                                .w_full()
                                                .h(px(0.5))
                                                .bg(MUTED.opacity(0.13))
                                                .accessibility_elements_hidden(true),
                                        )
                                        .child(when(
                                            move || has_rows.get(),
                                            move || group_sessions(ws_id, filtered),
                                        )),
                                )
                        },
                    )
                },
            )
            .test_id("chat-search-groups")
            .viewport(ListViewport::Parent)
            .key_at(move |i| matched_groups.with(|groups| groups.get(i).map(|g| g.0)))
            .estimated_item_size(|| px(180.))
            .header({
                let limited = move || {
                    self.workspaces.with(|lists| {
                        lists.iter().any(|w| w.truncated && !w.sessions.is_empty())
                    })
                };
                view()
                    .w_full()
                    .child(when(limited, || {
                        text(|| tr("Recent sessions only", "仅显示最近会话"))
                            .px_5()
                            .pt_2()
                            .text_sm()
                            .text_color(MUTED)
                    }))
                    .child(
                        text(move || {
                            let count = total_matches.get();
                            let groups = matched_groups.with(Vec::len);
                            format!(
                                "{} · {}",
                                i18n::search_result_count(count),
                                i18n::search_group_count(groups)
                            )
                        })
                        .px_5()
                        .pt_2()
                        .pb_2()
                        .text_xs()
                        .text_color(MUTED),
                    )
            })
            .empty(self.empty_list(u64::MAX))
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
                            let expanded = computed(move || {
                                self.workspace_expanded.with(|items| items.contains(&id))
                            });
                            let detail = computed(move || {
                                item.with(|w| {
                                    Some(i18n::session_count(w.sessions.len(), w.truncated))
                                })
                            });
                            view()
                                .w_full()
                                .pb(px(14.))
                                .child(folders::workspace(
                                    item,
                                    folders::Group {
                                        selected,
                                        expanded,
                                        detail,
                                    },
                                    move || self.toggle_workspace(id),
                                    when(expanded, move || session_list(id)),
                                ))
                        },
                    )
                },
            )
            .test_id("chat-folders")
            .header(when(
                move || !self.workspaces.with(Vec::is_empty),
                move || {
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px(px(4.))
                        .pt(px(10.))
                        .pb(px(8.))
                        .child(
                            text(|| tr("Workspaces", "工作区"))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(MUTED),
                        )
                        .child(
                            text(move || {
                                let (projects, sessions) = self.workspaces.with(|items| {
                                    (
                                        items.len(),
                                        items.iter().map(|w| w.sessions.len()).sum::<usize>(),
                                    )
                                });
                                i18n::projects_sessions_summary(projects, sessions)
                            })
                            .text_xs()
                            .text_color(MUTED),
                        )
                },
            ))
            .key_at(move |i| self.workspaces.with(|items| items.get(i).map(|w| w.id)))
            .estimated_item_size(|| {
                let scale = font_scale();
                if scale > 1.3 {
                    px(30. + 44. * scale)
                } else {
                    px(72.)
                }
            })
            .viewport(ListViewport::Parent)
            .empty(when(
                move || self.error.with(String::is_empty),
                move || {
                    if self.pending.get() {
                        return text(i18n::loading_workspaces())
                            .px_2()
                            .py_4()
                            .text_sm()
                            .text_color(MUTED)
                            .into_element();
                    }
                    view()
                        .mt(px(4.))
                        .rounded(px(22.))
                        .bg(PANEL)
                        .border_1()
                        .border_color(MUTED.opacity(0.13))
                        .p(px(24.))
                        .items_center()
                        .gap(px(10.))
                        .accessibility_elements_hidden(false)
                        .child(
                            view()
                                .size(px(56.))
                                .rounded(px(18.))
                                .bg(BLUE.opacity(0.09))
                                .items_center()
                                .justify_center()
                                .mb(px(2.))
                                .accessibility_elements_hidden(true)
                                .child(icon(crate::ui::ICON_FOLDER, 28., BLUE)),
                        )
                        .child(
                            text(i18n::empty_folders_title())
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_center()
                                .text_color(INK),
                        )
                        .child(
                            text(i18n::empty_folders())
                                .text_sm()
                                .line_height(px(20.))
                                .text_center()
                                .text_color(MUTED),
                        )
                        .into_element()
                },
            ))
            .w_full()
        };
        view()
            .w_full()
            .flex_1()
            .bg(PAPER)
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
                            .px(px(14.))
                            .pb_safe_area()
                            .child(
                                view()
                                    .w_full()
                                    .pt(px(10.))
                                    .pb(px(4.))
                                    .child(self.online_status_card()),
                            )
                            .child(when(
                                move || {
                                    self.capabilities.with(|c| c.quotas)
                                        && self.phase.get() == Phase::Online
                                },
                                move || self.usage_carousel(),
                            ))
                            .child(when(searching, search_results).otherwise(groups))
                            .child(when(
                                move || {
                                    !searching.get()
                                        && !self.workspaces.with(Vec::is_empty)
                                        && self
                                            .workspaces
                                            .with(|lists| lists.iter().all(|w| w.sessions.is_empty()))
                                },
                                move || self.capabilities_hint_card(),
                            )),
                    ),
            )
            .child(when(
                move || self.capabilities.with(|c| c.quotas),
                move || self.usage_detail_sheet(),
            ))
            .child(when(
                move || !self.error.with(String::is_empty),
                move || view().px_5().pb_safe_area().child(self.error_view()),
            ))
    }
}

#[cfg(test)]
mod tests;
