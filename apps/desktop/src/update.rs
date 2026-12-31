//! Self-update for packaged desktop builds through the NSH updater format.
//!
//! `nsh package` ships `nsh-updater.json` inside the app bundle. Only a
//! packaged app has it; development runs and tests stay unsupported.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use nsh_updater::install::Installation;
use nsh_updater::{Config, Download};

const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_SIGNATURE_BYTES: u64 = 1024;
const MAX_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;

/// The installed version and build: what the updater reports, else what this
/// binary was built from.
pub fn app_version(current: Option<String>) -> (Option<String>, Option<u64>) {
    let manifest =
        serde_json::from_str::<serde_json::Value>(include_str!("../nsh.json")).unwrap_or_default();
    let version = current.or_else(|| manifest["version"].as_str().map(str::to_owned));
    let build = nsh_core::element::app_info()
        .and_then(|info| info.build)
        .or_else(|| manifest["build"].as_u64());
    (version, build)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: Option<String>,
    pub url: String,
    pub sha256: Option<String>,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateProgress {
    Download { received: u64, total: Option<u64> },
    Installing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdatePhase {
    Unsupported,
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading { received: u64, total: Option<u64> },
    Installing,
    Restarting,
    Failed(String),
}

impl UpdatePhase {
    pub fn is_busy(&self) -> bool {
        matches!(
            self,
            UpdatePhase::Checking
                | UpdatePhase::Downloading { .. }
                | UpdatePhase::Installing
                | UpdatePhase::Restarting
        )
    }
}

/// Why the running app can or cannot install an update in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallAccess {
    Writable,
    /// macOS Gatekeeper is running a quarantined app from a randomized
    /// read-only copy (App Translocation) instead of its real location.
    Translocated {
        app: PathBuf,
    },
    /// The directory holding the app cannot be written by this user.
    ReadOnly {
        app: PathBuf,
        directory: PathBuf,
    },
}

impl InstallAccess {
    pub fn is_writable(&self) -> bool {
        matches!(self, Self::Writable)
    }
}

#[derive(Debug, Clone)]
pub struct UpdateTarget {
    config: Config,
    installation: Installation,
    app: PathBuf,
}

impl UpdateTarget {
    pub fn discover() -> Option<Self> {
        let executable = std::env::current_exe().ok()?;
        let app = app_root_for(&executable)?;
        let config_path = packaged_config_path_for(&executable)?;
        let config_bytes = std::fs::read(config_path).ok()?;
        let config = Config::parse(&config_bytes).ok()?;
        let installation = Installation::current(&config.id, &config_bytes)?;
        Some(Self {
            config,
            installation,
            app,
        })
    }

    pub fn version(&self) -> &str {
        &self.config.version
    }

    pub fn can_install(&self) -> bool {
        self.access().is_writable()
    }

    /// Where the running app lives and whether the updater may replace it.
    pub fn access(&self) -> InstallAccess {
        #[cfg(target_os = "macos")]
        if is_translocated(&self.app) {
            return InstallAccess::Translocated {
                app: self.app.clone(),
            };
        }
        if self.installation.can_install() {
            InstallAccess::Writable
        } else {
            InstallAccess::ReadOnly {
                app: self.app.clone(),
                directory: self.app.parent().unwrap_or(self.app.as_path()).to_owned(),
            }
        }
    }

    /// The release download page for updates that cannot install in place.
    pub fn download_url(&self) -> Option<String> {
        self.config
            .github
            .as_deref()
            .map(|repo| format!("https://github.com/{repo}/releases/latest"))
    }

    pub fn check(&self) -> Result<Option<UpdateInfo>, String> {
        let agent = http_agent();
        let manifest = fetch_bytes(&agent, &self.config.manifest_url(), MAX_MANIFEST_BYTES)?;
        let signature = match self.config.signature_url() {
            Some(url) => Some(fetch_bytes(&agent, &url, MAX_SIGNATURE_BYTES)?),
            None => None,
        };
        check_manifest(
            &self.config,
            &manifest,
            signature.as_deref(),
            &nsh_updater::platform(),
        )
    }

    pub fn install(
        &self,
        info: &UpdateInfo,
        mut on_progress: impl FnMut(UpdateProgress),
    ) -> Result<(), String> {
        let Some(sha256) = info.sha256.as_deref() else {
            return Err("this release has no downloadable archive".to_owned());
        };
        match self.access() {
            InstallAccess::Writable => {}
            InstallAccess::Translocated { app } => {
                return Err(format!(
                    "the app is running from a temporary read-only copy ({})",
                    app.display()
                ));
            }
            InstallAccess::ReadOnly { directory, .. } => {
                return Err(format!(
                    "the app's location is not writable ({})",
                    directory.display()
                ));
            }
        }
        let agent = http_agent();
        let archive =
            download_verified(&agent, &info.url, sha256, info.size, |received, total| {
                on_progress(UpdateProgress::Download { received, total })
            })?;
        on_progress(UpdateProgress::Installing);
        self.installation.remove_leftovers();
        self.installation
            .install(archive.path())
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

pub(crate) fn check_manifest(
    config: &Config,
    manifest: &[u8],
    signature: Option<&[u8]>,
    platform: &str,
) -> Result<Option<UpdateInfo>, String> {
    let available = config
        .check(manifest, signature, platform)
        .map_err(|error| error.to_string())?;
    Ok(available.map(|available| UpdateInfo {
        version: available.version,
        notes: available.notes,
        url: available.url,
        sha256: available.sha256,
        size: available.size,
    }))
}

#[cfg(target_os = "macos")]
fn is_translocated(app: &Path) -> bool {
    app.components()
        .any(|component| component.as_os_str() == "AppTranslocation")
}

/// The directory or `.app` bundle the updater replaces, matching
/// `nsh_updater::install::Installation::current`.
fn app_root_for(executable: &Path) -> Option<PathBuf> {
    let parent = executable.parent()?;
    #[cfg(target_os = "macos")]
    {
        let contents = parent.parent()?;
        let root = contents.parent()?;
        if contents.file_name()? != "Contents" || root.extension()? != "app" {
            return None;
        }
        Some(root.to_owned())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Some(parent.to_owned())
    }
}

fn packaged_config_path_for(executable: &Path) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let macos = executable.parent()?;
        let contents = macos.parent()?;
        let root = contents.parent()?;
        if contents.file_name()? != "Contents" || root.extension()? != "app" {
            return None;
        }
        Some(
            contents
                .join("Resources/nsh/assets")
                .join(nsh_updater::CONFIG_ASSET),
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        let root = executable.parent()?;
        Some(root.join("nsh/assets").join(nsh_updater::CONFIG_ASSET))
    }
}

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(concat!("Peno/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_body(Some(Duration::from_secs(300)))
        .timeout_global(Some(Duration::from_secs(600)))
        .build()
        .into()
}

fn fetch_bytes(agent: &ureq::Agent, url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let mut response = agent
        .get(url)
        .call()
        .map_err(|error| format!("{url}: {error}"))?;
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|error| format!("{url}: {error}"))
}

fn download_verified(
    agent: &ureq::Agent,
    url: &str,
    sha256: &str,
    size: Option<u64>,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<tempfile::NamedTempFile, String> {
    let mut response = agent
        .get(url)
        .call()
        .map_err(|error| format!("{url}: {error}"))?;
    let content_length = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    let total = size.or(content_length);
    let limit = total.unwrap_or(MAX_ARCHIVE_BYTES);
    let mut reader = response.body_mut().with_config().limit(limit).reader();
    let mut file = tempfile::Builder::new()
        .prefix("peno-update-")
        .tempfile()
        .map_err(|error| error.to_string())?;
    let mut download = Download::new(sha256, size);
    let mut buffer = vec![0u8; 64 * 1024];
    let mut received = 0u64;
    let mut reported = 0u64;
    let report_step = total
        .map(|total| (total / 100).max(64 * 1024))
        .unwrap_or(256 * 1024);
    on_progress(0, total);
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|error| format!("{url}: {error}"))?;
        if read == 0 {
            break;
        }
        received = download
            .update(&buffer[..read])
            .map_err(|error| error.to_string())?;
        file.write_all(&buffer[..read])
            .map_err(|error| error.to_string())?;
        if received - reported >= report_step || Some(received) == total {
            reported = received;
            on_progress(received, total);
        }
    }
    download.finish().map_err(|error| error.to_string())?;
    file.flush().map_err(|error| error.to_string())?;
    if reported != received {
        on_progress(received, total);
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;
    use ed25519_dalek::SigningKey;
    use std::net::TcpListener;
    use std::thread;

    const SECRET_SEED: [u8; 32] = [7; 32];

    fn base64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    fn test_config(version: &str, url: &str) -> (Config, String) {
        let secret = base64(&SECRET_SEED);
        let public = base64(
            SigningKey::from_bytes(&SECRET_SEED)
                .verifying_key()
                .as_bytes(),
        );
        let bytes = serde_json::to_vec(&serde_json::json!({
            "id": "app.peno.desktop",
            "version": version,
            "url": url,
            "publicKey": public,
        }))
        .unwrap();
        (Config::parse(&bytes).unwrap(), secret)
    }

    fn signed_manifest(secret: &str, version: &str) -> (Vec<u8>, String) {
        let manifest = serde_json::to_vec(&serde_json::json!({
            "id": "app.peno.desktop",
            "version": version,
            "notes": "Release notes",
            "platforms": {
                "macos-aarch64": {
                    "url": "http://127.0.0.1:9/Peno-1.1.0-macos-aarch64.tar.gz",
                    "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                    "size": 42u64,
                }
            }
        }))
        .unwrap();
        let signature = nsh_updater::sign(secret, &manifest).unwrap();
        (manifest, signature)
    }

    #[test]
    fn manifest_check_accepts_signed_update_and_rejects_tampering() {
        let (config, secret) = test_config("1.0.0", "http://127.0.0.1:9/latest.json");
        let (manifest, signature) = signed_manifest(&secret, "1.1.0");
        let update = check_manifest(
            &config,
            &manifest,
            Some(signature.as_bytes()),
            "macos-aarch64",
        )
        .unwrap()
        .expect("newer version offered");
        assert_eq!(update.version, "1.1.0");
        assert_eq!(update.notes.as_deref(), Some("Release notes"));
        assert_eq!(update.size, Some(42));
        assert!(
            check_manifest(
                &config,
                &manifest,
                Some(signature.as_bytes()),
                "linux-x86_64"
            )
            .unwrap()
            .is_none()
        );

        let mut tampered = manifest.clone();
        tampered.extend_from_slice(b" ");
        assert!(
            check_manifest(
                &config,
                &tampered,
                Some(signature.as_bytes()),
                "macos-aarch64"
            )
            .is_err()
        );
        assert!(check_manifest(&config, &manifest, None, "macos-aarch64").is_err());
    }

    #[test]
    fn manifest_check_reports_up_to_date() {
        let (config, secret) = test_config("1.2.0", "http://127.0.0.1:9/latest.json");
        let (manifest, signature) = signed_manifest(&secret, "1.1.0");
        assert!(
            check_manifest(
                &config,
                &manifest,
                Some(signature.as_bytes()),
                "macos-aarch64"
            )
            .unwrap()
            .is_none()
        );
    }

    fn serve_once(body: Vec<u8>) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") {
                let read = stream.read(&mut byte).unwrap();
                if read == 0 {
                    break;
                }
                request.push(byte[0]);
            }
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(header.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        });
        (format!("http://{address}/archive"), handle)
    }

    #[test]
    fn download_verifies_hash_and_reports_progress() {
        let payload = vec![0xab; 200 * 1024];
        let sha = nsh_updater::sha256(&payload);
        let (url, server) = serve_once(payload.clone());
        let mut events = Vec::new();
        let file = download_verified(
            &http_agent(),
            &url,
            &sha,
            Some(payload.len() as u64),
            |received, total| events.push((received, total)),
        )
        .expect("verified download");
        server.join().unwrap();
        assert_eq!(std::fs::read(file.path()).unwrap(), payload);
        assert_eq!(events.first(), Some(&(0, Some(payload.len() as u64))));
        assert_eq!(
            events.last(),
            Some(&(payload.len() as u64, Some(payload.len() as u64)))
        );
        assert!(events.len() >= 2);
        let (url, server) = serve_once(payload.clone());
        let wrong = nsh_updater::sha256(b"different");
        let result = download_verified(
            &http_agent(),
            &url,
            &wrong,
            Some(payload.len() as u64),
            |_, _| {},
        );
        server.join().unwrap();
        assert!(result.is_err());
    }

    #[test]
    fn packaged_config_path_follows_package_layout() {
        let (exe, expected) = if cfg!(target_os = "macos") {
            (
                PathBuf::from("/Applications/Peno.app/Contents/MacOS/Peno"),
                PathBuf::from(
                    "/Applications/Peno.app/Contents/Resources/nsh/assets/nsh-updater.json",
                ),
            )
        } else {
            (
                PathBuf::from("/opt/peno/Peno"),
                PathBuf::from("/opt/peno/nsh/assets/nsh-updater.json"),
            )
        };
        assert_eq!(packaged_config_path_for(&exe), Some(expected));
        assert_eq!(
            packaged_config_path_for(Path::new("/tmp/build/Peno")),
            if cfg!(target_os = "macos") {
                None
            } else {
                Some(PathBuf::from("/tmp/build/nsh/assets/nsh-updater.json"))
            }
        );
    }

    #[test]
    fn app_root_matches_package_layout() {
        let (exe, expected) = if cfg!(target_os = "macos") {
            (
                PathBuf::from("/Applications/Peno.app/Contents/MacOS/Peno"),
                Some(PathBuf::from("/Applications/Peno.app")),
            )
        } else {
            (
                PathBuf::from("/opt/peno/Peno"),
                Some(PathBuf::from("/opt/peno")),
            )
        };
        assert_eq!(app_root_for(&exe), expected);
        if cfg!(target_os = "macos") {
            assert_eq!(app_root_for(Path::new("/Applications/Peno")), None);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn translocation_paths_are_recognized() {
        assert!(is_translocated(Path::new(
            "/private/var/folders/ab/T/AppTranslocation/1234/d/Peno.app"
        )));
        assert!(!is_translocated(Path::new("/Applications/Peno.app")));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn packaged_update_checks_downloads_and_replaces_app() {
        use std::collections::HashMap;
        use std::os::unix::fs::PermissionsExt as _;
        use std::process::Command;

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Peno.app");
        let resources = root.join("Contents/Resources/nsh");
        let assets = resources.join("assets");
        let macos = root.join("Contents/MacOS");
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::create_dir_all(&macos).unwrap();
        std::fs::write(resources.join("app.json"), r#"{"id":"app.peno.desktop"}"#).unwrap();
        let old_exe = macos.join("Peno");
        std::fs::copy("/usr/bin/true", &old_exe).unwrap();
        std::fs::set_permissions(&old_exe, std::fs::Permissions::from_mode(0o755)).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let secret = base64(&SECRET_SEED);
        let public = base64(
            SigningKey::from_bytes(&SECRET_SEED)
                .verifying_key()
                .as_bytes(),
        );
        let config = |version: &str| {
            serde_json::to_vec(&serde_json::json!({
                "id": "app.peno.desktop",
                "version": version,
                "url": format!("{base}/latest.json"),
                "publicKey": public,
            }))
            .unwrap()
        };
        let config_bytes = config("1.0.0");
        std::fs::write(assets.join(nsh_updater::CONFIG_ASSET), &config_bytes).unwrap();
        let parsed = Config::parse(&config_bytes).unwrap();
        let installation =
            Installation::of(&old_exe, &parsed.id, &config_bytes).expect("packaged installation");
        let target = UpdateTarget {
            config: parsed,
            installation,
            app: root.clone(),
        };

        let unpack = temp.path().join("new");
        let new_root = unpack.join("Peno.app");
        let new_resources = new_root.join("Contents/Resources/nsh");
        let new_assets = new_resources.join("assets");
        let new_macos = new_root.join("Contents/MacOS");
        std::fs::create_dir_all(&new_assets).unwrap();
        std::fs::create_dir_all(&new_macos).unwrap();
        std::fs::write(
            new_resources.join("app.json"),
            r#"{"id":"app.peno.desktop"}"#,
        )
        .unwrap();
        std::fs::write(new_assets.join(nsh_updater::CONFIG_ASSET), config("1.1.0")).unwrap();
        std::fs::write(new_resources.join("new-version.txt"), "1.1.0").unwrap();
        let new_exe = new_macos.join("Peno");
        std::fs::copy("/usr/bin/true", &new_exe).unwrap();
        std::fs::set_permissions(&new_exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(
            new_root.join("Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>app.peno.desktop</string>
<key>CFBundleExecutable</key><string>Peno</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>1.1.0</string>
<key>CFBundleVersion</key><string>1001000</string>
</dict></plist>
"#,
        )
        .unwrap();
        assert!(
            Command::new("codesign")
                .args(["--force", "--sign", "-", "--timestamp=none"])
                .arg(&new_root)
                .status()
                .unwrap()
                .success()
        );
        let archive_path = temp.path().join("Peno-1.1.0-macos-aarch64.tar.gz");
        assert!(
            Command::new("tar")
                .args(["-czf"])
                .arg(&archive_path)
                .args(["-C"])
                .arg(&unpack)
                .arg("Peno.app")
                .status()
                .unwrap()
                .success()
        );
        let archive = std::fs::read(&archive_path).unwrap();
        let sha = nsh_updater::sha256(&archive);
        let manifest = serde_json::to_vec(&serde_json::json!({
            "id": "app.peno.desktop",
            "version": "1.1.0",
            "notes": "Packaged update test",
            "platforms": {
                "macos-aarch64": {
                    "url": format!("{base}/archive.tar.gz"),
                    "sha256": sha,
                    "size": archive.len(),
                }
            }
        }))
        .unwrap();
        let signature = nsh_updater::sign(&secret, &manifest).unwrap();
        let mut routes = HashMap::new();
        routes.insert("/latest.json".to_owned(), manifest);
        routes.insert("/latest.json.sig".to_owned(), signature.into_bytes());
        routes.insert("/archive.tar.gz".to_owned(), archive);
        let server = thread::spawn(move || {
            for _ in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut byte = [0u8; 1];
                while !request.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).unwrap() == 0 {
                        break;
                    }
                    request.push(byte[0]);
                }
                let request = String::from_utf8_lossy(&request);
                let path = request
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let Some(body) = routes.get(path) else {
                    stream
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .unwrap();
                    continue;
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(header.as_bytes()).unwrap();
                stream.write_all(body).unwrap();
            }
        });

        let update = target
            .check()
            .expect("check update")
            .expect("newer version");
        assert_eq!(update.version, "1.1.0");
        assert_eq!(update.notes.as_deref(), Some("Packaged update test"));
        let mut progress = Vec::new();
        target
            .install(&update, |event| progress.push(event))
            .expect("install update");
        server.join().unwrap();
        assert!(progress.contains(&UpdateProgress::Installing));
        assert!(
            progress
                .iter()
                .any(|event| matches!(event, UpdateProgress::Download { .. }))
        );
        assert_eq!(
            std::fs::read_to_string(root.join("Contents/Resources/nsh/new-version.txt")).unwrap(),
            "1.1.0"
        );
        let installed =
            Config::parse(&std::fs::read(assets.join(nsh_updater::CONFIG_ASSET)).unwrap()).unwrap();
        assert_eq!(installed.version, "1.1.0");
    }
}
