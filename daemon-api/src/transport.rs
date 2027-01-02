//! Local IPC transport helpers shared by the daemon and its desktop client.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use crate::local::{read_endpoint, state_dir};

/// Fingerprint of the daemon source shared with desktop builds; used to spot
/// a stale daemon process during the local IPC handshake.
pub const BUILD_ID: &str = env!("PENO_DAEMON_BUILD_ID");

pub const MAX_IPC_LINE_BYTES: usize = 16 * 1024 * 1024;

pub async fn send_line<W: AsyncWriteExt + Unpin, T: Serialize>(
    writer: &mut W,
    message: &T,
) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(message)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    bytes.push(b'\n');
    writer.write_all(&bytes).await?;
    writer.flush().await
}

/// Read one newline-delimited line with a hard byte cap so a client cannot OOM
/// the daemon before authentication or later. Rejects oversized lines with an
/// `InvalidData` error instead of buffering them unboundedly.
pub async fn read_bounded_line<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
    max_bytes: usize,
) -> std::io::Result<Option<String>> {
    let mut bytes: Vec<u8> = Vec::new();
    loop {
        let buf = reader.fill_buf().await?;
        if buf.is_empty() {
            break;
        }
        let newline_pos = buf.iter().position(|&b| b == b'\n');
        let content_len = newline_pos.unwrap_or(buf.len());
        if bytes.len().saturating_add(content_len) > max_bytes {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("IPC line exceeds {max_bytes} byte limit"),
            ));
        }
        let consume_len = newline_pos.map_or(buf.len(), |pos| pos + 1);
        bytes.extend_from_slice(&buf[..consume_len]);
        reader.consume(consume_len);
        if newline_pos.is_some() {
            break;
        }
    }
    if bytes.is_empty() {
        return Ok(None);
    }
    while matches!(bytes.last(), Some(b'\n' | b'\r')) {
        bytes.pop();
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

pub async fn read_line<R: tokio::io::AsyncRead + Unpin, T: for<'de> Deserialize<'de>>(
    reader: &mut BufReader<R>,
) -> std::io::Result<Option<T>> {
    let mut line = String::new();
    if reader.read_line(&mut line).await? == 0 {
        return Ok(None);
    }
    serde_json::from_str(&line)
        .map(Some)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

async fn connect_endpoint(dir: &Path) -> Option<(TcpStream, String)> {
    let endpoint = read_endpoint(dir)?;
    let connection = tokio::time::timeout(
        Duration::from_millis(500),
        TcpStream::connect(("127.0.0.1", endpoint.port)),
    )
    .await
    .ok()?
    .ok()?;
    Some((connection, endpoint.token))
}

/// Connect to a running daemon, or spawn `peno-daemon` for this state directory.
pub async fn connect_or_spawn() -> Result<(TcpStream, String), String> {
    connect_or_spawn_in(state_dir()).await
}

/// Connect to a daemon for an explicit state directory, spawning it when needed.
pub async fn connect_or_spawn_in(dir: PathBuf) -> Result<(TcpStream, String), String> {
    if let Some(found) = connect_endpoint(&dir).await {
        return Ok(found);
    }
    let mut child = spawn_daemon_process(&dir)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut exited = false;
    loop {
        if let Some(found) = connect_endpoint(&dir).await {
            return Ok(found);
        }
        if !exited && let Ok(Some(_)) = child.try_wait() {
            exited = true;
        }
        if Instant::now() >= deadline {
            return Err(if exited {
                "peno-daemon exited during startup".to_owned()
            } else {
                "peno-daemon did not start in time".to_owned()
            });
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
}

fn spawn_daemon_process(dir: &Path) -> Result<std::process::Child, String> {
    let binary = daemon_binary().ok_or_else(|| "peno-daemon binary not found".to_owned())?;
    let mut command = Command::new(&binary);
    command.arg("--dir").arg(dir);
    command.env("NSH_PENO_DAEMON_DIR", dir);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        // The daemon outlives the desktop; never put it in an installer job.
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    command
        .spawn()
        .map_err(|error| format!("cannot start {}: {error}", binary.display()))
}

/// Synchronous variant used by the desktop UI during startup and for RPC.
pub fn connect_or_spawn_blocking(dir: &Path) -> Result<(std::net::TcpStream, String), String> {
    if let Some(found) = connect_endpoint_blocking(dir) {
        return Ok(found);
    }
    let mut child = spawn_daemon_process(dir)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut exited = false;
    loop {
        if let Some(found) = connect_endpoint_blocking(dir) {
            return Ok(found);
        }
        if !exited && let Ok(Some(_)) = child.try_wait() {
            exited = true;
        }
        if Instant::now() >= deadline {
            return Err(if exited {
                "peno-daemon exited during startup".to_owned()
            } else {
                "peno-daemon did not start in time".to_owned()
            });
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn connect_endpoint_blocking(dir: &Path) -> Option<(std::net::TcpStream, String)> {
    let endpoint = read_endpoint(dir)?;
    let stream = std::net::TcpStream::connect(("127.0.0.1", endpoint.port)).ok()?;
    let timeout = Some(Duration::from_secs(2));
    let _ = stream.set_read_timeout(timeout);
    let _ = stream.set_write_timeout(timeout);
    Some((stream, endpoint.token))
}

fn daemon_binary() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("NSH_DAEMON_BIN") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for name in ["peno-daemon", "peno-daemon.exe"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    #[cfg(debug_assertions)]
    {
        // Cargo integration tests live under target/*/deps and must use the
        // in-process daemon fallback instead of leaking a detached daemon per test.
        let under_test_runner = std::env::current_exe().ok().is_some_and(|exe| {
            exe.parent()
                .and_then(Path::file_name)
                .is_some_and(|name| name == "deps")
        });
        if !under_test_runner {
            let dev = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../daemon/target/debug")
                .join(format!("peno-daemon{}", std::env::consts::EXE_SUFFIX));
            if dev.is_file() {
                return Some(dev);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn read_bounded_line_enforces_cap_and_parses_lines() {
        let raw = b"first\r\nsecond\n";
        let mut reader = BufReader::new(&raw[..]);
        assert_eq!(
            read_bounded_line(&mut reader, 32).await.unwrap(),
            Some("first".to_owned())
        );
        assert_eq!(
            read_bounded_line(&mut reader, 32).await.unwrap(),
            Some("second".to_owned())
        );
        assert_eq!(read_bounded_line(&mut reader, 32).await.unwrap(), None);

        let mut oversized = BufReader::new(&b"1234567890abcdef\nshort\n"[..]);
        let err = read_bounded_line(&mut oversized, 8).await.unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);

        // Boundary exact-length line without newline at EOF still succeeds.
        let exact = b"12345678";
        let mut exact_reader = BufReader::new(&exact[..]);
        assert_eq!(
            read_bounded_line(&mut exact_reader, 8).await.unwrap(),
            Some("12345678".to_owned())
        );
    }
}
