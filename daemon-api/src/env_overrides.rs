//! Environment overrides synced from desktop clients and applied to child
//! processes and provider binary lookups, without mutating `std::env`.

use std::collections::HashMap;
use std::ffi::OsString;

use std::sync::{OnceLock, RwLock};

static OVERRIDES: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();

fn map() -> &'static RwLock<HashMap<String, String>> {
    OVERRIDES.get_or_init(|| RwLock::new(HashMap::new()))
}

fn select_overrides(
    vars: HashMap<String, String>,
    current: impl Fn(&str) -> Option<String>,
) -> HashMap<String, String> {
    vars.into_iter()
        .filter(|(key, value)| current(key).as_ref() != Some(value))
        .collect()
}

pub fn replace(vars: HashMap<String, String>) {
    let filtered = select_overrides(vars, |key| std::env::var(key).ok());
    if let Ok(mut guard) = map().write() {
        *guard = filtered;
    }
}

pub fn clear() {
    if let Ok(mut guard) = map().write() {
        guard.clear();
    }
}

pub fn snapshot() -> HashMap<String, String> {
    map().read().map(|guard| guard.clone()).unwrap_or_default()
}

pub fn var(key: &str) -> Option<String> {
    if let Ok(guard) = map().read()
        && let Some(value) = guard.get(key)
    {
        return Some(value.clone());
    }
    std::env::var(key).ok()
}

pub fn var_os(key: &str) -> Option<OsString> {
    if let Ok(guard) = map().read()
        && let Some(value) = guard.get(key)
    {
        return Some(OsString::from(value));
    }
    std::env::var_os(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_overrides_omits_values_already_matching_process_env() {
        let vars = HashMap::from([
            ("A".to_owned(), "same".to_owned()),
            ("B".to_owned(), "override".to_owned()),
            ("C".to_owned(), "new".to_owned()),
        ]);
        let filtered = select_overrides(vars, |key| match key {
            "A" => Some("same".to_owned()),
            "B" => Some("old".to_owned()),
            _ => None,
        });
        assert!(!filtered.contains_key("A"));
        assert_eq!(filtered.get("B").map(String::as_str), Some("override"));
        assert_eq!(filtered.get("C").map(String::as_str), Some("new"));
    }
}
