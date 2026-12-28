//! Private, same-directory atomic publication for daemon and desktop state.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use tempfile::{NamedTempFile, TempPath};

#[cfg(windows)]
mod windows;

/// Prepare an exclusive sibling; never truncate or follow a predictable .tmp.
pub(crate) fn stage(target: &Path, bytes: &[u8]) -> io::Result<TempPath> {
    let dir = target.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    #[cfg(not(windows))]
    let mut temp = NamedTempFile::new_in(dir)?;
    #[cfg(windows)]
    let mut temp: NamedTempFile = tempfile::Builder::new().make_in(dir, windows::create)?;
    protect(temp.as_file())?;
    temp.write_all(bytes)?;
    // Close the exclusive Windows handle before the same-volume rename.
    Ok(temp.into_temp_path())
}

pub fn write(target: &Path, bytes: &[u8]) -> io::Result<()> {
    stage(target, bytes)?.persist(target).map_err(|e| e.error)
}

/// Legacy migration must not overwrite a newer file created concurrently.
pub fn write_new(target: &Path, bytes: &[u8]) -> io::Result<()> {
    stage(target, bytes)?
        .persist_noclobber(target)
        .map_err(|e| e.error)
}

fn protect(file: &File) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))
    }
    #[cfg(windows)]
    {
        windows::protect(file)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = file;
        Ok(())
    }
}

/// Reprotect files from earlier versions without changing the permissions of
/// an arbitrary, possibly shared, NSH_PENO_DAEMON_DIR or any parent directory.
pub fn set_private(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    let file = windows::open_existing(path)?;
    #[cfg(not(windows))]
    let file = File::open(path)?;
    protect(&file)
}

#[cfg(windows)]
pub(crate) fn protect_existing_state(dir: &Path) -> io::Result<()> {
    // These names are owned by Peno. Do not rewrite ACLs recursively under a
    // user-specified directory, or follow a reparse point to another file.
    for name in [
        "state.json",
        "identity.json",
        "links.json",
        "links.json.bak",
        "endpoint.json",
        "automations.json",
        "bots.json",
        "mobile-settings.json",
        "state.json.corrupt",
        "identity.json.corrupt",
        "links.json.corrupt",
        "bots.json.corrupt",
    ] {
        match set_private(&dir.join(name)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            result => result?,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_atomic_replace_and_migration() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        write_new(&path, b"old").unwrap();
        let pending = stage(&path, b"replacement").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"old");
        assert_eq!(
            write_new(&path, b"legacy").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        pending.persist(&path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"replacement");
        write(&path, b"last").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"last");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
        #[cfg(windows)]
        windows::assert_private(&path);
    }

    #[cfg(windows)]
    #[test]
    fn windows_restricts_existing_secrets_and_backups() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("links.json.bak");
        fs::write(&path, b"existing").unwrap();
        protect_existing_state(dir.path()).unwrap();
        windows::assert_private(&path);
        assert_eq!(fs::read(path).unwrap(), b"existing");
    }

    #[test]
    fn failed_replace_preserves_destination_and_removes_staging_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("blocked");
        fs::create_dir(&path).unwrap();
        assert!(write(&path, b"secret").is_err());
        assert!(path.is_dir());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
