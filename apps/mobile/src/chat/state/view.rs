use super::*;

impl Chat {
    pub(in crate::chat) fn reset_index(self) {
        // Drop link-scoped rows and requests on reconnect, not the phone's disclosure choices.
        self.workspace_target.replace(None);
        self.pending_open.replace(None);
        self.pending_usage.set(Vec::new());
        self.workspace_settings.set(None);
        self.new_session_workspace.set(None);
        self.options_page.set(OptionsPage::Home);
        self.preserve_draft_on_open.replace(false);
        self.workspace_icon_queue.replace(Vec::new());
        self.workspace_icon_attempted.replace(HashSet::new());
        self.workspace_icon_upload.replace(None);
        self.workspace_icon_pick.replace(None);
        self.workspaces.set(Vec::new());
        self.active_workspace.set(0);
        self.workspace.set(String::new());
        self.agent.set(None);
        self.agents.set(Vec::new());
    }

    pub(in crate::chat) fn reset_view(self) {
        self.close_approval_notice();
        self.reset_offline_cache_state();
        crate::push::finish_wake(nsh_extra::push::BackgroundResult::NoData);
        self.clear_usage_timeout();
        self.reset_index();
        self.set_conversation_route(None);
        self.voice.stop_for_navigation();
        self.previews.clear();
        self.reset_view_fields();
    }

    pub(in crate::chat) fn set_draft(self, text: String) {
        self.picked_skill.update(|picked| {
            if picked.as_deref() != Some(text.split_whitespace().next().unwrap_or("")) {
                *picked = None;
            }
        });
        self.draft.set(text.clone());
        if let Some(session) = self.current.get_untracked() {
            self.drafts.with(|drafts| {
                if text.is_empty() {
                    drafts.remove(&session.id);
                } else {
                    drafts.insert(session.id, text);
                }
                self.save_drafts(drafts);
            });
        }
    }

    /// The single inline trigger picker, shared by the TSX composer and Rust layout tests.
    pub(in crate::chat) fn picker(self) -> skills::Picker {
        if let Some(picker) = self.picker.with(|slot| *slot) {
            return picker;
        }
        let picker = skills::Picker::new(self);
        self.picker.replace(Some(picker));
        picker
    }

    /// Asks the composer's TSX input to blur (or a Rust input in layout tests).
    pub(in crate::chat) fn blur_composer(self) {
        self.voice.blur_generation.update(|g| *g += 1);
    }

    /// Asks the composer's TSX input to focus with the optional UTF-16 caret.
    pub(in crate::chat) fn focus_composer(self, caret: Option<u32>) {
        self.voice.focus_caret.set(caret);
        self.voice.focus_generation.update(|g| *g += 1);
    }

    /// Asks the composer's TSX input to move its caret.
    pub(in crate::chat) fn set_composer_selection(self, caret: Option<u32>) {
        self.voice.selection_caret.set(caret);
        self.voice.selection_generation.update(|g| *g += 1);
    }

    pub(in crate::chat) fn start_voice(self) {
        if self.voice.is_active() {
            self.voice.finish();
            return;
        }
        if self.current.get_untracked().is_none() {
            return;
        }
        let draft = self.draft.get_untracked();
        let caret = self.draft_caret.with(|v| *v);
        dismiss_keyboard();
        self.blur_composer();
        let apply: voice::ApplyDraft = std::rc::Rc::new(move |text, caret| {
            self.set_draft(text);
            self.draft_caret.replace(caret);
            self.set_composer_selection(caret);
        });
        let lang = self.voice_lang.get_untracked();
        let current_draft = std::rc::Rc::new(move || self.draft.get_untracked());
        self.voice.start(draft, caret, lang, current_draft, apply);
    }

    pub(in crate::chat) fn cancel_voice(self) {
        let apply: voice::ApplyDraft = std::rc::Rc::new(move |text, caret| {
            self.set_draft(text);
            self.draft_caret.replace(caret);
            self.set_composer_selection(caret);
        });
        self.voice.cancel(apply);
        self.composer_height.set(px(44.));
    }

    pub(in crate::chat) fn clear_draft(self) {
        self.picked_skill.set(None);
        self.draft.set(String::new());
        self.composer_height.set(px(44.));
        self.attachments.set(Vec::new());
        if let Some(session) = self.current.get_untracked() {
            self.file_drafts.with(|drafts| drafts.remove(&session.id));
            self.drafts.with(|drafts| {
                drafts.remove(&session.id);
                self.save_drafts(drafts);
            });
        }
    }

    pub(in crate::chat) fn toggle_workspace(self, id: u64) {
        self.workspace_expanded.update(|expanded| {
            if !expanded.remove(&id) {
                expanded.insert(id);
            }
        });
    }

    pub(in crate::chat) fn select_workspace_for_open(self, workspace: u64, session: u64) {
        self.workspace_target.replace(Some((workspace, session)));
        self.request(Command::SelectWorkspace { workspace });
        if !self.pending.get_untracked() {
            // No command is in flight to deliver the reply (e.g. offline);
            // keep the target queued so `flush_navigation` can retry it.
            self.pending_open.replace(Some((workspace, session)));
        }
    }

    pub(in crate::chat) fn open_conversation(self, workspace: u64, session: Session) {
        let target_workspace = if workspace != 0 {
            workspace
        } else {
            self.active_workspace.get_untracked()
        };
        // If a draft or composer state belongs to a previously open conversation,
        // keep its draft saved and reset transient composer fields for the new one.
        let previous_id = self.current.get_untracked().map(|s| s.id);
        if previous_id != Some(session.id) {
            self.flush_offline_cache_writes();
            self.draft.set(
                self.drafts
                    .with(|drafts| drafts.get(&session.id).cloned().unwrap_or_default()),
            );
            self.attachments.set(
                self.file_drafts
                    .with(|drafts| drafts.get(&session.id).cloned().unwrap_or_default()),
            );
            self.attach_sheet_open.set(false);
            self.pending_pick.replace(None);
            self.picking.set(false);
            self.voice.stop_for_navigation();
            self.messages.set(Vec::new());
            self.expanded.set(Default::default());
            self.has_more.set(false);
            self.loading_older.set(false);
            self.truncated.set(false);
            self.interaction.set(None);
            self.queued.set(Vec::new());
            self.queue_paused.set(false);
            self.can_steer.set(false);
            self.steering_id.set(None);
            self.steer_interrupts.set(false);
            self.controls.set(empty_controls());
            self.sheet_open.set(false);
            self.options_page.set(OptionsPage::Home);
            self.follow_animated.set(false);
        }
        // Placeholder session metadata renders the header and loading state
        // immediately, before `Open` finishes on the desktop.
        let session_id = session.id;
        let mut placeholder = session;
        placeholder.status = Status::Loading;
        self.current.set(Some(placeholder));
        self.error.set(String::new());
        self.set_conversation_route(Some(session_id));

        // Navigation requests cannot interrupt an in-flight query, so queue
        // the open target and let `flush_navigation` issue it once idle.
        self.pending_open
            .replace(Some((target_workspace, session_id)));
        self.flush_navigation();
        self.restore_session_cache(session_id);
    }

    pub(in crate::chat) fn conversation_route_id(self) -> Option<u64> {
        self.routes.with_untracked(|routes| {
            routes.iter().rev().find_map(|route| match route {
                Route::Conversation(id) => Some(*id),
                _ => None,
            })
        })
    }

    pub(in crate::chat) fn apply_workspaces(
        self,
        active: u64,
        mut workspaces: Vec<probe::app::Workspace>,
        agent: Option<String>,
        agents: Vec<AgentOption>,
        capabilities: Capabilities,
    ) {
        let ids: HashSet<_> = workspaces.iter().map(|w| w.id).collect();
        if !workspaces.is_empty() && !self.workspace_state_initialized.replace(true) {
            // Disclosures are local to this phone, so opening the app never
            // expands extra folders.
            self.workspace_expanded.set(HashSet::from([active]));
        } else {
            self.workspace_expanded
                .update(|expanded| expanded.retain(|id| ids.contains(id)));
        }
        if self
            .workspace_settings
            .with_untracked(|id| id.is_some_and(|id| !ids.contains(&id)))
        {
            self.workspace_settings.set(None);
        }
        let previous_active = self.active_workspace.get_untracked();
        self.workspaces.with_untracked(|previous| {
            let previous: HashMap<_, _> = previous.iter().map(|w| (w.id, w)).collect();
            self.current.with_untracked(|current| {
                self.messages.with_untracked(|messages| {
                    for workspace in &mut workspaces {
                        let old = previous
                            .get(&workspace.id)
                            .map_or(&[][..], |w| w.sessions.as_slice());
                        let open = current.as_ref().filter(|_| workspace.id == previous_active);
                        fill_previews(&mut workspace.sessions, old, open, messages);
                    }
                });
            });
        });
        let selected = workspaces.iter().find(|w| w.id == active);
        if previous_active != active || selected.is_none() {
            self.query.set(None);
        }
        let name = selected.map(|w| w.name.clone()).unwrap_or_default();
        self.collect_missing_workspace_icons(&workspaces);
        self.active_workspace.set(active);
        self.workspace.set(name);
        self.agent.set(agent);
        self.agents
            .set(if selected.is_some() { agents } else { vec![] });
        self.workspaces.set(workspaces);
        self.show_index(capabilities);
    }

    pub(in crate::chat) fn show_index(self, capabilities: Capabilities) {
        let active = self.active_workspace.get_untracked();
        let approval = self.workspaces.with_untracked(|items| {
            items
                .iter()
                .find(|w| w.id == active)?
                .sessions
                .iter()
                .find(|s| s.status == Status::Approval)
                .map(|s| (s.id, s.title.clone()))
        });
        if capabilities.approvals
            && let Some((id, title)) = approval
        {
            self.show_approval_notice(id, tr("Approval required", "需要审批"), &title);
        } else {
            self.close_approval_notice();
        }
        self.capabilities.set(capabilities);
        self.phase.set(Phase::Online);
        // A live index update must not rebuild navigation or clear ongoing UI state.
        // Also keep an optimistic conversation page mounted if a directory snapshot
        // requested earlier (e.g. just before a fast tap) arrives after we entered.
        if self.conversation_route_id().is_some() {
            return;
        }
        if let Some(session) = self.current.get_untracked() {
            let text = self.draft.get_untracked();
            if !text.is_empty() {
                self.drafts.with(|drafts| {
                    drafts.insert(session.id, text);
                });
            }
            self.draft.set(String::new());
            self.current.set(None);
            self.interaction.set(None);
            self.queued.set(Vec::new());
            self.queue_paused.set(false);
            self.can_steer.set(false);
            self.steering_id.set(None);
            self.steer_interrupts.set(false);
            self.controls.set(empty_controls());
            self.sheet_open.set(false);
            self.attachments.set(Vec::new());
            self.attach_sheet_open.set(false);
            self.pending_pick.replace(None);
            self.picking.set(false);
            self.voice.stop_for_navigation();
            self.messages.set(Vec::new());
            self.messages_from_cache.set(false);
            self.expanded.set(Default::default());
            self.has_more.set(false);
            self.set_conversation_route(None);
        }
    }

    pub(in crate::chat) fn apply(self, view: View, sent: bool) {
        let sent_message = if sent {
            let target = self.remember_sent_files(&view);
            self.clear_draft();
            target
        } else {
            None
        };
        // An unsolicited usage push must not complete an unrelated request.
        if !self.pending.get_untracked() {
            crate::push::finish_wake(nsh_extra::push::BackgroundResult::NewData);
            self.loading_older.set(false);
            self.pending_usage.set(Vec::new());
        }
        match view {
            View::Workspaces {
                active,
                workspaces,
                agent,
                agents,
                capabilities,
                more: _,
            } => {
                self.invalidate_directory_cache_load();
                self.directory_from_cache.set(false);
                self.apply_workspaces(active, workspaces, agent, agents, capabilities);
                self.schedule_directory_cache_save();
                if let Some((target_ws, target_session)) = self.workspace_target.replace(None)
                    && self.conversation_route_id() == Some(target_session)
                    && self.current.with_untracked(|c| c.as_ref().map(|s| s.id))
                        == Some(target_session)
                {
                    self.select_workspace_for_open(target_ws, target_session);
                }
            }
            View::Sessions {
                workspace,
                agent,
                agents,
                mut sessions,
                truncated,
                capabilities,
                ..
            } => {
                self.invalidate_directory_cache_load();
                self.directory_from_cache.set(false);
                let target = self.workspace_target.replace(None);
                let active =
                    target.map_or_else(|| self.active_workspace.get_untracked(), |(id, _)| id);
                let renamed = self.workspace.with_untracked(|name| *name != workspace);
                if target.is_some() || renamed {
                    self.query.set(None);
                }
                if target.is_none() {
                    self.workspaces.update(|items| {
                        if let Some(page) = items.iter_mut().find(|w| w.id == active) {
                            if !renamed {
                                self.current.with_untracked(|current| {
                                    self.messages.with_untracked(|messages| {
                                        fill_previews(
                                            &mut sessions,
                                            &page.sessions,
                                            current.as_ref(),
                                            messages,
                                        );
                                    });
                                });
                            }
                            page.sessions = sessions;
                            page.truncated = truncated;
                        }
                    });
                }
                self.active_workspace.set(active);
                self.workspace.set(workspace);
                self.agent.set(agent);
                self.agents.set(agents);
                self.show_index(capabilities);
                self.schedule_directory_cache_save();
                if let Some((_, session_id)) = target {
                    // `SelectWorkspace` on the host already set `open = None` and
                    // switched `self.id`; queue `Open` through `flush_navigation`
                    // (also if the current command slot is still marked pending).
                    if self.conversation_route_id() == Some(session_id)
                        && self.current.with_untracked(|c| c.as_ref().map(|s| s.id))
                            == Some(session_id)
                    {
                        self.pending_open.replace(Some((0, session_id)));
                        self.flush_navigation();
                    }
                }
            }
            View::Conversation {
                session,
                messages,
                interaction,
                queued,
                queue_paused,
                can_steer,
                steering_id,
                steer_interrupts,
                controls,
                has_more,
                truncated,
                capabilities,
            } => {
                let opening = self.opening_new.replace(false);
                // Ignore unsolicited conversation frames for a different session
                // (e.g. the previous conversation's ticker push arriving late).
                // A reply to our own draft switch is expected to carry a new session id.
                if !opening
                    && self
                        .conversation_route_id()
                        .is_some_and(|id| id != session.id)
                {
                    return;
                }
                self.invalidate_session_cache_load();
                if capabilities.approvals
                    && let Some(Interaction::Approval { tool, summary, .. }) = &interaction
                {
                    let heading = tr("Approval required", "需要审批");
                    let body = format!("{tool} · {summary}");
                    self.show_approval_notice(session.id, heading, &body);
                } else {
                    self.close_approval_notice();
                }
                self.capabilities.set(capabilities);
                self.interaction.set(interaction);
                self.queued.set(queued);
                self.queue_paused.set(queue_paused);
                self.can_steer.set(can_steer);
                self.steering_id.set(steering_id);
                self.steer_interrupts.set(steer_interrupts);
                self.controls.set(*controls);
                let previous = self.current.get_untracked();
                let preserve_draft = self.preserve_draft_on_open.replace(false);
                let target_workspace = self.new_session_workspace.get_untracked();
                if opening
                    && let Some(ws_id) = target_workspace
                    && let Some(name) = self.workspaces.with_untracked(|items| {
                        items.iter().find(|w| w.id == ws_id).map(|w| w.name.clone())
                    })
                {
                    self.active_workspace.set(ws_id);
                    self.workspace.set(name);
                    self.new_session_workspace.set(None);
                }
                if sent
                    || previous
                        .as_ref()
                        .is_some_and(|s| s.agent != session.agent || s.writable != session.writable)
                {
                    self.skills.set(Default::default());
                }
                if previous.as_ref().map(|s| s.id) != Some(session.id) {
                    if preserve_draft {
                        // Switching a draft's workspace or agent keeps the same mounted chat page:
                        // retain typed text, files, composer height and scroll state, only moving
                        // the saved draft to the replacement session id.
                        let text = self.draft.get_untracked();
                        self.drafts.with(|drafts| {
                            if text.is_empty() {
                                drafts.remove(&session.id);
                            } else {
                                drafts.insert(session.id, text);
                            }
                        });
                        let files = self.attachments.get_untracked();
                        self.file_drafts.with(|drafts| {
                            if files.is_empty() {
                                drafts.remove(&session.id);
                            } else {
                                drafts.insert(session.id, files);
                            }
                        });
                        self.messages.set(messages);
                        self.has_more.set(has_more);
                        self.truncated.set(truncated);
                        if self.conversation_route_id().is_some() || opening {
                            self.set_conversation_route(Some(session.id));
                        }
                    } else {
                        self.draft.set(
                            self.drafts.with(|drafts| {
                                drafts.get(&session.id).cloned().unwrap_or_default()
                            }),
                        );
                        self.attachments.set(
                            self.file_drafts.with(|drafts| {
                                drafts.get(&session.id).cloned().unwrap_or_default()
                            }),
                        );
                        self.attach_sheet_open.set(false);
                        self.pending_pick.replace(None);
                        self.picking.set(false);
                        self.voice.stop_for_navigation();
                        self.messages.set(messages);
                        self.expanded.set(Default::default());
                        self.has_more.set(has_more);
                        self.truncated.set(truncated);
                        self.sheet_open.set(false);
                        self.composer_height.set(px(44.));
                        self.follow_animated.set(false);
                        // Enter a freshly created session even from the list; a late
                        // ticker frame must not pull a user back into an old one.
                        if self.conversation_route_id().is_some() || opening {
                            self.set_conversation_route(Some(session.id));
                        }
                    }
                } else {
                    let old_first = self
                        .messages
                        .with_untracked(|rows| rows.first().map(message_id));
                    let new_first = messages.first().map(message_id);
                    let replace = old_first.is_none()
                        || messages.is_empty()
                        || new_first.is_some_and(|first| first <= old_first.unwrap());
                    if replace {
                        self.messages.set(messages);
                        self.has_more.set(has_more);
                        self.truncated.set(truncated);
                    } else {
                        let merged = merge_messages(
                            self.messages.with_untracked(|rows| rows.clone()),
                            messages,
                        );
                        self.messages.set(merged);
                        self.truncated.set(self.truncated.get() || truncated);
                    }
                }
                // The reply can already extend past the uploaded bubble. Resolve its
                // index after merging history and align its bottom with the viewport.
                if let Some(id) = sent_message
                    && let Some(index) = self
                        .timeline_rows
                        .with_untracked(|rows| rows.iter().rposition(|row| row.id == id))
                {
                    self.timeline.scroll_to_index(
                        index as u32,
                        Percentage(1.),
                        px(0.),
                        !reduce_motion(),
                    );
                }
                let session_id = session.id;
                self.current.set(Some(session));
                self.schedule_session_cache_save(session_id);
            }
            View::QueuedDraft { session, id, text } => {
                if !self
                    .current
                    .with_untracked(|s| s.as_ref().is_some_and(|s| s.id == session))
                {
                    return;
                }
                self.queued
                    .update(|queue| queue.retain(|item| item.id != id));
                let merged = self.draft.with_untracked(|current| {
                    if current.is_empty() {
                        text.clone()
                    } else if text.trim().is_empty() {
                        current.clone()
                    } else {
                        let mut merged = current.clone();
                        if merged.ends_with('\n') {
                            merged.push('\n');
                        } else {
                            merged.push_str("\n\n");
                        }
                        merged.push_str(&text);
                        merged
                    }
                });
                self.draft_caret
                    .replace(Some(merged.encode_utf16().count() as u32));
                self.set_draft(merged);
                self.focus_composer(self.draft_caret.with(|caret| *caret));
            }
            View::Usage {
                quotas,
                capabilities,
            } => {
                self.capabilities.set(capabilities);
                self.apply_quotas(quotas);
            }
            View::Skills {
                session,
                options,
                has_more,
            } => {
                if self
                    .current
                    .with_untracked(|s| s.as_ref().is_some_and(|s| s.id == session && s.writable))
                {
                    self.skills.update(|catalog| {
                        catalog.complete = !has_more || options.is_empty();
                        catalog.items.extend(options);
                    });
                }
            }
            View::History {
                session,
                messages,
                has_more,
                truncated,
            } => {
                if self.current.get_untracked().map(|s| s.id) == Some(session) {
                    self.invalidate_session_cache_load();
                    let merged =
                        merge_messages(messages, self.messages.with_untracked(|rows| rows.clone()));
                    self.messages.set(merged);
                    self.has_more.set(has_more);
                    self.truncated.set(self.truncated.get() || truncated);
                    self.schedule_session_cache_save(session);
                }
            }
            View::WorkspaceIcon {
                workspace,
                hash,
                mime,
                data,
            } => {
                self.apply_workspace_icon(workspace, hash, mime, data);
            }
            View::Error { reason } => {
                let opening_new = self.opening_new.replace(false);
                self.preserve_draft_on_open.replace(false);
                self.new_session_workspace.set(None);
                let switching = self.workspace_target.replace(None).is_some();
                self.pending_open.replace(None);
                self.error.set(
                    if (switching || opening_new) && reason == Problem::Missing {
                        i18n::workspace_unavailable().to_owned()
                    } else {
                        request_error(reason).to_owned()
                    },
                );
                // Stay on an optimistically opened conversation page so the error
                // is visible; Back pops normally without being forced.
            }
        }
    }
}
