use super::*;

#[cfg(any(test, feature = "in-process-daemon"))]
use std::sync::LazyLock;

#[cfg(any(test, feature = "in-process-daemon"))]
static IN_PROCESS_DAEMONS: LazyLock<Mutex<Vec<peno_daemon::local::Background>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));
static NEXT_CALL_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, PartialEq, Eq)]
pub(super) struct EnvStamp {
    pub(super) port: u16,
    pub(super) pid: u32,
    pub(super) token: String,
    pub(super) vars: HashMap<String, String>,
}

pub(super) fn set_if_changed<T: PartialEq + 'static>(signal: Signal<T>, value: T) {
    if signal.with_untracked(|current| current != &value) {
        signal.set(value);
    }
}

#[cfg(any(test, feature = "in-process-daemon"))]
fn in_process_test_daemon_allowed() -> bool {
    cfg!(test)
        || std::env::var_os("NSH_PENO_ALLOW_IN_PROCESS_DAEMON").is_some_and(|value| value == "1")
}

fn connect_daemon(dir: &Path) -> Result<(TcpStream, String), String> {
    match peno_daemon_api::transport::connect_or_spawn_blocking(dir) {
        Ok(found) => Ok(found),
        #[cfg(any(test, feature = "in-process-daemon"))]
        Err(error) if error.contains("binary not found") && in_process_test_daemon_allowed() => {
            let background = peno_daemon::local::spawn_background(dir.to_path_buf())?;
            IN_PROCESS_DAEMONS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(background);
            peno_daemon_api::transport::connect_or_spawn_blocking(dir)
        }
        Err(error) if error.contains("binary not found") => Err(format!(
            "{error}; the desktop app no longer runs an embedded daemon — start the peno-daemon service first"
        )),
        Err(error) => Err(error),
    }
}

/// Whether the engine is one `nsh test` made: headless it has no data directory,
/// and with `--target` a throwaway `nsh-test-*` one. A user's app has neither.
pub(super) fn is_test_engine(data_dir: Option<&Path>, temp_dir: &Path) -> bool {
    data_dir.is_none_or(|dir| {
        dir.starts_with(temp_dir)
            && dir
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("nsh-test-"))
    })
}

pub(super) fn resolve_and_migrate_daemon_dir(
    env_override: Option<OsString>,
    canonical_dir: PathBuf,
    legacy_dir: Option<PathBuf>,
) -> PathBuf {
    if let Some(dir) = env_override.filter(|value| !value.is_empty()) {
        return PathBuf::from(dir);
    }
    if let Err(error) = std::fs::create_dir_all(&canonical_dir) {
        eprintln!(
            "peno desktop: cannot create daemon directory {}: {error}",
            canonical_dir.display()
        );
        return canonical_dir;
    }
    if let Some(legacy_dir) = legacy_dir.filter(|path| path != &canonical_dir)
        && let Err(error) = migrate_legacy_state_files(&legacy_dir, &canonical_dir)
    {
        eprintln!("peno desktop: legacy daemon state migration failed: {error}");
    }
    canonical_dir
}

fn migrate_legacy_state_files(legacy_dir: &Path, canonical_dir: &Path) -> std::io::Result<()> {
    let state_source = legacy_dir.join("state.json");
    let state_target = canonical_dir.join("state.json");
    if !state_source.is_file() || state_target.exists() {
        return Ok(());
    }
    for name in ["state.json", "automations.json", "mobile-settings.json"] {
        let source = legacy_dir.join(name);
        let target = canonical_dir.join(name);
        if !source.is_file() || target.exists() {
            continue;
        }
        if let Err(error) =
            peno_daemon_api::private_file::write_new(&target, &std::fs::read(source)?)
            && error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(error);
        }
    }
    Ok(())
}

pub(super) struct ReconnectBackoff {
    initial: Duration,
    current: Duration,
    max: Duration,
}

impl Default for ReconnectBackoff {
    fn default() -> Self {
        let initial = Duration::from_millis(200);
        Self {
            initial,
            current: initial,
            max: Duration::from_millis(4000),
        }
    }
}

impl ReconnectBackoff {
    pub(super) fn next_delay(&mut self) -> Duration {
        let delay = self.current;
        self.current = (self.current.saturating_mul(2)).min(self.max);
        delay
    }

    pub(super) fn reset(&mut self) {
        self.current = self.initial;
    }
}

#[derive(Default)]
pub(crate) struct DraftSyncGate {
    pub(super) last_sent: ComposerDraft,
    pub(super) pending: bool,
    pub(super) generation: u64,
}

impl DraftSyncGate {
    pub(super) fn should_send(&mut self, draft: &ComposerDraft) -> bool {
        if draft == &self.last_sent {
            return false;
        }
        self.last_sent = draft.clone();
        true
    }

    pub(super) fn mark_consumed(&mut self) {
        self.last_sent = ComposerDraft::default();
        self.pending = false;
        self.generation = self.generation.wrapping_add(1);
    }
}

/// Latest-wins snapshot slot for the daemon subscription. A slow UI keeps only
/// the newest state tree instead of queueing every intermediate full snapshot.
pub(super) type SequencedSnapshot = (u64, Arc<DaemonStateSnapshot>);
pub(super) type SnapshotReceiver = tokio::sync::watch::Receiver<Option<SequencedSnapshot>>;

pub(super) struct SnapshotChannel {
    snapshots: tokio::sync::watch::Sender<Option<SequencedSnapshot>>,
    next_seq: AtomicU64,
}

impl SnapshotChannel {
    pub(super) fn new() -> (Self, SnapshotReceiver) {
        let (snapshots, receiver) = tokio::sync::watch::channel(None);
        (
            Self {
                snapshots,
                next_seq: AtomicU64::new(1),
            },
            receiver,
        )
    }

    pub(super) fn next_seq(&self) -> u64 {
        self.next_seq.fetch_add(1, Ordering::SeqCst)
    }

    pub(super) fn publish(&self, snapshot: Box<DaemonStateSnapshot>) -> bool {
        let seq = self.next_seq();
        self.snapshots
            .send(Some((seq, Arc::from(snapshot))))
            .is_ok()
    }

    pub(super) fn is_closed(&self) -> bool {
        self.snapshots.receiver_count() == 0
    }
}

pub(super) struct SubscriptionControl {
    pub(super) stop: AtomicBool,
    pub(super) wake: std::sync::mpsc::Sender<()>,
    pub(super) active_stream: Mutex<Option<TcpStream>>,
}

impl SubscriptionControl {
    pub(super) fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.wake.send(());
        if let Ok(mut slot) = self.active_stream.lock()
            && let Some(stream) = slot.take()
        {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

fn open_subscribed_reader(
    dir: &Path,
    timeout: Duration,
) -> Result<(BufReader<TcpStream>, DaemonStateSnapshot), String> {
    let mut reader = connect_verified_daemon_blocking(dir, timeout, true)?;
    write_frame(reader.get_mut(), &DesktopMessage::Subscribe).map_err(|error| error.to_string())?;
    loop {
        match read_frame(&mut reader).map_err(|error| error.to_string())? {
            Some(ServerMessage::State { snapshot }) => {
                reader
                    .get_mut()
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .map_err(|error| error.to_string())?;
                return Ok((reader, decode_snapshot(snapshot)?));
            }
            Some(_) => continue,
            None => return Err("daemon closed before initial snapshot".to_owned()),
        }
    }
}

fn read_subscription_frames(
    reader: &mut BufReader<TcpStream>,
    snapshots: &SnapshotChannel,
) -> Option<String> {
    loop {
        if snapshots.is_closed() {
            return None;
        }
        match read_frame(reader) {
            Ok(Some(ServerMessage::State { snapshot })) => match decode_snapshot(snapshot) {
                Ok(snapshot) => {
                    if !snapshots.publish(Box::new(snapshot)) {
                        return None;
                    }
                }
                Err(error) => return Some(error),
            },
            Ok(Some(_)) => {}
            Ok(None) => return Some("daemon closed the subscription connection".to_owned()),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(error) => return Some(format!("daemon subscription read failed: {error}")),
        }
    }
}

pub(super) fn run_subscription_loop(
    dir: PathBuf,
    snapshots: SnapshotChannel,
    errors: tokio::sync::mpsc::UnboundedSender<(u64, String)>,
    control: Arc<SubscriptionControl>,
    wake_rx: std::sync::mpsc::Receiver<()>,
) {
    let mut backoff = ReconnectBackoff::default();
    while !control.stop.load(Ordering::Relaxed) {
        match open_subscribed_reader(&dir, Duration::from_secs(10)) {
            Ok((mut reader, initial)) => {
                if let Ok(stream) = reader.get_ref().try_clone()
                    && let Ok(mut slot) = control.active_stream.lock()
                {
                    *slot = Some(stream);
                }
                if !snapshots.publish(Box::new(initial)) {
                    break;
                }
                backoff.reset();
                let reason = read_subscription_frames(&mut reader, &snapshots);
                if let Ok(mut slot) = control.active_stream.lock() {
                    slot.take();
                }
                drop(reader);
                let Some(reason) = reason else {
                    break;
                };
                if control.stop.load(Ordering::Relaxed) || snapshots.is_closed() {
                    break;
                }
                if errors.send((snapshots.next_seq(), reason)).is_err() {
                    break;
                }
            }
            Err(error) => {
                if control.stop.load(Ordering::Relaxed) {
                    break;
                }
                if errors.send((snapshots.next_seq(), error)).is_err() {
                    break;
                }
            }
        }
        let delay = backoff.next_delay();
        match wake_rx.recv_timeout(delay) {
            Ok(()) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

pub(super) fn write_frame(
    stream: &mut TcpStream,
    message: &impl serde::Serialize,
) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(message)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    bytes.push(b'\n');
    stream.write_all(&bytes)?;
    stream.flush()
}

pub(super) fn read_frame(
    reader: &mut BufReader<TcpStream>,
) -> std::io::Result<Option<ServerMessage>> {
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    serde_json::from_str::<ServerMessage>(&line)
        .map(Some)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

enum VerifiedDaemon {
    Ready(BufReader<TcpStream>),
    BuildMismatch { actual: Option<String> },
}

fn open_verified_daemon_blocking(dir: &Path, timeout: Duration) -> Result<VerifiedDaemon, String> {
    let (mut stream, token) = connect_daemon(dir)?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|error| error.to_string())?;
    write_frame(&mut stream, &DesktopMessage::Hello { token })
        .map_err(|error| error.to_string())?;
    let mut reader = BufReader::new(stream);
    loop {
        match read_frame(&mut reader).map_err(|error| error.to_string())? {
            Some(ServerMessage::Welcome { build, .. }) => {
                if build.as_deref() == Some(peno_daemon_api::transport::BUILD_ID) {
                    return Ok(VerifiedDaemon::Ready(reader));
                }
                return Ok(VerifiedDaemon::BuildMismatch { actual: build });
            }
            Some(_) => continue,
            None => return Err("daemon closed before welcome".to_owned()),
        }
    }
}

fn daemon_outdated_error() -> String {
    tr(
        "The background service is out of date. Restart Peno to finish updating.",
        "后台服务版本过旧，请重启 Peno 以完成更新。",
    )
    .to_owned()
}

pub(super) fn connect_verified_daemon_blocking(
    dir: &Path,
    timeout: Duration,
    allow_debug_restart: bool,
) -> Result<BufReader<TcpStream>, String> {
    match open_verified_daemon_blocking(dir, timeout)? {
        VerifiedDaemon::Ready(reader) => Ok(reader),
        VerifiedDaemon::BuildMismatch { actual } => {
            eprintln!(
                "peno desktop: daemon build mismatch (expected {}, found {})",
                peno_daemon_api::transport::BUILD_ID,
                actual.as_deref().unwrap_or("legacy"),
            );
            if cfg!(debug_assertions) && allow_debug_restart {
                eprintln!("peno desktop: restarting background daemon");
                peno_daemon_api::local::shutdown_blocking(dir);
                match open_verified_daemon_blocking(dir, timeout)? {
                    VerifiedDaemon::Ready(reader) => {
                        eprintln!("peno desktop: replaced outdated background daemon");
                        Ok(reader)
                    }
                    VerifiedDaemon::BuildMismatch { actual } => {
                        eprintln!(
                            "peno desktop: daemon build still mismatched after restart (found {})",
                            actual.as_deref().unwrap_or("legacy"),
                        );
                        Err(tr(
                            "The background service could not be updated automatically. Quit any running peno-daemon, run `cargo build --manifest-path daemon/Cargo.toml`, then restart Peno.",
                            "无法自动替换旧的后台服务。请先退出已有的 peno-daemon，运行 `cargo build --manifest-path daemon/Cargo.toml`，然后重启 Peno。",
                        )
                        .to_owned())
                    }
                }
            } else {
                Err(daemon_outdated_error())
            }
        }
    }
}

pub(super) fn environment_delta(last: &mut Option<EnvStamp>, stamp: EnvStamp) -> bool {
    if last.as_ref() == Some(&stamp) {
        return false;
    }
    *last = Some(stamp);
    true
}

fn decode_snapshot(value: Value) -> Result<DaemonStateSnapshot, String> {
    serde_json::from_value(value).map_err(|error| format!("invalid daemon snapshot: {error}"))
}

fn read_call_result(
    reader: &mut BufReader<TcpStream>,
    id: u64,
    timeout: Duration,
) -> Result<(Result<Value, String>, Option<DaemonStateSnapshot>), String> {
    reader
        .get_mut()
        .set_read_timeout(Some(timeout))
        .map_err(|error| error.to_string())?;
    loop {
        match read_frame(reader).map_err(|error| error.to_string())? {
            Some(ServerMessage::CallResult {
                id: reply_id,
                result,
                snapshot,
            }) if reply_id == id => {
                let snapshot = snapshot.map(decode_snapshot).transpose()?;
                return Ok((result, snapshot));
            }
            // Skip unrelated replies and unprompted frames (Devices, State, etc.).
            Some(_) => continue,
            None => return Err("daemon closed before reply".to_owned()),
        }
    }
}

const IPC_CALL_TIMEOUT: Duration = Duration::from_secs(60);

type IpcCallResult = Result<(Result<Value, String>, Option<DaemonStateSnapshot>), String>;

enum WorkReply {
    Async(tokio::sync::oneshot::Sender<IpcCallResult>),
    Sync(std::sync::mpsc::Sender<IpcCallResult>),
}

impl WorkReply {
    fn send(self, result: IpcCallResult) {
        match self {
            WorkReply::Async(tx) => {
                let _ = tx.send(result);
            }
            WorkReply::Sync(tx) => {
                let _ = tx.send(result);
            }
        }
    }
}

struct WorkItem {
    method: String,
    args: Value,
    reply: WorkReply,
}

struct IpcConnection {
    reader: BufReader<TcpStream>,
    env_stamp: Option<EnvStamp>,
    env_sent: bool,
}

struct IpcWorkerInner {
    tx: std::sync::mpsc::Sender<WorkItem>,
    stop: Arc<AtomicBool>,
    active_stream: Arc<Mutex<Option<TcpStream>>>,
}

impl Drop for IpcWorkerInner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut slot) = self.active_stream.lock()
            && let Some(stream) = slot.take()
        {
            let _ = stream.shutdown(Shutdown::Both);
        }
        // `tx` drops next, closing `rx` so a worker blocked on recv wakes up and exits.
        // Never block Store teardown joining a worker mid-socket-call; it exits right after.
    }
}

/// Serialized FIFO IPC worker: one background thread and one persistent
/// non-subscribed daemon socket execute RPCs one at a time in submission order.
#[derive(Clone)]
pub(crate) struct IpcWorker {
    inner: Arc<IpcWorkerInner>,
}

impl IpcWorker {
    pub(super) fn new(dir: PathBuf) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<WorkItem>();
        let stop = Arc::new(AtomicBool::new(false));
        let active_stream = Arc::new(Mutex::new(None));
        let thread_stop = stop.clone();
        let thread_active = active_stream.clone();
        let spawn_result = std::thread::Builder::new()
            .name("peno-daemon-rpc".to_owned())
            .spawn(move || run_ipc_worker(dir, rx, thread_stop, thread_active));
        if let Err(error) = spawn_result {
            eprintln!("peno desktop: cannot start daemon IPC worker: {error}");
        }
        Self {
            inner: Arc::new(IpcWorkerInner {
                tx,
                stop,
                active_stream,
            }),
        }
    }

    fn submit(&self, method: &str, args: Value, reply: WorkReply) {
        let item = WorkItem {
            method: method.to_owned(),
            args,
            reply,
        };
        if let Err(error) = self.inner.tx.send(item) {
            error
                .0
                .reply
                .send(Err("daemon IPC worker is not running".to_owned()));
        }
    }

    pub(super) fn call_receiver(
        &self,
        method: &str,
        args: Value,
    ) -> tokio::sync::oneshot::Receiver<IpcCallResult> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.submit(method, args, WorkReply::Async(tx));
        rx
    }

    pub(super) async fn call(&self, method: &str, args: Value) -> IpcCallResult {
        self.call_receiver(method, args)
            .await
            .unwrap_or_else(|_| Err("daemon IPC worker stopped".to_owned()))
    }

    pub(super) fn call_sync(&self, method: &str, args: Value) -> IpcCallResult {
        let (tx, rx) = std::sync::mpsc::channel();
        self.submit(method, args, WorkReply::Sync(tx));
        rx.recv_timeout(IPC_CALL_TIMEOUT + Duration::from_secs(5))
            .unwrap_or_else(|_| Err("daemon IPC worker did not respond".to_owned()))
    }
}

fn close_ipc_connection(connection: &mut Option<IpcConnection>, active: &Mutex<Option<TcpStream>>) {
    if let Some(conn) = connection.take() {
        let _ = conn.reader.get_ref().shutdown(Shutdown::Both);
    }
    if let Ok(mut slot) = active.lock() {
        slot.take();
    }
}

fn run_ipc_worker(
    dir: PathBuf,
    rx: std::sync::mpsc::Receiver<WorkItem>,
    stop: Arc<AtomicBool>,
    active: Arc<Mutex<Option<TcpStream>>>,
) {
    let mut connection: Option<IpcConnection> = None;
    while !stop.load(Ordering::Relaxed) {
        let item = match rx.recv() {
            Ok(item) => item,
            Err(_) => break,
        };
        if stop.load(Ordering::Relaxed) {
            item.reply.send(Err("daemon IPC worker stopped".to_owned()));
            break;
        }
        let outcome = run_ipc_work_item(&dir, &mut connection, &active, &item, &stop);
        item.reply.send(outcome);
    }
    close_ipc_connection(&mut connection, &active);
}

fn run_ipc_work_item(
    dir: &Path,
    connection: &mut Option<IpcConnection>,
    active: &Mutex<Option<TcpStream>>,
    item: &WorkItem,
    stop: &AtomicBool,
) -> IpcCallResult {
    // Retry connection setup before writing the call. Once written, failures are
    // reported without resending so non-idempotent commands are never duplicated.
    for attempt in 0..2 {
        if stop.load(Ordering::Relaxed) {
            return Err("daemon IPC worker stopped".to_owned());
        }
        if connection.is_none() {
            match connect_verified_daemon_blocking(dir, IPC_CALL_TIMEOUT, false) {
                Ok(reader) => {
                    if let Ok(stream) = reader.get_ref().try_clone()
                        && let Ok(mut slot) = active.lock()
                    {
                        *slot = Some(stream);
                    }
                    *connection = Some(IpcConnection {
                        reader,
                        env_stamp: None,
                        env_sent: false,
                    });
                }
                Err(error) => {
                    close_ipc_connection(connection, active);
                    if attempt == 1 {
                        return Err(error);
                    }
                    continue;
                }
            }
        }
        let Some(conn) = connection.as_mut() else {
            return Err("daemon IPC connection unavailable".to_owned());
        };
        let vars: HashMap<String, String> = std::env::vars().collect();
        let stamp = peno_daemon_api::local::read_endpoint(dir).map(|endpoint| EnvStamp {
            port: endpoint.port,
            pid: endpoint.pid,
            token: endpoint.token,
            vars: vars.clone(),
        });
        let should_send_env = match stamp {
            Some(stamp) => environment_delta(&mut conn.env_stamp, stamp),
            None => !conn.env_sent,
        };
        if should_send_env
            && let Err(error) =
                write_frame(conn.reader.get_mut(), &DesktopMessage::Environment { vars })
        {
            let message = format!("failed to send daemon environment: {error}");
            close_ipc_connection(connection, active);
            if attempt == 1 {
                return Err(message);
            }
            continue;
        }
        conn.env_sent = true;

        let id = NEXT_CALL_ID.fetch_add(1, Ordering::Relaxed);
        if let Err(error) = write_frame(
            conn.reader.get_mut(),
            &DesktopMessage::Call {
                id,
                method: item.method.clone(),
                args: item.args.clone(),
            },
        ) {
            close_ipc_connection(connection, active);
            return Err(format!("failed to write daemon call `{id}`: {error}"));
        }
        match read_call_result(&mut conn.reader, id, IPC_CALL_TIMEOUT) {
            Ok(result) => return Ok(result),
            Err(error) => {
                close_ipc_connection(connection, active);
                return Err(error);
            }
        }
    }
    Err("daemon IPC connection failed".to_owned())
}
