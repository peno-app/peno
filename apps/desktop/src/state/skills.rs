//! Agent skill catalog types and helpers, backed by the daemon's `agent_skills` RPC.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::agent::provider::ProviderKind;

pub use peno_daemon_api::state::skills::{
    AgentSkill, Catalog, SkillOrigin, build_catalog, skill_token,
};

pub fn parse_agent_skills_value(value: Value) -> Result<Vec<AgentSkill>, String> {
    serde_json::from_value(value).map_err(|error| error.to_string())
}

#[derive(Default)]
pub struct SkillCache {
    entries: HashMap<(PathBuf, ProviderKind), (Instant, Vec<AgentSkill>)>,
    inflight: HashSet<(PathBuf, ProviderKind)>,
}

impl SkillCache {
    pub fn cached(&self, workspace: &Path, kind: ProviderKind) -> Option<Vec<AgentSkill>> {
        self.entries
            .get(&(workspace.to_path_buf(), kind))
            .map(|(_, skills)| skills.clone())
    }

    pub fn fresh(
        &self,
        workspace: &Path,
        kind: ProviderKind,
        ttl: Duration,
    ) -> Option<Vec<AgentSkill>> {
        self.entries
            .get(&(workspace.to_path_buf(), kind))
            .filter(|(fetched_at, _)| fetched_at.elapsed() < ttl)
            .map(|(_, skills)| skills.clone())
    }

    pub fn begin_fetch(&mut self, workspace: &Path, kind: ProviderKind) -> bool {
        self.inflight.insert((workspace.to_path_buf(), kind))
    }

    pub fn finish_fetch(&mut self, workspace: &Path, kind: ProviderKind, skills: Vec<AgentSkill>) {
        let key = (workspace.to_path_buf(), kind);
        self.inflight.remove(&key);
        self.entries.insert(key, (Instant::now(), skills));
    }

    pub fn fail_fetch(&mut self, workspace: &Path, kind: ProviderKind) {
        self.inflight.remove(&(workspace.to_path_buf(), kind));
    }

    pub fn invalidate(&mut self, workspace: &Path, kind: ProviderKind) {
        self.entries.remove(&(workspace.to_path_buf(), kind));
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[cfg(test)]
mod daemon_skill_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn agent_skills_rpc_payload_maps_to_desktop_skills() {
        let daemon_skills = vec![
            peno_daemon_api::state::skills::AgentSkill {
                name: "deploy".to_owned(),
                description: "Deploy project".to_owned(),
                origin: peno_daemon_api::state::skills::SkillOrigin::Workspace,
            },
            peno_daemon_api::state::skills::AgentSkill {
                name: "review".to_owned(),
                description: String::new(),
                origin: peno_daemon_api::state::skills::SkillOrigin::Home,
            },
        ];
        let value = serde_json::to_value(&daemon_skills).unwrap();
        let mapped = parse_agent_skills_value(value).expect("daemon skill list deserializes");
        assert_eq!(mapped.len(), 2);
        assert_eq!(mapped[0].name, "deploy");
        assert_eq!(mapped[0].origin, SkillOrigin::Workspace);
        assert_eq!(mapped[1].name, "review");
        assert_eq!(mapped[1].origin, SkillOrigin::Home);
        assert!(parse_agent_skills_value(json!({"bad": true})).is_err());
    }

    #[test]
    fn skill_cache_dedups_inflight_requests_and_invalidates() {
        let mut cache = SkillCache::default();
        let key = (PathBuf::from("/tmp/ws"), ProviderKind::Claude);
        assert!(cache.begin_fetch(&key.0, key.1));
        assert!(
            !cache.begin_fetch(&key.0, key.1),
            "inflight fetch is deduped"
        );
        assert_eq!(cache.cached(&key.0, key.1), None);

        let skills = vec![AgentSkill {
            name: "one".into(),
            description: String::new(),
            origin: SkillOrigin::Workspace,
        }];
        cache.finish_fetch(&key.0, key.1, skills.clone());
        assert_eq!(
            cache.fresh(&key.0, key.1, Duration::from_secs(60)),
            Some(skills.clone())
        );
        assert_eq!(cache.fresh(&key.0, key.1, Duration::ZERO), None);
        assert_eq!(cache.cached(&key.0, key.1), Some(skills));
        assert!(cache.begin_fetch(&key.0, key.1));

        cache.invalidate(&key.0, key.1);
        assert_eq!(cache.cached(&key.0, key.1), None);
        cache.finish_fetch(&key.0, key.1, Vec::new());
        cache.clear();
        assert_eq!(cache.cached(&key.0, key.1), None);
    }
}
