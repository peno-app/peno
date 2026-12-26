//! Desktop-local mobile sharing preferences: relay routes and device name.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const MOBILE_SETTINGS_FILE: &str = "mobile-settings.json";
pub const DEVICE_NAME_MAX_CHARS: usize = 64;
pub const ROUTE_NAME_MAX_CHARS: usize = 48;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayLine {
    pub id: String,
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RelaySelection {
    #[default]
    Official,
    Custom {
        id: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MobileSettingsFile {
    pub relay_lines: Vec<RelayLine>,
    pub selected_relay: RelaySelection,
    pub device_name: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteInputError {
    Name,
    Address,
    Duplicate,
}

pub fn mobile_settings_path(dir: &Path) -> PathBuf {
    dir.join(MOBILE_SETTINGS_FILE)
}

pub fn load_mobile_settings(dir: &Path) -> MobileSettingsFile {
    let Ok(text) = std::fs::read_to_string(mobile_settings_path(dir)) else {
        return MobileSettingsFile::default();
    };
    let mut file = serde_json::from_str::<MobileSettingsFile>(&text).unwrap_or_default();
    file.sanitize();
    file
}

pub fn save_mobile_settings(dir: &Path, file: &MobileSettingsFile) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let text = serde_json::to_string_pretty(file)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    let temp = dir.join("mobile-settings.json.tmp");
    std::fs::write(&temp, text)?;
    std::fs::rename(temp, mobile_settings_path(dir))
}

impl MobileSettingsFile {
    fn sanitize(&mut self) {
        let mut lines: Vec<RelayLine> = Vec::new();
        for line in self.relay_lines.drain(..) {
            let id = line.id.trim().to_owned();
            let name = line.name.trim().to_owned();
            if id.is_empty() || name.is_empty() || name.chars().count() > ROUTE_NAME_MAX_CHARS {
                continue;
            }
            let Ok(url) = peno_link::normalize_relay(&line.url) else {
                continue;
            };
            if lines.iter().any(|item| item.id == id || item.url == url) {
                continue;
            }
            lines.push(RelayLine { id, name, url });
        }
        self.relay_lines = lines;
        if let RelaySelection::Custom { id } = &self.selected_relay
            && !self.relay_lines.iter().any(|line| &line.id == id)
        {
            self.selected_relay = RelaySelection::Official;
        }
        if let Some(name) = self.device_name.take() {
            let trimmed: String = name.trim().chars().take(DEVICE_NAME_MAX_CHARS).collect();
            if !trimmed.is_empty() {
                self.device_name = Some(trimmed);
            }
        }
    }
}

pub fn validate_route_input(
    editing_id: Option<&str>,
    name: &str,
    address: &str,
    lines: &[RelayLine],
) -> Result<(String, String), RouteInputError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > ROUTE_NAME_MAX_CHARS {
        return Err(RouteInputError::Name);
    }
    let url = peno_link::normalize_relay(address).map_err(|_| RouteInputError::Address)?;
    if lines
        .iter()
        .any(|line| Some(line.id.as_str()) != editing_id && line.url == url)
    {
        return Err(RouteInputError::Duplicate);
    }
    Ok((name.to_owned(), url))
}

pub fn next_route_id(lines: &[RelayLine]) -> String {
    let next = lines
        .iter()
        .filter_map(|line| line.id.parse::<u64>().ok())
        .max()
        .unwrap_or(0)
        + 1;
    next.to_string()
}

pub fn normalize_device_name_text(raw: &str) -> Option<String> {
    let trimmed: String = raw.trim().chars().take(DEVICE_NAME_MAX_CHARS).collect();
    (!trimmed.is_empty()).then_some(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("peno-mobile-settings-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn settings_round_trip_and_sanitize() {
        let dir = temp_dir("round-trip");
        let mut lines = vec![
            RelayLine {
                id: "1".into(),
                name: "  Home  ".into(),
                url: " wss://relay.example.com ".into(),
            },
            RelayLine {
                id: "2".into(),
                name: "Invalid".into(),
                url: "http://localhost".into(),
            },
        ];
        let file = MobileSettingsFile {
            relay_lines: std::mem::take(&mut lines),
            selected_relay: RelaySelection::Custom { id: "1".into() },
            device_name: Some("  iMini  ".into()),
        };
        save_mobile_settings(&dir, &file).unwrap();
        let loaded = load_mobile_settings(&dir);
        assert_eq!(loaded.relay_lines.len(), 1);
        assert_eq!(loaded.relay_lines[0].name, "Home");
        assert_eq!(loaded.relay_lines[0].url, "wss://relay.example.com/v2/ws");
        assert_eq!(
            loaded.selected_relay,
            RelaySelection::Custom { id: "1".into() }
        );
        assert_eq!(loaded.device_name.as_deref(), Some("iMini"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_selected_line_falls_back_to_official() {
        let dir = temp_dir("fallback");
        let file = MobileSettingsFile {
            relay_lines: Vec::new(),
            selected_relay: RelaySelection::Custom { id: "9".into() },
            device_name: None,
        };
        save_mobile_settings(&dir, &file).unwrap();
        assert_eq!(
            load_mobile_settings(&dir).selected_relay,
            RelaySelection::Official
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn route_validation_normalizes_and_rejects_duplicates() {
        let lines = vec![RelayLine {
            id: "1".into(),
            name: "Home".into(),
            url: "wss://relay.example.com/v2/ws".into(),
        }];
        assert_eq!(
            validate_route_input(None, "Work", "wss://work.example.com", &lines).unwrap(),
            ("Work".to_owned(), "wss://work.example.com/v2/ws".to_owned())
        );
        assert_eq!(
            validate_route_input(None, " ", "wss://work.example.com", &lines),
            Err(RouteInputError::Name)
        );
        assert_eq!(
            validate_route_input(None, "Work", "http://localhost", &lines),
            Err(RouteInputError::Address)
        );
        assert_eq!(
            validate_route_input(None, "Dup", "wss://relay.example.com", &lines),
            Err(RouteInputError::Duplicate)
        );
        assert!(validate_route_input(Some("1"), "Dup", "wss://relay.example.com", &lines).is_ok());
    }
}
