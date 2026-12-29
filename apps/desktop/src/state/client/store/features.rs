use super::*;

impl Store {
    pub fn automations_signal(&self) -> Signal<Vec<Automation>> {
        self.inner.with(|inner| inner.automations)
    }

    pub fn automation_runs_signal(&self) -> Signal<Vec<AutomationRun>> {
        self.inner.with(|inner| inner.automation_runs)
    }

    pub(crate) fn main_pane_signal(&self) -> Signal<MainPane> {
        self.inner.with(|inner| inner.main_pane)
    }

    pub fn quotas_signal(&self) -> Signal<Vec<ProviderQuota>> {
        self.inner.with(|inner| inner.quotas)
    }

    pub fn quota_refreshing_signal(&self) -> Signal<bool> {
        self.inner.with(|inner| inner.quota_refreshing)
    }

    pub fn quota_enabled_providers_signal(&self) -> Signal<Vec<ProviderKind>> {
        self.inner.with(|inner| inner.quota_enabled_providers)
    }

    pub fn open_usage(&self) {
        self.main_pane_signal().set(MainPane::Usage);
    }

    pub fn toggle_usage(&self) {
        self.main_pane_signal().update(|pane| {
            *pane = if *pane == MainPane::Usage {
                MainPane::Chat
            } else {
                MainPane::Usage
            };
        });
    }

    pub fn refresh_quotas(&self) {
        self.call_or_log("refresh_quotas", json!({}));
    }

    pub fn refresh_provider_quota(&self, provider: ProviderKind) {
        self.call_or_log("refresh_quotas", json!({ "provider": provider }));
    }

    pub fn set_quota_provider_enabled(&self, provider: ProviderKind, enabled: bool) {
        self.call_or_log(
            "set_quota_provider_enabled",
            json!({ "provider": provider, "enabled": enabled }),
        );
    }

    pub fn open_automations(&self) {
        self.main_pane_signal().set(MainPane::Schedule);
    }

    pub fn automation_runs_for(&self, id: u64) -> Vec<AutomationRun> {
        self.automation_runs_signal().with_untracked(|runs| {
            runs.iter()
                .rev()
                .filter(|run| run.automation_id == id)
                .cloned()
                .collect()
        })
    }

    pub async fn create_automation(&self, input: AutomationInput) -> Result<u64, String> {
        let result = self
            .call_method("create_automation", json!({ "input": input }))
            .await?;
        serde_json::from_value(result).map_err(|error| error.to_string())
    }

    pub async fn update_automation(&self, id: u64, input: AutomationInput) -> Result<(), String> {
        self.call_method("update_automation", json!({ "id": id, "input": input }))
            .await
            .map(|_| ())
    }

    pub fn delete_automation(&self, id: u64) {
        self.call_or_log("delete_automation", json!({ "id": id }));
    }

    pub fn set_automation_enabled(&self, id: u64, enabled: bool) {
        self.call_or_log(
            "set_automation_enabled",
            json!({ "id": id, "enabled": enabled }),
        );
    }

    pub async fn run_automation_now(&self, id: u64) -> Result<u64, String> {
        let result = self
            .call_method("run_automation_now", json!({ "id": id }))
            .await?;
        serde_json::from_value(result).map_err(|error| error.to_string())
    }

    pub fn bots_signal(&self) -> Signal<Vec<Bot>> {
        self.inner.with(|inner| inner.bots)
    }

    pub fn bot(&self, id: BotId) -> Option<Bot> {
        self.bots_signal()
            .with_untracked(|list| list.iter().find(|bot| bot.id == id).cloned())
    }

    pub fn suggested_bot_avatar(&self) -> String {
        self.call_method_sync("suggested_bot_avatar", json!({}))
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_else(|| "bunny".to_owned())
    }

    pub fn bot_settings_signal(&self) -> Signal<Option<BotSettingsTarget>> {
        self.inner.with(|inner| inner.bot_settings)
    }

    pub fn open_new_bot(&self) {
        self.bot_settings_signal().set(Some(BotSettingsTarget::New));
    }

    pub fn open_bot_settings(&self, id: BotId) {
        if self.bot(id).is_some() {
            self.bot_settings_signal()
                .set(Some(BotSettingsTarget::Bot(id)));
        }
    }

    pub fn close_bot_settings(&self) {
        self.bot_settings_signal().set(None);
    }

    pub fn bot_docs(&self, id: BotId) -> (String, String) {
        self.call_method_sync("bot_docs", json!({ "id": id }))
            .ok()
            .and_then(|value| serde_json::from_value::<(String, String)>(value).ok())
            .unwrap_or_default()
    }

    pub async fn save_bot(&self, id: Option<BotId>, input: &BotInput) -> Result<BotId, String> {
        let result = self
            .call_method("save_bot", json!({ "id": id, "input": input }))
            .await?;
        serde_json::from_value(result).map_err(|error| error.to_string())
    }

    pub fn delete_bot(&self, id: BotId) {
        self.call_or_log("delete_bot", json!({ "id": id }));
        if self.bot(id).is_none() {
            self.close_bot_settings();
        }
    }

    pub async fn open_bot(&self, bot_id: BotId) -> bool {
        let opened = matches!(
            self.call_method("open_bot", json!({ "id": bot_id })).await,
            Ok(Value::Bool(true))
        );
        if opened {
            self.inner.with(|inner| inner.last_bot.set(Some(bot_id)));
            self.show_directory(true);
        }
        opened
    }

    pub fn bot_sessions(&self, bot_id: BotId) -> Vec<BotSessionRef> {
        let workspaces = self
            .workspaces_signal()
            .with_untracked(|list| list.iter().copied().enumerate().collect::<Vec<_>>());
        let mut chats = Vec::new();
        for (workspace_index, workspace) in workspaces {
            let entries = workspace.sessions.with_untracked(|list| list.clone());
            for entry in entries {
                let (is_bot, home, archived) = entry.model.meta.with_untracked(|meta| {
                    (meta.bot_id == Some(bot_id), meta.bot_home, meta.archived)
                });
                if is_bot && !archived {
                    chats.push(BotSessionRef {
                        workspace,
                        workspace_index,
                        entry,
                        home,
                    });
                }
            }
        }
        chats
    }
}
