//! Environment overrides synced from desktop clients and applied to child
//! processes and provider binary lookups, without mutating `std::env`.

pub use peno_daemon_api::env_overrides::{clear, replace, snapshot, var, var_os};

#[cfg(test)]
static TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[cfg(test)]
pub(crate) async fn test_lock() -> tokio::sync::MutexGuard<'static, ()> {
    TEST_LOCK.lock().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn var_and_snapshot_only_return_genuine_overrides() {
        let _guard = test_lock().await;
        let unique = format!("PENO_ENV_OVERRIDE_TEST_{}", std::process::id());
        replace(std::collections::HashMap::from([
            (unique.clone(), "child-only".to_owned()),
            ("PATH".to_owned(), std::env::var("PATH").unwrap_or_default()),
        ]));
        assert_eq!(var(&unique).as_deref(), Some("child-only"));
        assert!(!snapshot().contains_key("PATH"));
        clear();
        assert!(var(&unique).is_none());
    }
}
