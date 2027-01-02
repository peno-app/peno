use super::*;
#[cfg(test)]
use crate::ui::{ICON_ARCHIVE, ICON_EDIT, ICON_PIN, ICON_TRASH, folders, sessions as ui, sheet};
#[cfg(test)]
use nsh_base::{ContextMenuEvents, context_menu};

/// Matched row positions in the host's directory, keyed by the original session ids.
/// Keep summaries separate from the rows so a preview update doesn't rebuild groups.
#[derive(Clone, PartialEq)]
#[cfg(test)]
struct Matches {
    group: folders::Group,
    rows: Vec<(usize, u64)>,
}

#[cfg(test)]
fn session_row(
    chat: Chat,
    row: ReadSignal<Session>,
    clock: Signal<u64>,
    open: impl Fn() + 'static,
) -> impl IntoElement {
    let source = computed(move || {
        row.with(|s| {
            peno_provider_icons::for_agent(s.agent_id.as_deref(), &s.agent)
                .map(ImageSrc::svg_markup)
        })
    });
    let age = computed(move || i18n::session_age(row.with(|s| s.updated_at_ms), clock.get()));
    let menu_open = signal(false);
    context_menu()
        .open(move || menu_open.get())
        .on_open_change(move |event: &ContextMenuEvents| {
            if let ContextMenuEvents::OpenChange(open, _) = event {
                menu_open.set(*open);
            }
        })
        .on_cancel(move || menu_open.set(false))
        .presentation(MenuPresentation::Sheet)
        .backdrop_style(|s| s.bg(VIEWER.opacity(sheet::BACKDROP_OPACITY)))
        .popup_style(|s| sheet::panel_style!(s))
        .grabber(true)
        .grabber_style(|s| s.w_full().items_center())
        .grabber_content(sheet::grabber())
        .trigger(ui::session_row(row, source, age).on_press(open))
        .child(
            view()
                .w_full()
                .flex_col()
                .gap_1()
                .child(sheet::heading(
                    tr("Session actions", "会话操作"),
                    "session-menu-close",
                    move || menu_open.set(false),
                ))
                .child(sheet::menu_item_row(
                    "chat-session-rename",
                    ICON_EDIT,
                    move || i18n::rename().to_owned(),
                    false,
                    move || chat.pending.get(),
                    move || {
                        menu_open.set(false);
                        chat.rename_listed_session(row.get_untracked());
                    },
                ))
                .child(sheet::menu_item_row(
                    "chat-session-pin",
                    ICON_PIN,
                    move || {
                        if row.with(|s| s.pinned) {
                            tr("Unpin session", "取消置顶").to_owned()
                        } else {
                            tr("Pin session", "置顶会话").to_owned()
                        }
                    },
                    false,
                    move || chat.pending.get(),
                    move || {
                        menu_open.set(false);
                        let session = row.get_untracked();
                        chat.pin_listed_session(session.id, !session.pinned);
                    },
                ))
                .child(sheet::menu_item_row(
                    "chat-session-archive",
                    ICON_ARCHIVE,
                    move || i18n::archive().to_owned(),
                    false,
                    move || chat.pending.get(),
                    move || {
                        menu_open.set(false);
                        chat.archive_listed_session(row.get_untracked());
                    },
                ))
                .child(sheet::menu_separator_row())
                .child(sheet::menu_item_row(
                    "chat-session-delete",
                    ICON_TRASH,
                    move || i18n::delete().to_owned(),
                    true,
                    move || chat.pending.get(),
                    move || {
                        menu_open.set(false);
                        chat.delete_listed_session(row.get_untracked());
                    },
                )),
        )
}

impl Chat {
    #[cfg(test)]
    fn begin_search(self) {
        self.query.set(Some(String::new()));
    }

    #[cfg(test)]
    fn cancel_search(self) {
        dismiss_keyboard();
        self.query.set(None);
    }

    #[cfg(test)]
    pub(super) fn session_search(self) -> impl IntoElement {
        effect(move || {
            if self.routes.with(|r| r.last() == Some(&Route::Home))
                && self.usage_sheet.with(Option::is_none)
            {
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

    #[cfg(test)]
    fn new_session_action(self, location: ui::NewSession) -> impl IntoElement {
        let disabled = computed(move || self.phase.get() != Phase::Online);
        ui::new_session_button(location, self.agents, self.pending, disabled, move || {
            self.create_default_session()
        })
    }

    #[cfg(test)]
    pub(super) fn session_actions(self, searching: Memo<bool>) -> impl IntoElement {
        when(searching, move || {
            ui::cancel_button(move || self.cancel_search())
        })
        .otherwise(move || {
            view()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .child(ui::search_button(move || self.begin_search()))
                .child(self.new_session_action(ui::NewSession::Header))
        })
    }

    #[cfg(test)]
    fn empty_sessions(self, workspace: u64) -> impl IntoElement {
        let active = move || self.active_workspace.get() == workspace;
        let available = move || !self.agents.with(Vec::is_empty);
        when(active, move || {
            ui::empty_state(
                ui::Empty::Sessions,
                || i18n::empty_session_list(false, true).0,
                move || {
                    if available() {
                        i18n::new_session_empty_hint()
                    } else {
                        request_error(Problem::NoAgent)
                    }
                },
                when(available, move || {
                    self.new_session_action(ui::NewSession::Empty)
                }),
            )
        })
        .otherwise(move || ui::compact_empty_sessions(workspace))
    }

    #[cfg(test)]
    fn empty_directory(self, searching: bool) -> impl IntoElement {
        when(
            move || self.pending.get() && self.workspaces.with(Vec::is_empty),
            ui::directory_loading,
        )
        .otherwise(move || {
            if searching {
                ui::empty_state(
                    ui::Empty::Search,
                    || i18n::empty_session_list(true, false).0,
                    || i18n::empty_session_list(true, false).1,
                    ui::clear_results(move || self.cancel_search()),
                )
                .into_element()
            } else {
                when(
                    move || self.error.with(String::is_empty),
                    move || {
                        ui::empty_state(
                            ui::Empty::Workspaces,
                            i18n::empty_folders_title,
                            i18n::empty_folders,
                            ui::empty_desktops(move || self.open_devices()),
                        )
                    },
                )
                .into_element()
            }
        })
    }

    #[cfg(test)]
    fn online_status_card(self) -> impl IntoElement {
        let connection = move || {
            if self.phase.get() != Phase::Online {
                return tr("Offline", "离线").to_owned();
            }
            let route = match self.transport.get() {
                Some(probe::link::Transport::Direct) => {
                    Some(tr("Connected  ·  Local network", "已连接  ·  局域网直连").to_owned())
                }
                _ => self.devices.with(|devices| {
                    devices.current().map(|c| {
                        format!(
                            "{}  ·  {}",
                            tr("Connected", "已连接"),
                            i18n::connection_route_label(&c.url)
                        )
                    })
                }),
            };
            route
                .unwrap_or_else(|| tr("Connected", "已连接").to_owned())
                .to_owned()
        };
        folders::desktop_switcher(
            move || self.active_desktop_label(),
            connection,
            move || self.open_devices(),
        )
    }

    #[cfg(test)]
    fn directory_matches(self, searching: bool) -> Memo<Vec<Matches>> {
        computed(move || {
            let query = self
                .query
                .with(|q| q.as_deref().unwrap_or_default().trim().to_lowercase());
            self.workspaces.with(|pages| {
                pages
                    .iter()
                    .filter_map(|page| {
                        let all = query.is_empty() || page.name.to_lowercase().contains(&query);
                        let rows: Vec<_> = page
                            .sessions
                            .iter()
                            .enumerate()
                            .filter(|(_, s)| {
                                all || s.title.to_lowercase().contains(&query)
                                    || s.agent.to_lowercase().contains(&query)
                            })
                            .map(|(index, s)| (index, s.id))
                            .collect();
                        let count = if searching {
                            rows.len()
                        } else {
                            page.sessions.len()
                        };
                        let icon = match &page.icon {
                            Some(probe::app::WorkspaceIcon::Builtin { id }) => {
                                Some(folders::WorkspaceIconView::Builtin(id.clone()))
                            }
                            Some(probe::app::WorkspaceIcon::Image { hash }) => self
                                .workspace_icon_cache
                                .with(|cache| cache.get(hash).cloned())
                                .map(folders::WorkspaceIconView::Image),
                            None => None,
                        };
                        (!searching || !rows.is_empty()).then(|| Matches {
                            group: folders::Group {
                                id: page.id,
                                name: page.name.clone(),
                                icon,
                                count,
                                truncated: page.truncated,
                            },
                            rows,
                        })
                    })
                    .collect()
            })
        })
    }

    #[cfg(test)]
    fn directory_header(self, matches: Memo<Vec<Matches>>) -> impl IntoElement {
        let limited = move || {
            self.workspaces
                .with(|lists| lists.iter().any(|w| w.truncated && !w.sessions.is_empty()))
        };
        view()
            .w_full()
            .child(when(limited, || {
                text(|| tr("Recent sessions only", "仅显示最近会话"))
                    .px(px(18.))
                    .pt_2()
                    .text_sm()
                    .text_color(MUTED)
            }))
            .child(when(
                move || !matches.with(Vec::is_empty),
                move || {
                    text(move || {
                        matches.with(|groups| {
                            let count = groups.iter().map(|g| g.group.count).sum();
                            format!(
                                "{} · {}",
                                i18n::search_result_count(count),
                                i18n::search_group_count(groups.len())
                            )
                        })
                    })
                    .px(px(18.))
                    .pt_2()
                    .text_xs()
                    .text_color(MUTED)
                },
            ))
    }

    #[cfg(test)]
    fn directory(self, searching: bool, clock: Signal<u64>) -> impl IntoElement {
        let matches = self.directory_matches(searching);
        // Search starts fully expanded. Folding a match never changes browse disclosures.
        let search_folds = signal(HashSet::new());
        let session_list = move |id: u64| {
            let rows = computed(move || {
                matches.with(|groups| {
                    groups
                        .iter()
                        .find(|g| g.group.id == id)
                        .map(|g| g.rows.clone())
                        .unwrap_or_default()
                })
            });
            list(
                move || rows.with(Vec::len),
                move |at| {
                    // NSH test ids are static. Rekey the button inside a recycled cell.
                    each(
                        move || {
                            rows.with(|rows| {
                                self.workspaces.with(|pages| {
                                    let page = pages.iter().find(|w| w.id == id);
                                    rows.get(at.index())
                                        .and_then(|&(index, _)| page?.sessions.get(index))
                                        .cloned()
                                        .into_iter()
                                        .collect::<Vec<_>>()
                                })
                            })
                        },
                        |s: &Session| s.id,
                        move |row, _| {
                            session_row(self, row, clock, move || {
                                dismiss_keyboard();
                                self.open_conversation(id, row.get_untracked());
                            })
                        },
                    )
                },
            )
            .viewport(ListViewport::Parent)
            .key_at(move |i| rows.with(|rows| rows.get(i).map(|&(_, id)| id)))
            .estimated_item_size(|| px(32. + 44. * font_scale().max(1.)))
            .separator(ui::session_separator)
            .header(when(
                move || {
                    !searching
                        && self.active_workspace.get() == id
                        && self.agents.with(Vec::is_empty)
                        && !rows.with(Vec::is_empty)
                },
                || {
                    text(|| request_error(Problem::NoAgent))
                        .px_1()
                        .py_2()
                        .text_sm()
                        .text_color(MUTED)
                },
            ))
            .empty(when(move || !searching, move || self.empty_sessions(id)))
            .w_full()
        };
        list(
            move || matches.with(Vec::len),
            move |at| {
                each(
                    move || {
                        matches.with(|groups| {
                            groups
                                .get(at.index())
                                .map(|g| g.group.clone())
                                .into_iter()
                                .collect::<Vec<_>>()
                        })
                    },
                    |group: &folders::Group| group.id,
                    move |group, _| {
                        let id = group.with_untracked(|g| g.id);
                        let selected = computed(move || self.active_workspace.get() == id);
                        let expanded = computed(move || {
                            if searching {
                                !search_folds.with(|folds| folds.contains(&id))
                            } else {
                                self.workspace_expanded.with(|ids| ids.contains(&id))
                            }
                        });
                        let toggle = move || {
                            if searching {
                                search_folds.update(|folds| {
                                    if !folds.remove(&id) {
                                        folds.insert(id);
                                    }
                                });
                            } else {
                                self.toggle_workspace(id);
                            }
                        };
                        let can_manage =
                            computed(move || !searching && self.capabilities.with(|c| c.manage));
                        let can_create = computed(move || {
                            !searching
                                && !self.pending.get()
                                && self.phase.get() == Phase::Online
                                && !self.agents.with(Vec::is_empty)
                        });
                        let pending = computed(move || self.pending.get());
                        view()
                            .w_full()
                            .when(searching, |v| v.test_id(&format!("search-group-{id}")))
                            .style_when(move || expanded.get(), |s| s.pb_4())
                            .child(folders::workspace(
                                group,
                                selected,
                                expanded,
                                toggle,
                                move || self.new_session_in_workspace(id),
                                move || self.open_workspace_settings(id),
                                move || self.confirm_remove_workspace(id),
                                folders::WorkspaceMenu {
                                    enabled: !searching,
                                    can_manage,
                                    can_create,
                                    pending,
                                },
                                when(expanded, move || session_list(id)),
                            ))
                    },
                )
            },
        )
        .test_id(if searching {
            "chat-search-groups"
        } else {
            "chat-folders"
        })
        .key_at(move |i| matches.with(|groups| groups.get(i).map(|g| g.group.id)))
        .estimated_item_size(move || {
            px(if searching {
                180.
            } else {
                70. * font_scale().max(1.)
            })
        })
        .viewport(ListViewport::Parent)
        .header(when(
            move || searching,
            move || self.directory_header(matches),
        ))
        .empty(self.empty_directory(searching))
        .w_full()
    }

    #[cfg(test)]
    pub(super) fn index(self, searching: Memo<bool>) -> impl IntoElement {
        let now_ms = || chrono::Utc::now().timestamp_millis() as u64;
        let clock = signal(now_ms());
        set_interval(Duration::from_secs(60), move || clock.set(now_ms()));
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
                            .pt_4()
                            .pb_safe_area_plus(px(16.))
                            .child(view().w_full().px(px(18.)).child(self.online_status_card()))
                            .child(when(
                                move || {
                                    self.capabilities.with(|c| c.quotas)
                                        && !self.visible_quotas.with(Vec::is_empty)
                                },
                                move || view().w_full().px(px(18.)).child(self.usage_carousel()),
                            ))
                            .child(
                                view().w_full().pt_2().child(
                                    when(searching, move || self.directory(true, clock))
                                        .otherwise(move || self.directory(false, clock)),
                                ),
                            ),
                    ),
            )
            .child(when(
                move || self.capabilities.with(|c| c.quotas),
                move || self.usage_detail_sheet(),
            ))
            .child(self.workspace_settings_sheet())
            .child(when(
                move || !self.error.with(String::is_empty),
                move || view().px_5().pb_safe_area().child(self.error_view()),
            ))
    }
}

#[cfg(test)]
mod tests;
