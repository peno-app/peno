use super::*;

fn merge_messages(older: Vec<Message>, newer: Vec<Message>) -> Vec<Message> {
    let mut merged = BTreeMap::new();
    for message in older.into_iter().chain(newer) {
        merged.insert(message_id(&message), message);
    }
    merged.into_values().collect()
}

// History previews can arrive later. Never reuse a reply from a different revision.
fn fill_previews(
    rows: &mut [Session],
    previous: &[Session],
    current: Option<&Session>,
    messages: &[Message],
) {
    // Directory updates include every group; avoid scanning all previous rows per miss.
    let previews: HashMap<_, _> = previous
        .iter()
        .filter(|row| row.last_message.is_some())
        .map(|row| (row.id, row))
        .collect();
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
            row.last_message = previews
                .get(&row.id)
                .filter(|old| same_revision(old))
                .and_then(|old| old.last_message.clone());
        }
    }
}

impl Chat {
    pub(super) fn reset_index(self) {
        // Drop link-scoped rows and requests on reconnect, not the phone's disclosure choices.
        self.workspace_target.replace(None);
        self.pending_open.replace(None);
        self.pending_usage.set(Vec::new());
        self.workspaces.set(Vec::new());
        self.workspace_agent_icons.set(BTreeMap::new());
        self.active_workspace.set(0);
        self.workspace.set(String::new());
        self.agent.set(None);
        self.agents.set(Vec::new());
    }

    pub(super) fn reset_view(self) {
        self.close_approval_notice();
        crate::push::finish_wake(nsh_extra::push::BackgroundResult::NoData);
        self.pending_open.replace(None);
        self.opening_new.replace(false);
        self.refresh.replace(false);
        self.clear_usage_timeout();
        self.quotas.set(Vec::new());
        self.provider_icons.set(BTreeMap::new());
        self.usage_sheet.set(None);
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
        self.voice.stop_for_navigation();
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

    pub(super) fn start_voice(self) {
        if self.voice.is_active() {
            self.voice.finish();
            return;
        }
        if self.current.get_untracked().is_none() {
            return;
        }
        let draft = self.draft.get_untracked();
        let caret = self.draft_caret.with(|v| v.clone());
        dismiss_keyboard();
        let input_ref = self.voice_input_ref.with(|v| v.clone());
        if let Some(input_ref) = input_ref {
            input_ref.blur();
        }
        let apply: voice::ApplyDraft = std::rc::Rc::new(move |text, caret| {
            self.set_draft(text);
            self.draft_caret.replace(caret);
            if let (Some(caret), Some(input_ref)) =
                (caret, self.voice_input_ref.with(|v| v.clone()))
            {
                input_ref.set_selection(caret, caret);
            }
        });
        let lang = self.voice_lang.get_untracked();
        let current_draft = std::rc::Rc::new(move || self.draft.get_untracked());
        self.voice.start(draft, caret, lang, current_draft, apply);
    }

    pub(super) fn cancel_voice(self) {
        let apply: voice::ApplyDraft = std::rc::Rc::new(move |text, caret| {
            self.set_draft(text);
            self.draft_caret.replace(caret);
            if let (Some(caret), Some(input_ref)) = (caret, self.voice_input_ref.with(|v| *v)) {
                input_ref.set_selection(caret, caret);
            }
        });
        self.voice.cancel(apply);
        self.composer_height.set(px(44.));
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
    }

    fn select_workspace_for_open(self, workspace: u64, session: u64) {
        self.workspace_target.replace(Some((workspace, session)));
        self.request(Command::SelectWorkspace { workspace });
        if !self.pending.get_untracked() {
            // No command is in flight to deliver the reply (e.g. offline);
            // keep the target queued so `flush_navigation` can retry it.
            self.pending_open.replace(Some((workspace, session)));
        }
    }

    pub(super) fn open_conversation(self, workspace: u64, session: Session) {
        let target_workspace = if workspace != 0 {
            workspace
        } else {
            self.active_workspace.get_untracked()
        };
        // If a draft or composer state belongs to a previously open conversation,
        // keep its draft saved and reset transient composer fields for the new one.
        let previous_id = self.current.get_untracked().map(|s| s.id);
        if previous_id != Some(session.id) {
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
            self.controls.set(empty_controls());
            self.sheet_open.set(false);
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
    }

    fn conversation_route_id(self) -> Option<u64> {
        self.routes.with_untracked(|routes| {
            routes.iter().rev().find_map(|route| match route {
                Route::Conversation(id) => Some(*id),
                _ => None,
            })
        })
    }

    fn apply_workspaces(
        self,
        active: u64,
        mut workspaces: Vec<probe::app::Workspace>,
        agent: Option<String>,
        agents: Vec<AgentOption>,
        agent_icons: BTreeMap<String, String>,
        capabilities: Capabilities,
    ) {
        let ids: HashSet<_> = workspaces.iter().map(|w| w.id).collect();
        if !workspaces.is_empty() && !self.workspace_state_initialized.replace(true) {
            self.workspace_expanded.set(
                workspaces
                    .iter()
                    .filter(|w| w.id == active || !w.collapsed)
                    .map(|w| w.id)
                    .collect(),
            );
        } else {
            self.workspace_expanded
                .update(|expanded| expanded.retain(|id| ids.contains(id)));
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
        if selected.is_some() {
            self.name_desktop(&name);
        }
        self.active_workspace.set(active);
        self.workspace.set(name);
        self.agent.set(agent);
        self.agents
            .set(if selected.is_some() { agents } else { vec![] });
        self.workspace_agent_icons.set(agent_icons);
        self.workspaces.set(workspaces);
        self.show_index(capabilities);
    }

    fn show_index(self, capabilities: Capabilities) {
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
            self.controls.set(empty_controls());
            self.sheet_open.set(false);
            self.attachments.set(Vec::new());
            self.attach_sheet_open.set(false);
            self.pending_pick.replace(None);
            self.picking.set(false);
            self.voice.stop_for_navigation();
            self.messages.set(Vec::new());
            self.expanded.set(Default::default());
            self.has_more.set(false);
            self.set_conversation_route(None);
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
                agent_icons,
                capabilities,
                more: _,
            } => {
                self.apply_workspaces(active, workspaces, agent, agents, agent_icons, capabilities);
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
                agent_icons,
                mut sessions,
                truncated,
                capabilities,
                ..
            } => {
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
                // A bounded selection reply must not replace the complete directory.
                self.workspace_agent_icons
                    .update(|icons| icons.extend(agent_icons));
                self.active_workspace.set(active);
                self.name_desktop(&workspace);
                self.workspace.set(workspace);
                self.agent.set(agent);
                self.agents.set(agents);
                self.show_index(capabilities);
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
                controls,
                has_more,
                truncated,
                capabilities,
            } => {
                // Ignore unsolicited conversation frames for a different session
                // (e.g. the previous conversation's ticker push arriving late).
                if self
                    .conversation_route_id()
                    .is_some_and(|id| id != session.id)
                {
                    return;
                }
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
                let opening = self.opening_new.replace(false);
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
            View::Usage {
                quotas,
                provider_icons,
                capabilities,
            } => {
                self.capabilities.set(capabilities);
                self.provider_icons.set(provider_icons);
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
                    let merged =
                        merge_messages(messages, self.messages.with_untracked(|rows| rows.clone()));
                    self.messages.set(merged);
                    self.has_more.set(has_more);
                    self.truncated.set(self.truncated.get() || truncated);
                }
            }
            View::Error { reason } => {
                self.opening_new.replace(false);
                let switching = self.workspace_target.replace(None).is_some();
                self.pending_open.replace(None);
                self.error.set(if switching && reason == Problem::Missing {
                    i18n::workspace_unavailable().to_owned()
                } else {
                    request_error(reason).to_owned()
                });
                // Stay on an optimistically opened conversation page so the error
                // is visible; Back pops normally without being forced.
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
        self.voice.stop_for_navigation();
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
        dismiss_keyboard();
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
            self.opening_new.replace(true);
            self.request(Command::New {
                agent: Some(id.to_owned()),
            });
            if !self.pending.get_untracked() {
                self.opening_new.replace(false);
            }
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
        let Some(session) = self.current.get_untracked().filter(|s| s.writable) else {
            return;
        };
        if self.controls.with_untracked(|c| c.permission_mode == mode) {
            return;
        }
        let full_access = mode == "full-access";
        let command = Command::SetPermissionMode {
            session: session.id,
            mode,
        };
        if !full_access {
            self.request(command);
            return;
        }
        let Some(link) = self.commands.with(|tx| tx.clone()) else {
            return;
        };
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(i18n::full_access_title())
                    .description(i18n::full_access_warning())
                    .cancel("cancel", tr("Cancel", "取消"))
                    .destructive("enable", i18n::enable_full_access())
                    .show()
                    .await;
                // Never carry a confirmation across a reconnect or session switch.
                if answer.is_ok_and(|r| r.action.as_deref() == Some("enable"))
                    && self.same_session(&link, session.id)
                    && self
                        .current
                        .with_untracked(|s| s.as_ref().is_some_and(|s| s.writable))
                {
                    self.request(command);
                }
            });
        });
    }

    // Dialogs outlive the menu that opened them. A response must never apply
    // to another computer, even if it happens to have the same session id.
    fn same_session(self, link: &mpsc::Sender<Command>, id: u64) -> bool {
        self.commands
            .with(|tx| tx.as_ref().is_some_and(|tx| tx.same_channel(link)))
            && self
                .current
                .with_untracked(|s| s.as_ref().is_some_and(|s| s.id == id))
    }

    pub(super) fn rename(self) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        let Some(link) = self.commands.with(|tx| tx.clone()) else {
            return;
        };
        self.sheet_open.set(false);
        let previous = session.title.clone();
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(tr("Rename session", "重命名会话"))
                    .description(tr(
                        "Choose a title you can search for on either device.",
                        "输入一个方便在手机和电脑上搜索的标题。",
                    ))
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
                if title.is_empty() || title == previous || !self.same_session(&link, session.id) {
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
        let Some(link) = self.commands.with(|tx| tx.clone()) else {
            return;
        };
        let message = delete_session_message(&session.title, &self.active_desktop_label());
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(tr("Delete this session?", "删除此会话？"))
                    .description(message)
                    .cancel("cancel", tr("Cancel", "取消"))
                    .destructive("delete", tr("Delete", "删除"))
                    .show();
                if answer
                    .await
                    .is_ok_and(|result| result.action.as_deref() == Some("delete"))
                    && self.same_session(&link, session.id)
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
        let Some(link) = self.commands.with(|tx| tx.clone()) else {
            return;
        };
        let message = i18n::archive_session_message(&session.title, &self.active_desktop_label());
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(tr("Archive this session?", "归档此会话？"))
                    .description(message)
                    .cancel("cancel", tr("Cancel", "取消"))
                    .action("archive", tr("Archive", "归档"))
                    .show()
                    .await;
                if answer.is_ok_and(|result| result.action.as_deref() == Some("archive"))
                    && self.same_session(&link, session.id)
                {
                    self.request(Command::Archive {
                        session: session.id,
                        archived: true,
                    });
                }
            });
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
        self.voice.stop_for_navigation();
        self.pending_pick.replace(None);
        self.picking.set(false);
        self.pending_open.replace(None);
        self.workspace_target.replace(None);
        self.set_conversation_route(None);
        dismiss_keyboard();
        self.refresh.replace(true);
        self.flush_navigation();
    }
}
