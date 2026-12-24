use super::*;

fn merge_messages(older: Vec<Message>, newer: Vec<Message>) -> Vec<Message> {
    let mut merged = BTreeMap::new();
    for message in older.into_iter().chain(newer) {
        merged.insert(message_id(&message), message);
    }
    merged.into_values().collect()
}

// Older daemons and full list frames may omit previews. Only reuse text from
// the same session revision; a newer row must never show a stale reply.
fn fill_previews(
    rows: &mut [Session],
    previous: &[Session],
    current: Option<&Session>,
    messages: &[Message],
) {
    for row in rows {
        if row
            .last_message
            .as_ref()
            .is_some_and(|s| !s.trim().is_empty())
        {
            continue;
        }
        row.last_message = None;
        let same_revision = |other: &Session| {
            other.id == row.id
                && other.agent == row.agent
                && other.updated_at_ms == row.updated_at_ms
        };
        if current.is_some_and(same_revision) {
            row.last_message = messages.iter().rev().find_map(|message| match message {
                Message::User { text, .. } | Message::Assistant { text, .. } => {
                    peno_chat_presentation::message_preview(text)
                }
                _ => None,
            });
        } else if row.updated_at_ms.is_some_and(|time| time > 0) {
            row.last_message = previous
                .iter()
                .find(|old| same_revision(old))
                .and_then(|old| old.last_message.clone());
        }
    }
}

impl Chat {
    pub(super) fn reset_index(self) {
        // Drop link-scoped rows and requests on reconnect, not the phone's disclosure choices.
        self.workspace_target.replace(None);
        self.workspace_preview.replace(None);
        self.workspaces.set(Vec::new());
        self.active_workspace.set(0);
        self.workspace_sessions.set(HashMap::new());
        self.workspace.set(String::new());
        self.agent.set(None);
        self.agents.set(Vec::new());
    }

    pub(super) fn reset_view(self) {
        self.close_approval_notice();
        crate::push::finish_wake(nsh_extra::push::BackgroundResult::NoData);
        self.pending_open.replace(None);
        self.refresh.replace(false);
        self.relay_push.set(None);
        self.registered.set(false);
        self.query.set(None);
        self.workspace_state_initialized.replace(false);
        self.workspace_expanded.set(HashSet::new());
        self.reset_index();
        self.set_conversation_route(None);
        self.current.set(None);
        self.messages.set(Vec::new());
        self.expanded.set(Default::default());
        self.interaction.set(None);
        self.capabilities.set(Capabilities::default());
        self.has_more.set(false);
        self.loading_older.set(false);
        self.truncated.set(false);
        self.queued.set(Vec::new());
        self.controls.set(empty_controls());
        self.sheet_open.set(false);
        self.attach_sheet_open.set(false);
        self.pending_pick.replace(None);
        self.picking.set(false);
        self.composer_height.set(px(44.));
        self.follow_animated.set(false);
        self.draft.set(String::new());
        self.picked_skill.set(None);
        self.drafts.with(|drafts| {
            drafts.clear();
        });
        self.attachments.set(Vec::new());
        self.file_drafts.with(|drafts| drafts.clear());
        self.previews.clear();
        self.upload.set(None);
    }

    pub(super) fn set_draft(self, text: String) {
        self.picked_skill.update(|picked| {
            if picked.as_deref() != Some(text.trim().split_whitespace().next().unwrap_or("")) {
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

    pub(super) fn clear_draft(self) {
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

    pub(super) fn toggle_workspace(self, id: u64) {
        self.workspace_expanded.update(|expanded| {
            if !expanded.remove(&id) {
                expanded.insert(id);
            }
        });
        self.flush_navigation();
    }

    // The link has one request slot. Derive the next missing page from the current
    // disclosures so a group folded while waiting is never queued or reopened.
    pub(super) fn load_expanded_workspace(self) {
        if self.current.with_untracked(Option::is_some) {
            return;
        }
        let active = self.active_workspace.get_untracked();
        let next = self.workspaces.with_untracked(|items| {
            self.workspace_expanded.with_untracked(|expanded| {
                self.workspace_sessions.with_untracked(|pages| {
                    items
                        .iter()
                        .find(|w| {
                            w.id != active && expanded.contains(&w.id) && !pages.contains_key(&w.id)
                        })
                        .map(|w| (w.id, w.collapsed.is_some()))
                })
            })
        });
        let Some((workspace, can_preview)) = next else {
            return;
        };
        if can_preview {
            self.request(Command::WorkspaceSessions { workspace });
            if self.pending.get_untracked() {
                self.workspace_preview.replace(Some(workspace));
            }
        } else {
            // Older hosts only support fetching a page by selecting it.
            self.select_workspace(workspace, None);
        }
    }

    pub(super) fn select_workspace(self, workspace: u64, session: Option<u64>) {
        if self.pending.get_untracked() {
            return;
        }
        self.request(Command::Workspaces {});
        if self.pending.get_untracked() {
            self.workspace_target
                .replace(Some(WorkspaceTarget { workspace, session }));
        }
    }

    fn apply_workspaces(self, active: u64, workspaces: Vec<probe::app::Workspace>) {
        let ids: HashSet<_> = workspaces.iter().map(|w| w.id).collect();
        let available = ids.contains(&active);
        let target = self.workspace_target.get();
        if !workspaces.is_empty() && !self.workspace_state_initialized.replace(true) {
            self.workspace_expanded.set(
                workspaces
                    .iter()
                    .filter(|w| w.id == active || w.collapsed == Some(false))
                    .map(|w| w.id)
                    .collect(),
            );
        } else {
            self.workspace_expanded
                .update(|expanded| expanded.retain(|id| ids.contains(id)));
        }
        self.workspace_sessions
            .update(|pages| pages.retain(|id, _| ids.contains(id)));
        self.workspaces.set(workspaces);
        self.phase.set(Phase::Online);
        if active != self.active_workspace.get_untracked() || !available {
            self.active_workspace.set(active);
            self.workspace.set(String::new());
            self.query.set(None);
            self.agents.set(Vec::new());
        }
        if let Some(target) = target {
            if ids.contains(&target.workspace) {
                self.request(Command::SelectWorkspace {
                    workspace: target.workspace,
                });
            } else {
                self.workspace_target.replace(None);
                self.error.set(i18n::workspace_unavailable().into());
            }
        } else if available {
            self.request(Command::List {});
        }
    }

    pub(super) fn apply(self, view: View, sent: bool) {
        let sent_message = if sent {
            let target = self.remember_sent_files(&view);
            self.clear_draft();
            target
        } else {
            None
        };
        crate::push::finish_wake(nsh_extra::push::BackgroundResult::NewData);
        self.loading_older.set(false);
        match view {
            View::Workspaces { active, workspaces } => {
                self.apply_workspaces(active, workspaces);
            }
            View::Sessions {
                workspace,
                workspace_count,
                agent,
                agents,
                agent_icons,
                mut sessions,
                truncated,
                capabilities,
            } => {
                // Preview replies share the list format, but must not touch the active
                // workspace, search, navigation, approvals or creation controls.
                if let Some(id) = self.workspace_preview.replace(None) {
                    self.workspace_sessions.update(|pages| {
                        pages.insert(
                            id,
                            WorkspacePage {
                                sessions,
                                truncated,
                                agent_icons,
                            },
                        );
                    });
                    return;
                }
                if capabilities.approvals
                    && let Some((id, title)) = sessions
                        .iter()
                        .find(|session| session.status == Status::Approval)
                        .map(|session| (session.id, session.title.clone()))
                {
                    let heading = tr("Approval required", "需要审批");
                    self.show_approval_notice(id, heading, &title);
                } else {
                    self.close_approval_notice();
                }
                // A confirmed switch can change identity even if the two names match.
                let target = self.workspace_target.replace(None);
                if let Some(target) = target {
                    self.active_workspace.set(target.workspace);
                }
                let id = self.active_workspace.get_untracked();
                let renamed = self
                    .workspace
                    .with_untracked(|current| *current != workspace);
                if target.is_some() || renamed {
                    self.query.set(None);
                } else {
                    self.workspace_sessions.with_untracked(|pages| {
                        let previous = pages.get(&id).map_or(&[][..], |p| p.sessions.as_slice());
                        self.current.with_untracked(|current| {
                            self.messages.with_untracked(|messages| {
                                fill_previews(&mut sessions, previous, current.as_ref(), messages);
                            });
                        });
                    });
                }
                self.name_desktop(&workspace);
                // A live update can also come from a desktop-side workspace change.
                // Re-read IDs instead of matching possibly duplicate display names.
                let directory_changed = self
                    .workspaces
                    .with_untracked(|items| workspace_count != 0 && workspace_count != items.len());
                if directory_changed
                    || (renamed
                        && target.is_none()
                        && !self.workspace.with_untracked(String::is_empty))
                {
                    self.refresh.replace(true);
                }
                self.workspace.set(workspace);
                self.agent.set(agent);
                self.agents.set(agents);
                self.workspace_sessions.update(|pages| {
                    pages.insert(
                        id,
                        WorkspacePage {
                            sessions,
                            truncated,
                            agent_icons,
                        },
                    );
                });
                self.capabilities.set(capabilities);
                self.interaction.set(None);
                self.queued.set(Vec::new());
                self.controls.set(empty_controls());
                self.sheet_open.set(false);
                if let Some(session) = self.current.get_untracked() {
                    let text = self.draft.get_untracked();
                    if !text.is_empty() {
                        self.drafts.with(|drafts| {
                            drafts.insert(session.id, text);
                            self.save_drafts(drafts);
                        });
                    }
                    self.draft.set(String::new());
                }
                self.current.set(None);
                self.attachments.set(Vec::new());
                self.attach_sheet_open.set(false);
                self.pending_pick.replace(None);
                self.picking.set(false);
                self.messages.set(Vec::new());
                self.expanded.set(Default::default());
                self.has_more.set(false);
                self.phase.set(Phase::Online);
                self.set_conversation_route(None);
                if let Some(session) = target.and_then(|t| t.session) {
                    self.request(Command::Open { session });
                }
            }
            View::Conversation {
                session,
                messages,
                interaction,
                queued,
                controls,
                has_more,
                truncated,
                capabilities,
            } => {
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
                self.controls.set(*controls);
                let previous = self.current.get_untracked();
                if sent
                    || previous
                        .as_ref()
                        .is_some_and(|s| s.agent != session.agent || s.writable != session.writable)
                {
                    self.skills.set(Default::default());
                }
                if previous.as_ref().map(|s| s.id) != Some(session.id) {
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
                    self.messages.set(messages);
                    self.expanded.set(Default::default());
                    self.has_more.set(has_more);
                    self.truncated.set(truncated);
                    self.sheet_open.set(false);
                    self.composer_height.set(px(44.));
                    self.follow_animated.set(false);
                    self.set_conversation_route(Some(session.id));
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
                self.current.set(Some(session));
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
                    let merged =
                        merge_messages(messages, self.messages.with_untracked(|rows| rows.clone()));
                    self.messages.set(merged);
                    self.has_more.set(has_more);
                    self.truncated.set(self.truncated.get() || truncated);
                }
            }
            View::Error { reason } => {
                self.error.set(request_error(reason).to_owned());
                let preview = self.workspace_preview.replace(None);
                let target = self.workspace_target.replace(None);
                if let Some(id) =
                    preview.or_else(|| target.filter(|t| t.session.is_none()).map(|t| t.workspace))
                {
                    // An unavailable group can be retried with the next tap.
                    self.workspace_expanded.update(|expanded| {
                        expanded.remove(&id);
                    });
                }
                if preview.is_some() || target.is_some() {
                    if reason == Problem::Missing {
                        self.error.set(i18n::workspace_unavailable().into());
                    }
                    return;
                }
                if reason == Problem::Missing && self.current.with_untracked(Option::is_some) {
                    self.current.set(None);
                    self.messages.set(vec![]);
                    self.expanded.set(Default::default());
                    self.has_more.set(false);
                    self.interaction.set(None);
                    self.draft.set(String::new());
                    self.workspace_sessions.update(|pages| {
                        pages.remove(&self.active_workspace.get_untracked());
                    });
                    self.set_conversation_route(None);
                    self.request(Command::Workspaces {});
                }
            }
        }
    }

    pub(super) fn request(self, command: Command) {
        if self.pending.get_untracked() {
            return;
        }
        let sending = matches!(
            command,
            Command::Send { .. } | Command::SendAttachments { .. }
        );
        self.error.set(String::new());
        if self
            .commands
            .with(|tx| tx.as_ref().is_some_and(|tx| tx.try_send(command).is_ok()))
        {
            self.sending.set(sending);
            self.pending.set(true);
        } else {
            self.error.set(link_error(Failure::Transport).to_owned());
        }
    }

    pub(super) fn send(self) {
        let Some(s) = self.current.get_untracked() else {
            return;
        };
        if !self.attachments.with_untracked(|files| !files.is_empty())
            && self
                .draft
                .with_untracked(|text| crate::chat::skills::is_model_command(text))
            && self.picked_skill.get_untracked().is_none()
        {
            self.clear_draft();
            dismiss_keyboard();
            self.sheet_open.set(true);
            return;
        }
        let can_queue = self.capabilities.with(|c| c.queue);
        let sendable = s.status == Status::Idle
            || (can_queue && matches!(s.status, Status::Running | Status::Approval));
        if !s.writable || !sendable {
            return;
        }
        let text = self.draft.get_untracked().trim().to_owned();
        let has_attachments = self.attachments.with_untracked(|files| !files.is_empty());
        if (text.is_empty() && !has_attachments) || text.len() > MAX_PROMPT_BYTES {
            self.error
                .set(request_error(Problem::InvalidPrompt).to_owned());
            return;
        }
        if self.picking.get_untracked() || self.pending.get_untracked() {
            return;
        }
        let command = if has_attachments {
            if s.status != Status::Idle || !self.capabilities.with_untracked(|c| c.attachments) {
                return;
            }
            Command::SendAttachments {
                session: s.id,
                text,
                attachments: self
                    .attachments
                    .with_untracked(|files| files.iter().map(|f| f.meta.clone()).collect()),
            }
        } else {
            Command::Send {
                session: s.id,
                text,
                picked_skill: self.picked_skill.get_untracked(),
            }
        };
        if serde_json::to_vec(&Query {
            id: u64::MAX,
            command: command.clone(),
        })
        .map_or(true, |v| v.len() > probe::app::MAX_FRAME_BYTES)
        {
            self.error.set(request_error(Problem::InvalidPrompt).into());
            return;
        }
        self.request(command);
    }

    pub(super) fn create_session(self, id: &str) {
        if self.phase.get_untracked() == Phase::Online
            && self
                .agents
                .with_untracked(|agents| agents.iter().any(|agent| agent.id == id))
        {
            self.request(Command::New {
                agent: Some(id.to_owned()),
            });
        }
    }

    pub(super) fn open_model_picker(self) {
        self.clear_draft();
        dismiss_keyboard();
        self.sheet_open.set(true);
    }

    pub(super) fn set_model(self, model: ModelOption) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.request(Command::SetModel {
            session: session.id,
            id: model.id,
            provider: model.provider,
        });
    }

    pub(super) fn set_effort(self, effort: Option<String>) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.request(Command::SetEffort {
            session: session.id,
            effort,
        });
    }

    pub(super) fn set_permission_mode(self, mode: String) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.request(Command::SetPermissionMode {
            session: session.id,
            mode,
        });
    }

    pub(super) fn rename(self) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.sheet_open.set(false);
        let previous = session.title.clone();
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(tr("Rename session", "重命名会话"))
                    .input(
                        AlertDialogInput::new()
                            .default_value(previous.clone())
                            .placeholder(tr("Session title", "会话标题"))
                            .select_text_on_focus(true)
                            .required(true),
                    )
                    .cancel("cancel", tr("Cancel", "取消"))
                    .action("rename", tr("Rename", "重命名"))
                    .show();
                let Ok(result) = answer.await else {
                    return;
                };
                if result.action.as_deref() != Some("rename") {
                    return;
                }
                let Some(title) = result.value else {
                    return;
                };
                let title = title.trim().to_owned();
                if title.is_empty() || title == previous {
                    return;
                }
                self.request(Command::Rename {
                    session: session.id,
                    title,
                });
            });
        });
    }

    pub(super) fn delete_session(self) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.sheet_open.set(false);
        let message = delete_session_message(&session.title);
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(tr("Delete session?", "删除会话？"))
                    .description(message)
                    .cancel("cancel", tr("Cancel", "取消"))
                    .destructive("delete", tr("Delete", "删除"))
                    .show();
                if answer
                    .await
                    .is_ok_and(|result| result.action.as_deref() == Some("delete"))
                {
                    self.request(Command::Delete {
                        session: session.id,
                    });
                }
            });
        });
    }

    pub(super) fn pin_session(self) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.sheet_open.set(false);
        self.request(Command::Pin {
            session: session.id,
            pinned: !session.pinned,
        });
    }

    pub(super) fn archive_session(self) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.sheet_open.set(false);
        self.request(Command::Archive {
            session: session.id,
            archived: true,
        });
    }

    pub(super) fn load_older(self) {
        if !self.has_more.get_untracked() || self.pending.get_untracked() {
            return;
        }
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        let Some(before) = self
            .messages
            .with_untracked(|rows| rows.first().map(message_id))
        else {
            return;
        };
        self.request(Command::History {
            session: session.id,
            before,
        });
        if self.pending.get_untracked() {
            self.loading_older.set(true);
        }
    }

    pub(super) fn stop(self) {
        let Some(s) = self.current.get_untracked() else {
            return;
        };
        self.request(Command::Stop { session: s.id });
    }

    pub(super) fn respond(self, decision: Decision) {
        let Some(s) = self.current.get_untracked() else {
            return;
        };
        let Some(Interaction::Approval { request_id, .. }) = self.interaction.get_untracked()
        else {
            return;
        };
        self.request(Command::Respond {
            session: s.id,
            request_id,
            decision,
        });
    }

    fn set_conversation_route(self, id: Option<u64>) {
        self.skills.set(Default::default());
        self.previews.close();
        self.routes.update(|routes| {
            routes.retain(|route| !matches!(route, Route::Conversation(_)));
            if let Some(id) = id {
                routes.push(Route::Conversation(id));
            }
        });
    }

    pub(super) fn leave_conversation(self) {
        self.pending_pick.replace(None);
        self.picking.set(false);
        self.set_conversation_route(None);
        dismiss_keyboard();
        self.refresh.replace(true);
        self.flush_navigation();
    }
}
