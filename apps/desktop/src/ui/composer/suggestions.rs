use super::*;

#[derive(Clone)]
pub(crate) enum Suggestion {
    Mention(String),
    Command {
        name: String,
        description: String,
        local: bool,
    },
    Skill {
        name: String,
        description: String,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SuggestionGroup {
    Local,
    Agent,
    Skill,
}

impl SuggestionGroup {
    pub(crate) fn key(self) -> &'static str {
        match self {
            SuggestionGroup::Local => "local",
            SuggestionGroup::Agent => "agent",
            SuggestionGroup::Skill => "skill",
        }
    }

    pub(crate) fn label(self) -> (&'static str, &'static str) {
        match self {
            SuggestionGroup::Local => ("Local", "本地"),
            SuggestionGroup::Agent => ("Agent", "智能体"),
            SuggestionGroup::Skill => ("Skills", "技能"),
        }
    }
}

pub(crate) const SUGGESTION_GROUP_HEIGHT: f32 = 20.0;

pub(crate) fn suggestion_group_heading(
    group: SuggestionGroup,
    prefix: &'static str,
) -> impl IntoElement {
    let (label_en, label_zh) = group.label();
    let label = tr(label_en, label_zh);
    view()
        .test_id(&format!("{prefix}-group-{}", group.key()))
        .h(px(SUGGESTION_GROUP_HEIGHT))
        .items_center()
        .px(px(8.0))
        .child(
            text(label)
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().muted_foreground),
        )
}

impl Suggestion {
    pub(crate) fn group(&self) -> Option<SuggestionGroup> {
        match self {
            Suggestion::Mention(_) => None,
            Suggestion::Command { local: true, .. } => Some(SuggestionGroup::Local),
            Suggestion::Command { local: false, .. } => Some(SuggestionGroup::Agent),
            Suggestion::Skill { .. } => Some(SuggestionGroup::Skill),
        }
    }

    pub(crate) fn name(&self) -> Option<&str> {
        match self {
            Suggestion::Mention(_) => None,
            Suggestion::Command { name, .. } | Suggestion::Skill { name, .. } => Some(name),
        }
    }

    pub(crate) fn replacement(&self, provider: ProviderKind) -> String {
        match self {
            Suggestion::Mention(path) => format!("{} ", draft_model::format_mention(path)),
            Suggestion::Command { name, .. } => format!("/{name} "),
            Suggestion::Skill { name, .. } => {
                format!("{} ", skills::skill_token(provider, name))
            }
        }
    }
}

pub(crate) const COMMAND_RESULT_LIMIT: usize = 12;
pub(crate) const SKILL_RESULT_LIMIT: usize = 30;

fn composer_catalog(store: Store, session: SessionModel) -> skills::Catalog {
    composer_catalog_impl(store, session, true)
}

pub(crate) fn composer_catalog_snapshot(store: Store, session: SessionModel) -> skills::Catalog {
    composer_catalog_impl(store, session, false)
}

fn composer_catalog_impl(
    store: Store,
    session: SessionModel,
    subscribe_skills: bool,
) -> skills::Catalog {
    let provider = session.meta.with_untracked(|meta| meta.provider);
    let reported = session
        .slash_commands
        .with_untracked(|commands| commands.clone());
    let scanned = store
        .active_workspace()
        .map(|workspace| {
            if subscribe_skills {
                store.agent_skills(workspace, provider)
            } else {
                store.agent_skills_snapshot(workspace, provider)
            }
        })
        .unwrap_or_default();
    skills::build_catalog(provider, &reported, &scanned)
}

pub(crate) fn command_suggestions(
    store: Store,
    session: SessionModel,
    query: &str,
    limit: usize,
) -> Vec<Suggestion> {
    let query = query.to_ascii_lowercase();
    let catalog = composer_catalog(store, session);
    let mut items = Vec::new();
    let mut names = Vec::new();
    for command in LOCAL_COMMANDS {
        if query.is_empty() || command.name.contains(&query) {
            names.push(command.name.to_owned());
            items.push(Suggestion::Command {
                name: command.name.to_owned(),
                description: command.description(),
                local: true,
            });
        }
    }
    for command in catalog.commands {
        if query.is_empty() || command.name.to_ascii_lowercase().contains(&query) {
            if names
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&command.name))
            {
                continue;
            }
            let description = if command.description.is_empty() {
                tr("Agent command", "智能体命令")
            } else {
                command.description
            };
            items.push(Suggestion::Command {
                name: command.name,
                description,
                local: false,
            });
        }
    }
    items.truncate(limit);
    items
}

pub(crate) fn skill_suggestions(
    store: Store,
    session: SessionModel,
    query: &str,
    search_description: bool,
    limit: usize,
) -> Vec<Suggestion> {
    let query = query.to_ascii_lowercase();
    let catalog = composer_catalog(store, session);
    let mut ranked: Vec<(u8, String, Suggestion)> = catalog
        .skills
        .into_iter()
        .filter_map(|skill| {
            let lower_name = skill.name.to_ascii_lowercase();
            let rank = if query.is_empty() {
                0
            } else if lower_name == query {
                1
            } else if lower_name.starts_with(&query) {
                2
            } else if lower_name.contains(&query) {
                3
            } else if search_description && skill.description.to_ascii_lowercase().contains(&query)
            {
                4
            } else {
                return None;
            };
            let description = if skill.description.is_empty() {
                tr("Skill", "技能")
            } else {
                skill.description
            };
            Some((
                rank,
                lower_name,
                Suggestion::Skill {
                    name: skill.name,
                    description,
                },
            ))
        })
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    ranked
        .into_iter()
        .take(limit)
        .map(|(_, _, item)| item)
        .collect()
}

pub(crate) fn suggestion_items(
    store: Store,
    session: SessionModel,
    trigger: &Trigger,
) -> Vec<Suggestion> {
    match trigger.kind {
        TriggerKind::Mention => {
            let Some(workspace) = store.active_workspace() else {
                return Vec::new();
            };
            store
                .search_workspace_files(workspace, &trigger.query)
                .into_iter()
                .map(Suggestion::Mention)
                .collect()
        }
        TriggerKind::Slash => {
            let mut items =
                command_suggestions(store, session, &trigger.query, COMMAND_RESULT_LIMIT);
            items.extend(skill_suggestions(
                store,
                session,
                &trigger.query,
                true,
                SKILL_RESULT_LIMIT,
            ));
            items
        }
        TriggerKind::Skill => {
            let provider = session.meta.with(|meta| meta.provider);
            if provider != ProviderKind::Codex {
                return Vec::new();
            }
            skill_suggestions(store, session, &trigger.query, false, SKILL_RESULT_LIMIT)
        }
    }
}

fn picked_skill_token(
    item: &Suggestion,
    provider: ProviderKind,
    text: &str,
    trigger: &Trigger,
) -> Option<String> {
    match item {
        Suggestion::Skill { name, .. }
            if text[..trigger.start_byte.min(text.len())].trim().is_empty() =>
        {
            Some(skills::skill_token(provider, name))
        }
        _ => None,
    }
}

fn apply_suggestion(
    draft_sig: Signal<ComposerDraft>,
    trigger: &Trigger,
    replacement: &str,
    picked_skill: Option<&str>,
    input_ref: ElementRef,
) {
    let draft = draft_sig.get();
    let (text, caret) = draft_model::apply_trigger(&draft.text, trigger, replacement);
    draft_sig.update(|draft| {
        let previous = draft.picked_skill.clone();
        draft.text = text;
        draft.caret = caret;
        let leading = draft_model::leading_token(&draft.text).to_owned();
        draft.picked_skill = match picked_skill {
            Some(token) => Some(token.to_owned()),
            None => previous.filter(|token| token == &leading),
        };
    });
    input_ref.set_selection(caret, caret);
    input_ref.focus();
}

pub(crate) fn apply_selected_suggestion(
    draft_sig: Signal<ComposerDraft>,
    provider: ProviderKind,
    selected: &Suggestion,
    trigger: &Trigger,
    input_ref: ElementRef,
) {
    let draft = draft_sig.get();
    let replacement = selected.replacement(provider);
    let picked = picked_skill_token(selected, provider, &draft.text, trigger);
    apply_suggestion(
        draft_sig,
        trigger,
        &replacement,
        picked.as_deref(),
        input_ref,
    );
}

pub(crate) fn apply_add_suggestion(
    draft_sig: Signal<ComposerDraft>,
    provider: ProviderKind,
    selected: &Suggestion,
    input_ref: ElementRef,
) {
    if matches!(selected, Suggestion::Mention(_)) {
        return;
    }
    let draft = draft_sig.get();
    let replacement = selected.replacement(provider);
    let (text, caret) = draft_model::apply_leading_command(&draft.text, &replacement);
    let picked = match selected {
        Suggestion::Skill { name, .. } => Some(skills::skill_token(provider, name)),
        _ => None,
    };
    draft_sig.update(|draft| {
        draft.text = text;
        draft.caret = caret;
        draft.picked_skill = picked;
    });
    input_ref.set_selection(caret, caret);
    input_ref.focus();
}
