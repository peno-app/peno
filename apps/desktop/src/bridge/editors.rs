//! The bot and automation editor dialogs: their initial values, schedule
//! preview, and saving.

use nsh_core::element::computed;
use nsh_core::prelude::*;
use nsh_core::{DialogButton, DialogButtonStyle};

use super::models::find_model;
use super::store;
use crate::agent::events::ModelInfo;
use crate::agent::provider::ProviderKind;
use crate::i18n::{chinese, tr};
use crate::schedule_text::{describe_cron, format_local_ms};
use crate::state::{
    Automation, AutomationInput, BOT_DOC_MAX_CHARS, Bot, BotId, BotInput, BotSettingsTarget,
    SchedulePreset, Store, classify_cron, default_bot_memory, default_bot_soul, local_timezone,
    next_occurrence_ms,
};
use crate::ui::{avatar_markup, workspace_display_name};

/// The launch fields both editors share.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct Launch {
    /// Workspace folder; empty runs standalone or is not chosen yet.
    pub workspace: String,
    /// Provider id.
    pub agent: String,
    /// Model key; empty is the provider default.
    pub model: String,
    /// Name of the saved model, shown until the catalog lists it.
    pub model_name: String,
    /// Thinking level; empty is the default.
    pub effort: String,
    /// Permission mode name.
    pub permission: String,
}

/// A workspace to run in.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorkspaceChoice {
    /// Folder path.
    pub path: String,
    /// Display name.
    pub name: String,
}

/// A built-in bot avatar.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct Avatar {
    /// Stored id.
    pub id: String,
    /// Label.
    pub name: String,
    /// SVG markup.
    pub svg: String,
}

/// The bot editor as opened.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BotForm {
    /// The bot edited; absent creates one.
    pub id: Option<u32>,
    /// Name.
    pub name: String,
    /// One-line purpose.
    pub summary: String,
    /// Avatar id.
    pub avatar: String,
    /// It takes messages.
    pub enabled: bool,
    /// SOUL.md.
    pub soul: String,
    /// MEMORY.md.
    pub memory: String,
    /// Launch fields.
    pub launch: Launch,
    /// Workspaces to choose from.
    pub workspaces: Vec<WorkspaceChoice>,
    /// Avatars to choose from.
    pub avatars: Vec<Avatar>,
    /// Characters of each document sent with a message.
    pub doc_limit: u32,
}

/// Whether the bot editor is open.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BotDialog {
    /// Its initial values while open.
    pub form: Option<BotForm>,
}

/// The parts of a schedule the form edits.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct Schedule {
    /// `hourly`, `daily`, `weekdays`, `weekly` or `custom`.
    pub preset: String,
    /// Two-digit hour.
    pub hour: String,
    /// Two-digit minute.
    pub minute: String,
    /// 0 is Sunday.
    pub weekday: u32,
    /// The custom expression.
    pub cron: String,
    /// IANA time zone.
    pub timezone: String,
}

/// The automation editor as opened.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AutomationForm {
    /// The automation edited; absent creates one.
    pub id: Option<u32>,
    /// Name.
    pub name: String,
    /// Prompt.
    pub prompt: String,
    /// Scheduled runs are on.
    pub enabled: bool,
    /// Launch fields.
    pub launch: Launch,
    /// Schedule.
    pub schedule: Schedule,
    /// Workspaces to choose from.
    pub workspaces: Vec<WorkspaceChoice>,
}

/// What a schedule means.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SchedulePreview {
    /// The five-field expression.
    pub cron: String,
    /// Description and next run, or what is wrong.
    pub text: String,
}

/// What saving did.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SaveResult {
    /// Saved; false keeps the dialog open.
    pub saved: bool,
    /// Why it failed.
    pub error: Option<String>,
}

fn id32(id: u64) -> u32 {
    u32::try_from(id).unwrap_or(u32::MAX)
}

fn workspaces(store: Store) -> Vec<WorkspaceChoice> {
    store.workspaces_signal().with_untracked(|list| {
        list.iter()
            .filter(|workspace| workspace.bot_owner.is_none())
            .map(|workspace| WorkspaceChoice {
                path: workspace.path.get_untracked().to_string(),
                name: workspace_display_name(workspace),
            })
            .collect()
    })
}

fn model_key(store: Store, agent: &str, model: Option<&ModelInfo>) -> (String, String) {
    let Some(model) = model else {
        return (String::new(), String::new());
    };
    let listed = ProviderKind::from_name(agent).and_then(|kind| {
        store
            .agent_model_catalog(kind)
            .models
            .into_iter()
            .find(|option| model.same_model(option))
    });
    let key = listed.as_ref().map_or_else(|| model.key(), ModelInfo::key);
    let name = if model.name.is_empty() {
        model.id.clone()
    } else {
        model.name.clone()
    };
    (key, name)
}

fn new_launch(store: Store, standalone: bool) -> Launch {
    let workspace = if standalone {
        String::new()
    } else {
        workspaces(store)
            .first()
            .map(|workspace| workspace.path.clone())
            .unwrap_or_default()
    };
    let kind = store.effective_default_agent();
    Launch {
        workspace,
        agent: kind.as_str().to_owned(),
        model: String::new(),
        model_name: String::new(),
        effort: String::new(),
        permission: store.default_permission_mode_for(kind).as_str().to_owned(),
    }
}

/// The model a launch names: the saved one when unchanged, else the catalog's.
fn chosen_model(store: Store, launch: &Launch, saved: Option<&ModelInfo>) -> Option<ModelInfo> {
    if launch.model.is_empty() {
        return None;
    }
    if let Some(saved) = saved
        && model_key(store, &launch.agent, Some(saved)).0 == launch.model
    {
        return Some(saved.clone());
    }
    let kind = ProviderKind::from_name(&launch.agent)?;
    find_model(store, kind, &launch.model).filter(|model| !model.id.is_empty())
}

fn effort_of(launch: &Launch) -> Option<String> {
    Some(launch.effort.clone()).filter(|effort| !effort.is_empty())
}

fn bot_form(store: Store, target: BotSettingsTarget) -> BotForm {
    let bot: Option<Bot> = match target {
        BotSettingsTarget::New => None,
        BotSettingsTarget::Bot(id) => store.bot(id),
    };
    let (soul, memory) = bot
        .as_ref()
        .map(|bot| store.bot_docs(bot.id))
        .unwrap_or_default();
    let launch = bot.as_ref().map_or_else(
        || new_launch(store, true),
        |bot| {
            let (model, model_name) = model_key(store, &bot.provider, bot.model.as_ref());
            Launch {
                workspace: bot.workspace_path.clone(),
                agent: bot.provider.clone(),
                model,
                model_name,
                effort: bot.effort.clone().unwrap_or_default(),
                permission: bot.permission_mode.clone(),
            }
        },
    );
    BotForm {
        id: bot.as_ref().map(|bot| id32(bot.id)),
        name: bot.as_ref().map(|b| b.name.clone()).unwrap_or_default(),
        summary: bot.as_ref().map(|b| b.summary.clone()).unwrap_or_default(),
        avatar: bot
            .as_ref()
            .map(|b| b.avatar_id().to_owned())
            .unwrap_or_else(|| store.suggested_bot_avatar()),
        enabled: bot.as_ref().is_none_or(|b| b.enabled),
        soul,
        memory,
        launch,
        workspaces: workspaces(store),
        avatars: [
            ("bunny", "Bunny", "小兔"),
            ("bear", "Bear", "小熊"),
            ("frog", "Frog", "青蛙"),
        ]
        .into_iter()
        .map(|(id, en, zh)| Avatar {
            id: id.to_owned(),
            name: tr(en, zh),
            svg: avatar_markup(id).to_owned(),
        })
        .collect(),
        doc_limit: BOT_DOC_MAX_CHARS as u32,
    }
}

fn schedule_of(task: Option<&Automation>) -> Schedule {
    let cron = task.map_or("0 9 * * *", |a| a.cron.as_str());
    let (preset, hour, minute, weekday) = match classify_cron(cron) {
        Ok(SchedulePreset::Hourly { minute }) => ("hourly", 9, minute, 1),
        Ok(SchedulePreset::Daily { hour, minute }) => ("daily", hour, minute, 1),
        Ok(SchedulePreset::Weekdays { hour, minute }) => ("weekdays", hour, minute, 1),
        Ok(SchedulePreset::Weekly {
            weekday,
            hour,
            minute,
        }) => ("weekly", hour, minute, weekday),
        _ => ("custom", 9, 0, 1),
    };
    Schedule {
        preset: preset.to_owned(),
        hour: format!("{hour:02}"),
        minute: format!("{minute:02}"),
        weekday: u32::from(weekday),
        cron: cron.to_owned(),
        timezone: task.map_or_else(local_timezone, |a| a.timezone.clone()),
    }
}

fn cron_of(schedule: &Schedule) -> Result<String, String> {
    if schedule.preset == "custom" {
        return Ok(schedule.cron.trim().to_owned());
    }
    let minute = schedule
        .minute
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|m| *m <= 59)
        .ok_or_else(|| tr("Minute is invalid.", "分钟无效。"))?;
    if schedule.preset == "hourly" {
        return Ok(format!("{minute} * * * *"));
    }
    let hour = schedule
        .hour
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|h| *h <= 23)
        .ok_or_else(|| tr("Hour is invalid.", "小时无效。"))?;
    let days = match schedule.preset.as_str() {
        "weekly" => schedule.weekday.min(6).to_string(),
        "weekdays" => "1-5".to_owned(),
        _ => "*".to_owned(),
    };
    Ok(format!("{minute} {hour} * * {days}"))
}

fn preview(schedule: &Schedule) -> SchedulePreview {
    let Ok(cron) = cron_of(schedule) else {
        return SchedulePreview {
            cron: schedule.cron.clone(),
            text: tr("Enter a valid schedule.", "请输入有效的调度时间。"),
        };
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let text = match next_occurrence_ms(&cron, &schedule.timezone, now) {
        Ok(next) => format!(
            "{} · {} {}",
            describe_cron(&cron),
            tr("next run", "下次运行"),
            format_local_ms(next)
        ),
        Err(_) => tr("Cron expression is invalid.", "Cron 表达式无效。"),
    };
    SchedulePreview { cron, text }
}

/// Asks before granting full access for the first time.
async fn confirm_full_access(needed: bool) -> bool {
    if !needed {
        return true;
    }
    let copy = peno_chat_presentation::full_access_confirmation(chinese());
    let answer = nsh_core::element::dialog(AlertDialogRequest {
        id: 0,
        title: Some(copy.title.to_owned()),
        message: Some(copy.message.to_owned()),
        buttons: vec![
            DialogButton {
                text: tr("Cancel", "取消"),
                style: DialogButtonStyle::Cancel,
            },
            DialogButton {
                text: copy.confirm.to_owned(),
                style: DialogButtonStyle::Destructive,
            },
        ],
        cancelable: true,
        sheet: false,
        input: None,
    })
    .await;
    answer.index == 1
}

const FULL_ACCESS: &str = "full-access";

fn result(outcome: Result<(), String>) -> SaveResult {
    SaveResult {
        saved: outcome.is_ok(),
        error: outcome.err(),
    }
}

const CANCELLED: SaveResult = SaveResult {
    saved: false,
    error: None,
};

fn confirm_delete_bot(store: Store, id: BotId) {
    let name = store.bot(id).map(|bot| bot.name).unwrap_or_default();
    spawn(async move {
        let answer = nsh_core::element::dialog(AlertDialogRequest {
            id: 0,
            title: Some(if crate::i18n::chinese() { format!("删除“{name}”？") } else { format!("Delete {name}?") }),
            message: Some(tr("This removes the bot’s chats and home files, including its persona and saved memory.", "这将删除 Bot 的会话与主目录文件，包括人格和已保存的记忆。")),
            buttons: vec![DialogButton { text: tr("Cancel", "取消"), style: DialogButtonStyle::Cancel },
                DialogButton { text: tr("Delete", "删除"), style: DialogButtonStyle::Destructive }],
            cancelable: true, sheet: false, input: None,
        }).await;
        if answer.index == 1 {
            store.delete_bot(id);
        }
    });
}

/// The editor dialogs' state and commands.
#[module]
pub struct Editors;

#[module]
impl Editors {
    /// The bot editor, opened from anywhere through the store.
    pub fn bot_dialog(_cx: &mut ModuleCx) -> Memo<BotDialog> {
        let store = store();
        computed(move || BotDialog {
            form: store
                .bot_settings_signal()
                .get()
                .map(|target| untracked(|| bot_form(store, target))),
        })
    }

    /// Closes the bot editor.
    pub fn close_bot(_cx: &mut ModuleCx) {
        store().close_bot_settings();
    }

    /// Asks before deleting a bot.
    pub fn delete_bot(id: u32, _cx: &mut ModuleCx) {
        confirm_delete_bot(store(), u64::from(id));
    }

    /// Saves the bot editor, opening a new bot's chat.
    pub async fn save_bot(form: BotForm) -> SaveResult {
        let store = store();
        let id: Option<BotId> = form.id.map(u64::from);
        let saved = id.and_then(|id| store.bot(id));
        let launch = &form.launch;
        let granted = saved
            .as_ref()
            .is_some_and(|bot| bot.permission_mode == FULL_ACCESS);
        if !confirm_full_access(!granted && launch.permission == FULL_ACCESS).await {
            return CANCELLED;
        }
        let mut soul = form.soul.clone();
        let mut memory = form.memory.clone();
        if id.is_none() {
            if soul.trim().is_empty() {
                soul = default_bot_soul(&form.name, &form.summary);
            }
            if memory.trim().is_empty() {
                memory = default_bot_memory();
            }
        }
        let input = BotInput {
            name: form.name.clone(),
            summary: form.summary.clone(),
            avatar: form.avatar.clone(),
            workspace_path: launch.workspace.clone(),
            provider: launch.agent.clone(),
            model: chosen_model(store, launch, saved.as_ref().and_then(|b| b.model.as_ref())),
            effort: effort_of(launch),
            permission_mode: launch.permission.clone(),
            enabled: form.enabled,
            soul,
            memory,
        };
        match store.save_bot(id, &input).await {
            Ok(bot) => {
                if id.is_none() {
                    store.open_bot(bot).await;
                }
                store.close_bot_settings();
                result(Ok(()))
            }
            Err(error) => result(Err(error)),
        }
    }

    /// The initial values of the automation editor.
    pub fn automation_form(id: Option<u32>, _cx: &mut ModuleCx) -> AutomationForm {
        let store = store();
        let task = id.and_then(|id| {
            store
                .automations_signal()
                .with_untracked(|list| list.iter().find(|t| t.id == u64::from(id)).cloned())
        });
        let launch = task.as_ref().map_or_else(
            || new_launch(store, false),
            |task| {
                let (model, model_name) = model_key(store, &task.provider, task.model.as_ref());
                Launch {
                    workspace: task.workspace_path.clone(),
                    agent: task.provider.clone(),
                    model,
                    model_name,
                    effort: task.effort.clone().unwrap_or_default(),
                    permission: task.permission_mode.clone(),
                }
            },
        );
        AutomationForm {
            id: task.as_ref().map(|task| id32(task.id)),
            name: task.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
            prompt: task.as_ref().map(|a| a.prompt.clone()).unwrap_or_default(),
            enabled: task.as_ref().is_none_or(|a| a.enabled),
            launch,
            schedule: schedule_of(task.as_ref()),
            workspaces: workspaces(store),
        }
    }

    /// What a schedule means.
    pub fn preview_schedule(schedule: Schedule, _cx: &mut ModuleCx) -> SchedulePreview {
        preview(&schedule)
    }

    /// Saves the automation editor.
    pub async fn save_automation(form: AutomationForm) -> SaveResult {
        let store = store();
        let cron = match cron_of(&form.schedule) {
            Ok(cron) => cron,
            Err(error) => return result(Err(error)),
        };
        let id = form.id.map(u64::from);
        let saved = id.and_then(|id| {
            store
                .automations_signal()
                .with_untracked(|list| list.iter().find(|t| t.id == id).cloned())
        });
        let launch = &form.launch;
        let granted = saved
            .as_ref()
            .is_some_and(|task| task.permission_mode == FULL_ACCESS);
        if !confirm_full_access(!granted && launch.permission == FULL_ACCESS).await {
            return CANCELLED;
        }
        let input = AutomationInput {
            name: form.name.clone(),
            prompt: form.prompt.clone(),
            workspace_path: launch.workspace.clone(),
            provider: launch.agent.clone(),
            model: chosen_model(store, launch, saved.as_ref().and_then(|t| t.model.as_ref())),
            effort: effort_of(launch),
            permission_mode: launch.permission.clone(),
            cron,
            enabled: form.enabled,
        };
        result(match id {
            Some(id) => store.update_automation(id, input).await,
            None => store.create_automation(input).await.map(|_| ()),
        })
    }
}
