use super::*;

impl Chat {
    pub(in crate::chat) fn request(self, command: Command) {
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

    pub(in crate::chat) fn send(self) {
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

    /// Opens a fresh draft chat page in the link's active workspace with the default agent.
    pub(in crate::chat) fn create_default_session(self) {
        if self.phase.get_untracked() != Phase::Online || self.agents.with_untracked(Vec::is_empty)
        {
            return;
        }
        self.new_session_workspace.set(None);
        self.preserve_draft_on_open.replace(false);
        self.opening_new.replace(true);
        self.request(Command::New {
            agent: None,
            workspace: None,
        });
        if !self.pending.get_untracked() {
            self.opening_new.replace(false);
        }
    }

    /// Opens a fresh draft chat page in the chosen workspace with the default agent.
    pub(in crate::chat) fn new_session_in_workspace(self, workspace: u64) {
        if self.phase.get_untracked() != Phase::Online
            || self.pending.get_untracked()
            || self.agents.with_untracked(Vec::is_empty)
            || !self
                .workspaces
                .with_untracked(|list| list.iter().any(|w| w.id == workspace))
        {
            return;
        }
        self.new_session_workspace.set(Some(workspace));
        self.preserve_draft_on_open.replace(false);
        self.opening_new.replace(true);
        self.request(Command::New {
            agent: None,
            workspace: Some(workspace),
        });
        if !self.pending.get_untracked() {
            self.opening_new.replace(false);
            self.new_session_workspace.set(None);
        }
    }

    /// Switches an untouched draft to another workspace while keeping typed text.
    pub(in crate::chat) fn switch_draft_workspace(self, workspace: u64) {
        let Some(session) = self.current.get_untracked().filter(|s| s.draft) else {
            return;
        };
        if self.phase.get_untracked() != Phase::Online
            || self.pending.get_untracked()
            || !self
                .workspaces
                .with_untracked(|list| list.iter().any(|w| w.id == workspace))
        {
            return;
        }
        let agent = session.agent_id.clone().or_else(|| {
            self.agents.with_untracked(|agents| {
                agents
                    .iter()
                    .find(|a| a.name == session.agent || a.id == session.agent)
                    .map(|a| a.id.clone())
            })
        });
        let active = self.active_workspace.get_untracked();
        // Omit `workspace` when targeting the link's current workspace.
        let wire = (workspace != active).then_some(workspace);
        self.switch_draft(agent, wire, Some(workspace));
    }

    /// Switches an untouched draft to another agent in its current workspace, keeping typed text.
    pub(in crate::chat) fn switch_draft_agent(self, agent: String) {
        if !self.current.get_untracked().is_some_and(|s| s.draft)
            || self.phase.get_untracked() != Phase::Online
            || self.pending.get_untracked()
            || !self
                .agents
                .with_untracked(|agents| agents.iter().any(|a| a.id == agent))
        {
            return;
        }
        self.switch_draft(Some(agent), None, None);
    }

    fn switch_draft(self, agent: Option<String>, workspace: Option<u64>, target: Option<u64>) {
        self.error.set(String::new());
        self.new_session_workspace.set(target);
        self.preserve_draft_on_open.replace(true);
        self.opening_new.replace(true);
        self.request(Command::New { agent, workspace });
        if !self.pending.get_untracked() {
            self.opening_new.replace(false);
            self.preserve_draft_on_open.replace(false);
        }
    }

    pub(in crate::chat) fn open_model_picker(self) {
        self.clear_draft();
        dismiss_keyboard();
        self.sheet_open.set(true);
    }

    pub(in crate::chat) fn set_model(self, model: ModelOption) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.request(Command::SetModel {
            session: session.id,
            id: model.id,
            provider: model.provider,
        });
    }

    pub(in crate::chat) fn set_effort(self, effort: Option<String>) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.request(Command::SetEffort {
            session: session.id,
            effort,
        });
    }

    pub(in crate::chat) fn withdraw_queued(self, id: u64) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        if !self.capabilities.with(|c| c.queue_actions) {
            return;
        }
        self.request(Command::WithdrawQueued {
            session: session.id,
            id,
        });
    }

    pub(in crate::chat) fn remove_queued(self, id: u64) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        if !self.capabilities.with(|c| c.queue_actions) {
            return;
        }
        self.request(Command::RemoveQueued {
            session: session.id,
            id,
        });
    }

    pub(in crate::chat) fn promote_queued(self, id: u64) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        if !self.capabilities.with(|c| c.queue_actions) {
            return;
        }
        self.request(Command::PromoteQueued {
            session: session.id,
            id,
        });
    }

    pub(in crate::chat) fn resume_queue(self) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        if !self.capabilities.with(|c| c.queue_actions) {
            return;
        }
        self.request(Command::ResumeQueue {
            session: session.id,
        });
    }

    pub(in crate::chat) fn set_permission_mode(self, mode: String) {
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
    pub(in crate::chat) fn same_session(self, link: &mpsc::Sender<Command>, id: u64) -> bool {
        self.commands
            .with(|tx| tx.as_ref().is_some_and(|tx| tx.same_channel(link)))
            && self
                .current
                .with_untracked(|s| s.as_ref().is_some_and(|s| s.id == id))
    }

    pub(in crate::chat) fn rename(self) {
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
                    .action("rename", i18n::rename())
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

    pub(in crate::chat) fn delete_session(self) {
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
                    .destructive("delete", i18n::delete())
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

    pub(in crate::chat) fn pin_session(self) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.sheet_open.set(false);
        self.request(Command::Pin {
            session: session.id,
            pinned: !session.pinned,
        });
    }

    pub(in crate::chat) fn archive_session(self) {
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
                    .action("archive", i18n::archive())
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

    pub(in crate::chat) fn same_listed_session(
        self,
        link: &mpsc::Sender<Command>,
        id: u64,
    ) -> bool {
        self.commands
            .with(|tx| tx.as_ref().is_some_and(|tx| tx.same_channel(link)))
            && self.workspaces.with_untracked(|workspaces| {
                workspaces
                    .iter()
                    .any(|w| w.sessions.iter().any(|s| s.id == id))
            })
    }

    pub(in crate::chat) fn pin_listed_session(self, session: u64, pinned: bool) {
        self.request(Command::Pin { session, pinned });
    }

    pub(in crate::chat) fn rename_listed_session(self, session: Session) {
        let Some(link) = self.commands.with(|tx| tx.clone()) else {
            return;
        };
        let previous = session.title.clone();
        let id = session.id;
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
                    .action("rename", i18n::rename())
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
                if title.is_empty() || title == previous || !self.same_listed_session(&link, id) {
                    return;
                }
                self.request(Command::Rename { session: id, title });
            });
        });
    }

    pub(in crate::chat) fn archive_listed_session(self, session: Session) {
        let Some(link) = self.commands.with(|tx| tx.clone()) else {
            return;
        };
        let message = i18n::archive_session_message(&session.title, &self.active_desktop_label());
        let id = session.id;
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(tr("Archive this session?", "归档此会话？"))
                    .description(message)
                    .cancel("cancel", tr("Cancel", "取消"))
                    .action("archive", i18n::archive())
                    .show()
                    .await;
                if answer.is_ok_and(|result| result.action.as_deref() == Some("archive"))
                    && self.same_listed_session(&link, id)
                {
                    self.request(Command::Archive {
                        session: id,
                        archived: true,
                    });
                }
            });
        });
    }

    pub(in crate::chat) fn delete_listed_session(self, session: Session) {
        let Some(link) = self.commands.with(|tx| tx.clone()) else {
            return;
        };
        let message = delete_session_message(&session.title, &self.active_desktop_label());
        let id = session.id;
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(tr("Delete this session?", "删除此会话？"))
                    .description(message)
                    .cancel("cancel", tr("Cancel", "取消"))
                    .destructive("delete", i18n::delete())
                    .show()
                    .await;
                if answer.is_ok_and(|result| result.action.as_deref() == Some("delete"))
                    && self.same_listed_session(&link, id)
                {
                    self.request(Command::Delete { session: id });
                }
            });
        });
    }

    pub(in crate::chat) fn load_older(self) {
        if self.phase.get_untracked() != Phase::Online
            || !self.has_more.get_untracked()
            || self.pending.get_untracked()
        {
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

    pub(in crate::chat) fn stop(self) {
        let Some(s) = self.current.get_untracked() else {
            return;
        };
        self.request(Command::Stop { session: s.id });
    }

    pub(in crate::chat) fn respond(self, decision: Decision) {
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

    pub(in crate::chat) fn set_conversation_route(self, id: Option<u64>) {
        self.skills.set(Default::default());
        self.previews.close();
        self.routes.update(|routes| {
            routes.retain(|route| !matches!(route, Route::Conversation(_)));
            if let Some(id) = id {
                routes.push(Route::Conversation(id));
            }
        });
    }

    pub(in crate::chat) fn leave_conversation(self) {
        self.flush_offline_cache_writes();
        self.invalidate_session_cache_load();
        self.voice.stop_for_navigation();
        self.pending_pick.replace(None);
        self.picking.set(false);
        self.pending_open.replace(None);
        self.workspace_target.replace(None);
        self.options_page.set(OptionsPage::Home);
        self.set_conversation_route(None);
        dismiss_keyboard();
        self.refresh.replace(true);
        self.flush_navigation();
    }
}
