//! Agent skill discovery: provider skill folders, `SKILL.md` frontmatter,
//! invocation tokens and merging with provider-reported catalogs.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::agent::events::{SlashCommand, SlashCommandKind};
use crate::agent::provider::ProviderKind;
use serde::{Deserialize, Serialize};

const MAX_SKILLS: usize = 200;
const MAX_DESCRIPTION_CHARS: usize = 240;
const MAX_NAME_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillOrigin {
    Home,
    Workspace,
    Session,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSkill {
    pub name: String,
    pub description: String,
    pub origin: SkillOrigin,
}

/// Provider-reported and disk-scanned entries merged into one picker catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    pub commands: Vec<SlashCommand>,
    pub skills: Vec<AgentSkill>,
}

/// How the provider invokes a skill in prompt text.
pub fn skill_token(provider: ProviderKind, name: &str) -> String {
    match provider {
        ProviderKind::Codex | ProviderKind::Fx => format!("${name}"),
        ProviderKind::Pi if !name.starts_with("skill:") => format!("/skill:{name}"),
        _ => format!("/{name}"),
    }
}

/// Providers that report skills as ordinary slash commands and invoke them
/// with a leading `/`; a same-name scanned skill replaces the reported row.
fn mixes_skills_into_commands(provider: ProviderKind) -> bool {
    matches!(
        provider,
        ProviderKind::Qoder
            | ProviderKind::CodeBuddy
            | ProviderKind::Antigravity
            | ProviderKind::CommandCode
            | ProviderKind::OpenCode
            | ProviderKind::Dsh
    )
}

pub fn build_catalog(
    provider: ProviderKind,
    reported: &[SlashCommand],
    scanned: &[AgentSkill],
) -> Catalog {
    let mut skills: BTreeMap<String, AgentSkill> = BTreeMap::new();
    for skill in scanned {
        skills.insert(skill.name.to_ascii_lowercase(), skill.clone());
    }
    let mixed = mixes_skills_into_commands(provider);
    let mut commands = Vec::new();
    let mut seen_commands = HashSet::new();
    for entry in reported {
        let name = entry.name.trim();
        if name.is_empty() {
            continue;
        }
        let key = name.to_ascii_lowercase();
        if entry.kind == SlashCommandKind::Skill || (mixed && skills.contains_key(&key)) {
            match skills.get_mut(&key) {
                Some(skill) => {
                    if skill.description.is_empty() && !entry.description.trim().is_empty() {
                        skill.description = sanitize_description(&entry.description);
                    }
                }
                None => {
                    skills.insert(
                        key,
                        AgentSkill {
                            name: name.to_owned(),
                            description: sanitize_description(&entry.description),
                            origin: SkillOrigin::Session,
                        },
                    );
                }
            }
            continue;
        }
        if seen_commands.insert(key) {
            commands.push(SlashCommand {
                name: name.to_owned(),
                description: entry.description.trim().to_owned(),
                kind: SlashCommandKind::Command,
            });
        }
    }
    Catalog {
        commands,
        skills: skills.into_values().collect(),
    }
}

/// Skills visible to `provider` in `workspace` (home roots plus project roots).
pub fn discover_skills(workspace: &Path, provider: ProviderKind) -> Vec<AgentSkill> {
    let home = home_dir();
    discover_skills_in(workspace, home.as_deref(), provider)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("NSH_PENO_HOME")
        .or_else(|| std::env::var_os("HOME"))
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn skill_roots(
    workspace: &Path,
    home: Option<&Path>,
    provider: ProviderKind,
) -> Vec<(PathBuf, SkillOrigin)> {
    let mut roots = Vec::new();
    let shared_home = || home.map(|home| (home.join(".agents/skills"), SkillOrigin::Home));
    if let Some(home) = home {
        match provider {
            ProviderKind::Claude => {
                roots.push((home.join(".claude/skills"), SkillOrigin::Home));
            }
            ProviderKind::Codex => {
                roots.push((home.join(".codex/skills"), SkillOrigin::Home));
                roots.extend(shared_home());
            }
            ProviderKind::Pi => {
                roots.push((home.join(".pi/agent/skills"), SkillOrigin::Home));
                roots.extend(shared_home());
            }
            ProviderKind::Qoder => {
                roots.push((home.join(".qoder/skills"), SkillOrigin::Home));
                roots.extend(shared_home());
            }
            ProviderKind::CodeBuddy => {
                roots.push((home.join(".codebuddy/skills"), SkillOrigin::Home));
                roots.extend(shared_home());
            }
            ProviderKind::Antigravity => {
                roots.push((home.join(".gemini/config/skills"), SkillOrigin::Home));
                roots.push((
                    home.join(".gemini/antigravity-cli/skills"),
                    SkillOrigin::Home,
                ));
                roots.extend(shared_home());
            }
            ProviderKind::CommandCode => {
                roots.push((home.join(".commandcode/skills"), SkillOrigin::Home));
                roots.extend(shared_home());
            }
            ProviderKind::OpenCode => {
                roots.push((home.join(".config/opencode/skills"), SkillOrigin::Home));
                roots.push((home.join(".claude/skills"), SkillOrigin::Home));
                roots.extend(shared_home());
            }
            ProviderKind::Dsh => {
                roots.push((home.join(".dsh/skills"), SkillOrigin::Home));
                roots.extend(shared_home());
            }
            ProviderKind::Fx => {
                roots.push((home.join(".fx/skills"), SkillOrigin::Home));
                roots.push((home.join(".config/opencode/skills"), SkillOrigin::Home));
                roots.push((home.join(".codex/skills"), SkillOrigin::Home));
                roots.push((home.join(".claude/skills"), SkillOrigin::Home));
                roots.extend(shared_home());
                roots.push((home.join(".claw/skills"), SkillOrigin::Home));
            }
        }
    }
    let shared_workspace = (workspace.join(".agents/skills"), SkillOrigin::Workspace);
    match provider {
        ProviderKind::Claude => {
            roots.push((workspace.join(".claude/skills"), SkillOrigin::Workspace));
        }
        ProviderKind::Codex => {
            roots.push((workspace.join(".codex/skills"), SkillOrigin::Workspace));
            roots.push(shared_workspace);
        }
        ProviderKind::Pi => {
            roots.push(shared_workspace);
        }
        ProviderKind::Qoder => {
            roots.push((workspace.join(".qoder/skills"), SkillOrigin::Workspace));
            roots.push(shared_workspace);
        }
        ProviderKind::CodeBuddy => {
            roots.push((workspace.join(".codebuddy/skills"), SkillOrigin::Workspace));
            roots.push(shared_workspace);
        }
        ProviderKind::Antigravity => {
            roots.push(shared_workspace);
        }
        ProviderKind::CommandCode => {
            roots.push((
                workspace.join(".commandcode/skills"),
                SkillOrigin::Workspace,
            ));
            roots.push(shared_workspace);
        }
        ProviderKind::OpenCode => {
            roots.push((workspace.join(".opencode/skills"), SkillOrigin::Workspace));
            roots.push((workspace.join(".claude/skills"), SkillOrigin::Workspace));
            roots.push(shared_workspace);
        }
        ProviderKind::Dsh => {
            roots.push((workspace.join(".dsh/skills"), SkillOrigin::Workspace));
            roots.push(shared_workspace);
        }
        ProviderKind::Fx => {
            roots.push((workspace.join(".fx/skills"), SkillOrigin::Workspace));
            roots.push((workspace.join("skills"), SkillOrigin::Workspace));
            roots.push((workspace.join(".opencode/skills"), SkillOrigin::Workspace));
            roots.push((workspace.join(".codex/skills"), SkillOrigin::Workspace));
            roots.push((workspace.join(".claude/skills"), SkillOrigin::Workspace));
            roots.push(shared_workspace);
            roots.push((workspace.join(".claw/skills"), SkillOrigin::Workspace));
        }
    }
    roots
}

pub fn discover_skills_in(
    workspace: &Path,
    home: Option<&Path>,
    provider: ProviderKind,
) -> Vec<AgentSkill> {
    let mut skills: BTreeMap<String, AgentSkill> = BTreeMap::new();
    let mut seen_paths = HashSet::new();
    for (root, origin) in skill_roots(workspace, home, provider) {
        collect_root(&root, origin, &mut skills, &mut seen_paths);
    }
    skills.into_values().collect()
}

fn collect_root(
    root: &Path,
    origin: SkillOrigin,
    out: &mut BTreeMap<String, AgentSkill>,
    seen_paths: &mut HashSet<PathBuf>,
) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        if out.len() >= MAX_SKILLS {
            break;
        }
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let skill_file = dir.join("SKILL.md");
        if !skill_file.is_file() {
            continue;
        }
        let canonical = fs::canonicalize(&skill_file).unwrap_or_else(|_| skill_file.clone());
        if !seen_paths.insert(canonical) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&skill_file) else {
            continue;
        };
        let (front_name, front_description) = parse_skill_frontmatter(&text);
        let directory_name = dir.file_name().and_then(|name| name.to_str()).unwrap_or("");
        let name = match front_name.filter(|name| token_safe(name)) {
            Some(name) => name,
            None if token_safe(directory_name) => directory_name.to_owned(),
            None => continue,
        };
        let description = front_description
            .map(|text| sanitize_description(&text))
            .unwrap_or_default();
        out.insert(
            name.to_ascii_lowercase(),
            AgentSkill {
                name,
                description,
                origin,
            },
        );
    }
}

pub(super) fn token_safe(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= MAX_NAME_CHARS
        && !name
            .chars()
            .any(|ch| ch.is_whitespace() || ch == '/' || ch == '\\' || ch.is_control())
}

fn sanitize_description(text: &str) -> String {
    let collapsed = text
        .chars()
        .filter(|ch| !ch.is_control() || matches!(ch, ' ' | '\n' | '\t' | '\r'))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    collapsed.chars().take(MAX_DESCRIPTION_CHARS).collect()
}

/// Parse `name` and `description` from `SKILL.md` YAML frontmatter.
pub fn parse_skill_frontmatter(text: &str) -> (Option<String>, Option<String>) {
    let text = text.trim_start_matches('\u{feff}');
    let mut lines = text.lines().peekable();
    let Some(first) = lines.next() else {
        return (None, None);
    };
    if first.trim() != "---" {
        return (None, None);
    }
    let mut name = None;
    let mut description = None;
    while let Some(line) = lines.next() {
        if line.trim() == "---" {
            break;
        }
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        match key.trim() {
            "name" => name = yaml_value(value, &mut lines),
            "description" => description = yaml_value(value, &mut lines),
            _ => {}
        }
    }
    (name, description)
}

fn yaml_value<'a>(
    value: &str,
    lines: &mut std::iter::Peekable<std::str::Lines<'a>>,
) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.starts_with('>') || trimmed.starts_with('|') {
        let folded = trimmed.starts_with('>');
        let mut parts: Vec<String> = Vec::new();
        while let Some(next) = lines.peek().copied() {
            if next.trim().is_empty() {
                lines.next();
                parts.push(String::new());
                continue;
            }
            if !next.starts_with(' ') && !next.starts_with('\t') {
                break;
            }
            let line = lines.next().unwrap_or_default();
            parts.push(line.trim().to_owned());
        }
        while parts.last().is_some_and(String::is_empty) {
            parts.pop();
        }
        let joined = if folded {
            parts.join(" ")
        } else {
            parts.join("\n")
        };
        let trimmed = joined.trim().to_owned();
        return (!trimmed.is_empty()).then_some(trimmed);
    }
    let scalar = unquote(trimmed)?.trim().to_owned();
    (!scalar.is_empty()).then_some(scalar)
}

fn unquote(value: &str) -> Option<String> {
    if value.is_empty() {
        return None;
    }
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        return Some(
            value[1..value.len() - 1]
                .replace("\\\"", "\"")
                .replace("\\\\", "\\"),
        );
    }
    if value.len() >= 2 && value.starts_with('\'') && value.ends_with('\'') {
        return Some(value[1..value.len() - 1].replace("''", "'"));
    }
    Some(value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "nsh-peno-skills-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_skill(root: &Path, dir: &str, content: &str) {
        let path = root.join(dir).join("SKILL.md");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    #[test]
    fn parses_frontmatter_scalars_quotes_and_blocks() {
        let (name, description) = parse_skill_frontmatter(
            "---\nname: demo\ndescription: \"Say hello: world\"\n---\n# Body\n",
        );
        assert_eq!(name.as_deref(), Some("demo"));
        assert_eq!(description.as_deref(), Some("Say hello: world"));

        let (name, description) = parse_skill_frontmatter(
            "---\nname: 'quoted'\ndescription: >\n  first line\n  second line\n---\n",
        );
        assert_eq!(name.as_deref(), Some("quoted"));
        assert_eq!(description.as_deref(), Some("first line second line"));

        assert_eq!(
            parse_skill_frontmatter("# no frontmatter\nname: nope"),
            (None, None)
        );
    }

    #[test]
    fn discovers_provider_roots_and_prefers_workspace_duplicates() {
        let base = temp_dir("roots");
        let home = base.join("home");
        let workspace = base.join("project");
        fs::create_dir_all(&workspace).unwrap();
        write_skill(
            &home.join(".claude/skills"),
            "deploy",
            "---\nname: deploy\ndescription: Home deploy\n---\n",
        );
        write_skill(
            &workspace.join(".claude/skills"),
            "deploy",
            "---\nname: deploy\ndescription: Workspace deploy\n---\n",
        );
        write_skill(
            &workspace.join(".claude/skills"),
            "local",
            "---\nname: local\ndescription: Local skill\n---\n",
        );
        write_skill(
            &workspace.join(".agents/skills"),
            "shared",
            "---\nname: shared\ndescription: Shared skill\n---\n",
        );

        let claude = discover_skills_in(&workspace, Some(&home), ProviderKind::Claude);
        let names: Vec<&str> = claude.iter().map(|skill| skill.name.as_str()).collect();
        assert_eq!(names, vec!["deploy", "local"]);
        assert_eq!(claude[0].description, "Workspace deploy");
        assert_eq!(claude[0].origin, SkillOrigin::Workspace);

        let codex = discover_skills_in(&workspace, Some(&home), ProviderKind::Codex);
        let names: Vec<&str> = codex.iter().map(|skill| skill.name.as_str()).collect();
        assert_eq!(names, vec!["shared"]);

        let pi = discover_skills_in(&workspace, Some(&home), ProviderKind::Pi);
        let names: Vec<&str> = pi.iter().map(|skill| skill.name.as_str()).collect();
        assert_eq!(names, vec!["shared"]);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn formats_provider_tokens() {
        assert_eq!(skill_token(ProviderKind::Claude, "review"), "/review");
        assert_eq!(skill_token(ProviderKind::Codex, "review"), "$review");
        assert_eq!(skill_token(ProviderKind::Pi, "review"), "/skill:review");
        assert_eq!(skill_token(ProviderKind::Qoder, "review"), "/review");
        assert_eq!(skill_token(ProviderKind::CommandCode, "review"), "/review");
        assert_eq!(skill_token(ProviderKind::OpenCode, "review"), "/review");
        assert_eq!(skill_token(ProviderKind::Fx, "review"), "$review");
    }

    #[test]
    fn merges_reported_and_scanned_skills() {
        let scanned = vec![
            AgentSkill {
                name: "deploy".to_owned(),
                description: String::new(),
                origin: SkillOrigin::Workspace,
            },
            AgentSkill {
                name: "shared".to_owned(),
                description: "Shared".to_owned(),
                origin: SkillOrigin::Home,
            },
        ];
        let reported = vec![
            SlashCommand {
                name: "deploy".to_owned(),
                description: "Deploy the app".to_owned(),
                kind: SlashCommandKind::Skill,
            },
            SlashCommand {
                name: "review".to_owned(),
                description: "Review changes".to_owned(),
                kind: SlashCommandKind::Command,
            },
        ];
        let claude = build_catalog(ProviderKind::Claude, &reported, &scanned);
        assert_eq!(
            claude.commands,
            vec![SlashCommand {
                name: "review".to_owned(),
                description: "Review changes".to_owned(),
                kind: SlashCommandKind::Command,
            }]
        );
        let deploy = claude
            .skills
            .iter()
            .find(|skill| skill.name == "deploy")
            .unwrap();
        assert_eq!(deploy.description, "Deploy the app");
        assert_eq!(deploy.origin, SkillOrigin::Workspace);

        let reported_as_command = vec![SlashCommand {
            name: "deploy".to_owned(),
            description: "Deploy command".to_owned(),
            kind: SlashCommandKind::Command,
        }];
        let mixed = build_catalog(ProviderKind::Antigravity, &reported_as_command, &scanned);
        assert!(mixed.commands.is_empty());
        let deploy = mixed
            .skills
            .iter()
            .find(|skill| skill.name == "deploy")
            .unwrap();
        assert_eq!(deploy.description, "Deploy command");

        let mixed = build_catalog(ProviderKind::CommandCode, &reported_as_command, &scanned);
        assert!(mixed.commands.is_empty());
        assert!(
            mixed
                .skills
                .iter()
                .any(|skill| skill.name == "deploy" && skill.description == "Deploy command")
        );

        let mixed = build_catalog(ProviderKind::OpenCode, &reported_as_command, &scanned);
        assert!(mixed.commands.is_empty());
        assert!(
            mixed
                .skills
                .iter()
                .any(|skill| skill.name == "deploy" && skill.description == "Deploy command")
        );

        // Non-mixed providers keep a same-name reported command beside the skill.
        let separate = build_catalog(ProviderKind::Claude, &reported_as_command, &scanned);
        assert_eq!(separate.commands.len(), 1);
    }

    #[test]
    fn discovers_opencode_roots_and_shared_agents_skills() {
        let base = temp_dir("opencode");
        let home = base.join("home");
        let workspace = base.join("project");
        fs::create_dir_all(&workspace).unwrap();
        write_skill(
            &home.join(".config/opencode/skills"),
            "home-skill",
            "---\nname: home-skill\ndescription: Home\n---\n",
        );
        write_skill(
            &workspace.join(".opencode/skills"),
            "project-skill",
            "---\nname: project-skill\ndescription: Project\n---\n",
        );
        write_skill(
            &workspace.join(".agents/skills"),
            "shared-skill",
            "---\nname: shared-skill\ndescription: Shared\n---\n",
        );
        let names: Vec<String> =
            discover_skills_in(&workspace, Some(&home), ProviderKind::OpenCode)
                .into_iter()
                .map(|skill| skill.name)
                .collect();
        assert_eq!(names, vec!["home-skill", "project-skill", "shared-skill"]);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn discovers_fx_roots_and_plain_skills_directory() {
        let base = temp_dir("fx");
        let home = base.join("home");
        let workspace = base.join("project");
        fs::create_dir_all(&workspace).unwrap();
        write_skill(
            &home.join(".fx/skills"),
            "fx-home",
            "---\nname: fx-home\ndescription: Home\n---\n",
        );
        write_skill(
            &home.join(".claude/skills"),
            "claude-home",
            "---\nname: claude-home\ndescription: Claude\n---\n",
        );
        write_skill(
            &workspace.join(".fx/skills"),
            "fx-project",
            "---\nname: fx-project\ndescription: Project\n---\n",
        );
        write_skill(
            &workspace.join("skills"),
            "plain-project",
            "---\nname: plain-project\ndescription: Plain\n---\n",
        );
        write_skill(
            &workspace.join(".agents/skills"),
            "shared-skill",
            "---\nname: shared-skill\ndescription: Shared\n---\n",
        );
        let names: Vec<String> = discover_skills_in(&workspace, Some(&home), ProviderKind::Fx)
            .into_iter()
            .map(|skill| skill.name)
            .collect();
        assert_eq!(
            names,
            vec![
                "claude-home",
                "fx-home",
                "fx-project",
                "plain-project",
                "shared-skill"
            ]
        );
        let _ = fs::remove_dir_all(&base);
    }
}
