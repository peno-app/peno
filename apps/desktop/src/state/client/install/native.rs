//! Native vendor releases, without piping a remote installer into a shell.
//! Fetch metadata only from the configured vendor, verify the entire payload,
//! then copy one ordinary file out of the archive, ignoring archive paths/modes.

use std::fs::{self, File};
use std::io::{Read, Seek, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use flate2::read::GzDecoder;
use serde::Deserialize;
use sha2::{Digest, Sha256, Sha512};

use super::InstallError::{self, Failed, Network, Verification};
use super::attempt::{Attempt, io_error};
use crate::agent::install::NativeRelease;

const GOOGLE_MANIFEST: &str =
    "https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests";
const GOOGLE_ARCHIVES: &str = "https://storage.googleapis.com/antigravity-public/antigravity-cli/";
const FX_CDN: &str = "https://releases.fx.sh";
const MAX_DOWNLOAD: u64 = 256 * 1024 * 1024;
const MAX_EXPANDED: u64 = 768 * 1024 * 1024;

struct Download<'a> {
    attempt: &'a Attempt,
    dir: &'a Path,
}

impl Download<'_> {
    fn fetch(&self, url: &str, name: &str, limit: u64) -> Result<PathBuf, InstallError> {
        let path = self.dir.join(name);
        let curl = std::env::var_os("NSH_INSTALL_CURL_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/usr/bin/curl"));
        if !curl.is_absolute() {
            return Err(Failed);
        }
        let mut command = Command::new(curl);
        command
            .current_dir(self.dir)
            .env_clear()
            .env("HOME", &self.attempt.home)
            .env("PATH", "/usr/bin:/bin")
            .args([
                "-q",
                "--proto",
                "=https",
                "--silent",
                "--fail",
                "--connect-timeout",
                "15",
                "--max-filesize",
            ])
            .arg(limit.to_string())
            .arg("--output")
            .arg(&path)
            .arg(url);
        self.attempt.run(&mut command, |_| Network)?;
        let size = path.metadata().map_err(io_error)?.len();
        if size == 0 || size > limit {
            return Err(Verification);
        }
        Ok(path)
    }

    fn metadata(&self, url: &str) -> Result<String, InstallError> {
        let path = self.fetch(url, "metadata", 64 * 1024)?;
        fs::read_to_string(path).map_err(|_| Verification)
    }

    fn release(&self, release: NativeRelease) -> Result<(String, String), InstallError> {
        let platform = release.platform().ok_or(Failed)?;
        match release {
            NativeRelease::Antigravity => {
                #[derive(Deserialize)]
                struct Manifest {
                    url: String,
                    sha512: String,
                }
                let json = self.metadata(&format!("{GOOGLE_MANIFEST}/{platform}.json"))?;
                let manifest: Manifest = serde_json::from_str(&json).map_err(|_| Verification)?;
                let url = url::Url::parse(&manifest.url).map_err(|_| Verification)?;
                if !url.as_str().starts_with(GOOGLE_ARCHIVES)
                    || !url.path().ends_with(".tar.gz")
                    || manifest.sha512.len() != 128
                {
                    return Err(Verification);
                }
                Ok((url.into(), manifest.sha512))
            }
            NativeRelease::Fx => {
                let tag = self.metadata(&format!("{FX_CDN}/latest.txt"))?;
                let version = tag.trim().strip_prefix('v').ok_or(Verification)?;
                if version.len() > 48
                    || version.split('.').count() != 3
                    || !version
                        .split('.')
                        .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                {
                    return Err(Verification);
                }
                let filename = format!("fx-{platform}.tar.gz");
                let url = format!("{FX_CDN}/v{version}/{filename}");
                let checksum = self.metadata(&format!("{url}.sha256"))?;
                let mut fields = checksum.split_whitespace();
                let sha256 = fields.next().ok_or(Verification)?;
                if sha256.len() != 64
                    || fields.next() != Some(filename.as_str())
                    || fields.next().is_some()
                {
                    return Err(Verification);
                }
                Ok((url, sha256.to_owned()))
            }
        }
    }
}

fn digest<D: Digest>(archive: &mut File, attempt: &Attempt) -> Result<String, InstallError> {
    let mut hash = D::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        attempt.check()?;
        let n = archive.read(&mut buffer).map_err(io_error)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub(super) fn install(release: NativeRelease, attempt: &Attempt) -> Result<(), InstallError> {
    let bin = attempt.target.parent().ok_or(Failed)?;
    fs::create_dir_all(bin).map_err(io_error)?;
    let dir = tempfile::Builder::new()
        .prefix(".peno-install-")
        .tempdir_in(bin)
        .map_err(io_error)?;
    let download = Download {
        attempt,
        dir: dir.path(),
    };
    let (url, expected) = download.release(release)?;
    let archive = download.fetch(&url, "release.tar.gz", MAX_DOWNLOAD)?;
    let mut archive = File::open(archive).map_err(io_error)?;
    let actual = match release {
        NativeRelease::Antigravity => digest::<Sha512>(&mut archive, attempt)?,
        NativeRelease::Fx => digest::<Sha256>(&mut archive, attempt)?,
    };
    if !actual.eq_ignore_ascii_case(&expected) {
        return Err(Verification);
    }
    archive.rewind().map_err(io_error)?;
    let mut tar = tar::Archive::new(GzDecoder::new(archive).take(MAX_EXPANDED));
    for entry in tar.entries().map_err(|_| Verification)? {
        attempt.check()?;
        let mut entry = entry.map_err(|_| Verification)?;
        if entry.path_bytes().as_ref() != release.member().as_bytes() {
            continue;
        }
        if !entry.header().entry_type().is_file()
            || entry.size() == 0
            || entry.size() > MAX_EXPANDED
        {
            return Err(Verification);
        }
        let mut output = tempfile::NamedTempFile::new_in(dir.path()).map_err(io_error)?;
        let mut buffer = [0; 64 * 1024];
        let mut written = 0;
        loop {
            attempt.check()?;
            let n = entry.read(&mut buffer).map_err(|_| Verification)?;
            if n == 0 {
                break;
            }
            output.write_all(&buffer[..n]).map_err(io_error)?;
            written += n as u64;
        }
        if written != entry.size() {
            return Err(Verification);
        }
        output
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))
            .map_err(io_error)?;
        attempt.check()?;
        output
            .persist_noclobber(&attempt.target)
            .map_err(|e| io_error(e.error))?;
        return Ok(());
    }
    Err(Verification)
}
