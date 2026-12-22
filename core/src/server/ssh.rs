// OpenSvn original code. The SSH transport of remote nodes: a pooled connection per node
// (russh, pure Rust), host key checks against OpenSvn's own known_hosts.json, the secret store
// (system keychain) and `SshNode`, the `Node` implementation that runs shell commands on a
// remote Linux / Unix machine.
//
// Rules this file keeps:
// - the host key is checked before any authentication is tried;
// - a password or key passphrase lives in the keychain only, never in a file, log or error;
// - every argument put in a remote command goes through `sh_quote`.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use russh::client::{self, Handle, Handler};
use russh::keys::{Algorithm, HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use serde::{Deserialize, Serialize};

use super::config::{expand_home, NodeConfig};
use super::node::{keep_tail, take_lines, DirEntry, Node, NodeResult, RunOutput, Streams};
use crate::svn::error::{CommandError, ErrorKind, Fingerprint};

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub const IDLE_CLOSE: Duration = Duration::from_secs(5 * 60);
pub const KEYCHAIN_SERVICE: &str = "OpenSvn SSH";

// ------------------------------------------------------------------ quoting

/// Quote one argument for a POSIX shell: single quotes, with `'` written as `'\''`.
pub fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// Quote only when needed: for commands shown to the user to run by hand.
pub fn sh_arg(text: &str) -> String {
    if !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '@' | '%' | '+' | '=' | ':' | ',' | '.' | '/' | '-')) {
        text.to_string()
    } else {
        sh_quote(text)
    }
}

/// A remote path as text: always `/` (a Windows client builds paths with `\`).
pub fn rp(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

// ------------------------------------------------------------------ secrets

/// Where passwords and key passphrases are kept.
pub trait SecretStore: Send + Sync {
    fn get(&self, account: &str) -> Option<String>;
    fn set(&self, account: &str, secret: &str) -> Result<(), CommandError>;
    fn delete(&self, account: &str);
}

/// The system keychain (macOS Keychain, Windows Credential Manager).
pub struct KeychainStore;

impl KeychainStore {
    fn entry(account: &str) -> Result<keyring::Entry, CommandError> {
        keyring::Entry::new(KEYCHAIN_SERVICE, account)
            .map_err(|e| CommandError::other(tr!("无法使用系统钥匙串：{e}", e)))
    }
}

impl SecretStore for KeychainStore {
    fn get(&self, account: &str) -> Option<String> {
        Self::entry(account).ok()?.get_password().ok()
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), CommandError> {
        Self::entry(account)?
            .set_password(secret)
            .map_err(|e| CommandError::other(tr!("无法写入系统钥匙串：{e}", e)))
    }

    fn delete(&self, account: &str) {
        if let Ok(entry) = Self::entry(account) {
            let _ = entry.delete_credential();
        }
    }
}

/// Secrets in memory only (tests).
#[derive(Default)]
pub struct MemoryStore {
    map: Mutex<HashMap<String, String>>,
}

impl SecretStore for MemoryStore {
    fn get(&self, account: &str) -> Option<String> {
        self.map.lock().ok()?.get(account).cloned()
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), CommandError> {
        if let Ok(mut m) = self.map.lock() {
            m.insert(account.to_string(), secret.to_string());
        }
        Ok(())
    }

    fn delete(&self, account: &str) {
        if let Ok(mut m) = self.map.lock() {
            m.remove(account);
        }
    }
}

static STORE: Mutex<Option<Arc<dyn SecretStore>>> = Mutex::new(None);

/// The secret store in use. Tests never reach the real keychain: they get memory.
pub fn secret_store() -> Arc<dyn SecretStore> {
    let mut guard = STORE.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .get_or_insert_with(|| store_for(std::env::var("OPENSVN_KEYRING").ok().as_deref()))
        .clone()
}

/// `OPENSVN_KEYRING=memory` keeps secrets in memory (end-to-end tests only); anything else is the system keychain.
pub fn store_for(setting: Option<&str>) -> Arc<dyn SecretStore> {
    if cfg!(test) || setting == Some("memory") {
        Arc::new(MemoryStore::default())
    } else {
        Arc::new(KeychainStore)
    }
}

pub fn set_secret_store(store: Arc<dyn SecretStore>) {
    *STORE.lock().unwrap_or_else(|e| e.into_inner()) = Some(store);
}

// ------------------------------------------------------------------ known hosts

pub const KNOWN_HOSTS_FILE: &str = "known_hosts.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct KnownHost {
    host: String,
    port: u16,
    algo: String,
    sha256: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct KnownHostsFile {
    #[serde(default)]
    hosts: Vec<KnownHost>,
}

fn read_known(dir: &Path) -> KnownHostsFile {
    std::fs::read_to_string(dir.join(KNOWN_HOSTS_FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn known_fingerprint(dir: &Path, host: &str, port: u16) -> Option<Fingerprint> {
    let host = host.to_ascii_lowercase();
    read_known(dir)
        .hosts
        .into_iter()
        .find(|k| k.host == host && k.port == port)
        .map(|k| Fingerprint { algo: k.algo, sha256: k.sha256 })
}

/// Trust a host key (replaces what was trusted for that host and port). OpenSvn's own list;
/// `~/.ssh/known_hosts` is not touched.
pub fn trust_host(dir: &Path, host: &str, port: u16, fp: &Fingerprint) -> Result<(), CommandError> {
    let host = host.trim().to_ascii_lowercase();
    if host.is_empty() || fp.sha256.trim().is_empty() || fp.algo.trim().is_empty() {
        return Err(CommandError::other(tr!("指纹信息不完整")));
    }
    let mut file = read_known(dir);
    file.hosts.retain(|k| !(k.host == host && k.port == port));
    file.hosts.push(KnownHost { host, port, algo: fp.algo.clone(), sha256: fp.sha256.clone() });
    std::fs::create_dir_all(dir).map_err(|e| CommandError::other(tr!("无法创建配置目录：{e}", e)))?;
    let text = serde_json::to_string_pretty(&file).map_err(|e| CommandError::other(e.to_string()))?;
    let tmp = dir.join(format!("{KNOWN_HOSTS_FILE}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| CommandError::other(tr!("无法保存信任的主机：{e}", e)))?;
    std::fs::rename(&tmp, dir.join(KNOWN_HOSTS_FILE)).map_err(|e| CommandError::other(tr!("无法保存信任的主机：{e}", e)))
}

fn algo_label(algo: &Algorithm) -> String {
    match algo.as_str() {
        "ssh-ed25519" => "ED25519".into(),
        "ssh-rsa" => "RSA".into(),
        "ssh-dss" => "DSA".into(),
        s if s.starts_with("ecdsa-") => "ECDSA".into(),
        s if s.starts_with("sk-ssh-ed25519") => "ED25519-SK".into(),
        s if s.starts_with("sk-ecdsa") => "ECDSA-SK".into(),
        other => other.to_ascii_uppercase(),
    }
}

fn fingerprint_of(key: &PublicKeyOrCertificate) -> Fingerprint {
    let (algo, data) = match key {
        PublicKeyOrCertificate::PublicKey { key, .. } => (key.algorithm(), key.key_data().clone()),
        PublicKeyOrCertificate::Certificate(cert) => (cert.public_key().algorithm(), cert.public_key().clone()),
    };
    let text = data.fingerprint(HashAlg::Sha256).to_string();
    Fingerprint { algo: algo_label(&algo), sha256: text.strip_prefix("SHA256:").unwrap_or(&text).to_string() }
}

// ------------------------------------------------------------------ the runtime

fn rt() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("opensvn-ssh")
            .enable_all()
            .build()
            .expect("ssh runtime");
        rt.spawn(async {
            loop {
                tokio::time::sleep(Duration::from_secs(30)).await;
                reap_idle(IDLE_CLOSE).await;
            }
        });
        rt
    })
}

/// Run a future on the SSH runtime from a blocking thread.
pub fn block<F: Future>(f: F) -> F::Output {
    rt().block_on(f)
}

// ------------------------------------------------------------------ connection

/// How to reach a node. Debug is written by hand: the secret must never print.
#[derive(Clone)]
pub struct SshParams {
    pub node_id: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    /// `key` or `password`
    pub auth: String,
    pub key_path: String,
    /// A key passphrase or the password given directly (a draft being probed).
    pub secret: Option<String>,
    /// Read the secret from the keychain when none is given.
    pub secret_from_store: bool,
    /// Where `known_hosts.json` lives.
    pub config_dir: PathBuf,
}

impl std::fmt::Debug for SshParams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SshParams({}@{}:{})", self.user, self.host, self.port)
    }
}

impl SshParams {
    pub fn from_config(cfg: &NodeConfig, config_dir: &Path) -> SshParams {
        SshParams {
            node_id: cfg.id.clone(),
            host: cfg.host.clone(),
            port: cfg.ssh_port,
            user: cfg.user.clone(),
            auth: cfg.auth.clone(),
            key_path: cfg.key_path.clone(),
            secret: None,
            secret_from_store: true,
            config_dir: config_dir.to_path_buf(),
        }
    }

    /// What identifies the connection: a change here means a new connection.
    fn pool_key(&self) -> String {
        format!("{}|{}|{}|{}|{}", self.host, self.port, self.user, self.auth, self.key_path)
    }

    fn secret(&self) -> Option<String> {
        self.secret.clone().or_else(|| if self.secret_from_store { secret_store().get(&self.node_id) } else { None })
    }
}

enum HostCheck {
    Pending,
    Trusted,
    Unknown(Fingerprint),
    Changed { old: Fingerprint, new: Fingerprint },
}

pub struct Client {
    known: Option<Fingerprint>,
    seen: Arc<Mutex<Option<Fingerprint>>>,
    check: Arc<Mutex<HostCheck>>,
}

impl Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let fp = fingerprint_of(key);
        if let Ok(mut seen) = self.seen.lock() {
            *seen = Some(fp.clone());
        }
        let (state, accept) = match &self.known {
            Some(known) if *known == fp => (HostCheck::Trusted, true),
            Some(known) => (HostCheck::Changed { old: known.clone(), new: fp }, false),
            None => (HostCheck::Unknown(fp), false),
        };
        if let Ok(mut check) = self.check.lock() {
            *check = state;
        }
        // Refusing here ends the handshake: nothing is sent to an untrusted server.
        Ok(accept)
    }
}

/// What the transport step found out about the host key.
pub struct Transport {
    pub handle: Handle<Client>,
    pub fingerprint: Fingerprint,
}

/// A refused handshake: the host key problem, or why the server could not be reached.
pub enum ConnectFailure {
    Error(Box<CommandError>),
    /// The host key is not trusted (unknown or changed); the error is ready to return.
    HostKey { error: Box<CommandError>, fingerprint: Fingerprint },
}

impl ConnectFailure {
    pub fn into_error(self) -> CommandError {
        match self {
            ConnectFailure::Error(e) | ConnectFailure::HostKey { error: e, .. } => *e,
        }
    }
}

fn unreachable_error(reason: impl std::fmt::Display) -> CommandError {
    CommandError::with_kind(ErrorKind::SshUnreachable, tr!("连不上服务器：{reason}", reason))
}

pub fn host_unknown_error(host: &str, fp: &Fingerprint) -> CommandError {
    CommandError::with_kind(ErrorKind::SshHostUnknown, tr!("第一次连接 {host}，需要先确认它的指纹", host))
        .with_remote(|r| r.fingerprint = Some(fp.clone()))
}

pub fn host_changed_error(host: &str, old: &Fingerprint, new: &Fingerprint) -> CommandError {
    CommandError::with_kind(
        ErrorKind::SshHostChanged,
        tr!("{host} 的主机指纹和之前信任的不一样。可能是服务器重装了，也可能有人冒充，已停止连接，没有尝试登录。", host),
    )
    .with_remote(|r| {
        r.fingerprint = Some(new.clone());
        r.old_fingerprint = Some(old.clone());
    })
}

/// TCP connect and key exchange. The host key is checked inside; no authentication happens here.
pub async fn connect_transport(params: &SshParams) -> Result<Transport, ConnectFailure> {
    let config = Arc::new(client::Config {
        keepalive_interval: Some(Duration::from_secs(30)),
        keepalive_max: 3,
        nodelay: true,
        ..Default::default()
    });
    let seen = Arc::new(Mutex::new(None));
    let check = Arc::new(Mutex::new(HostCheck::Pending));
    let handler = Client {
        known: known_fingerprint(&params.config_dir, &params.host, params.port),
        seen: seen.clone(),
        check: check.clone(),
    };
    let result = tokio::time::timeout(
        CONNECT_TIMEOUT,
        client::connect(config, (params.host.as_str(), params.port), handler),
    )
    .await;
    let state = std::mem::replace(&mut *check.lock().unwrap_or_else(|e| e.into_inner()), HostCheck::Pending);
    match state {
        HostCheck::Unknown(fp) => {
            return Err(ConnectFailure::HostKey { error: Box::new(host_unknown_error(&params.host, &fp)), fingerprint: fp })
        }
        HostCheck::Changed { old, new } => {
            return Err(ConnectFailure::HostKey { error: Box::new(host_changed_error(&params.host, &old, &new)), fingerprint: new })
        }
        _ => {}
    }
    match result {
        Err(_) => Err(ConnectFailure::Error(Box::new(unreachable_error(tr!("连接超时（10 秒没有回应）"))))),
        Ok(Err(e)) => Err(ConnectFailure::Error(Box::new(unreachable_error(e)))),
        Ok(Ok(handle)) => {
            let fingerprint = seen
                .lock()
                .ok()
                .and_then(|s| s.clone())
                .ok_or_else(|| ConnectFailure::Error(Box::new(unreachable_error(tr!("没有收到服务器的主机密钥")))))?;
            Ok(Transport { handle, fingerprint })
        }
    }
}

fn auth_failed(message: impl Into<String>) -> CommandError {
    CommandError::with_kind(ErrorKind::SshAuthFailed, message)
}

/// Log in. Messages never contain the secret.
pub async fn authenticate(handle: &mut Handle<Client>, params: &SshParams) -> Result<(), CommandError> {
    let secret = params.secret().filter(|s| !s.is_empty());
    let accepted = if params.auth == "password" {
        let Some(password) = secret else {
            return Err(auth_failed(tr!("没有保存这个节点的登录密码，请在节点设置里填写")));
        };
        handle
            .authenticate_password(params.user.clone(), password)
            .await
            .map_err(unreachable_error)?
            .success()
    } else {
        let path = expand_home(&params.key_path);
        if !Path::new(&path).is_file() {
            return Err(auth_failed(tr!("找不到密钥文件：{path}", path)));
        }
        let key = russh::keys::load_secret_key(&path, secret.as_deref()).map_err(|_| {
            if secret.is_some() {
                auth_failed(tr!("密钥口令不对，或这种密钥格式暂不支持"))
            } else {
                auth_failed(tr!("这把密钥有口令，请在节点设置里填写密钥口令；也可能是密钥格式暂不支持"))
            }
        })?;
        let hash = handle.best_supported_rsa_hash().await.ok().flatten().flatten();
        handle
            .authenticate_publickey(params.user.clone(), PrivateKeyWithHashAlg::new(Arc::new(key), hash))
            .await
            .map_err(unreachable_error)?
            .success()
    };
    if accepted {
        Ok(())
    } else if params.auth == "password" {
        Err(auth_failed(tr!("服务器拒绝了登录：用户名或密码不对")))
    } else {
        Err(auth_failed(tr!("服务器拒绝了登录：这把密钥没有授权给该用户，或密钥口令不对")))
    }
}

// ------------------------------------------------------------------ the pool

/// A pooled connection. `in_use` counts the commands running on it: it is never idle then.
struct Entry {
    key: String,
    handle: Arc<Handle<Client>>,
    in_use: Arc<AtomicUsize>,
    last_used: Arc<Mutex<Instant>>,
}

impl Entry {
    fn new(key: String, handle: Handle<Client>) -> Entry {
        Entry { key, handle: Arc::new(handle), in_use: Arc::new(AtomicUsize::new(0)), last_used: Arc::new(Mutex::new(Instant::now())) }
    }

    fn lease(&self) -> Lease {
        self.in_use.fetch_add(1, Ordering::SeqCst);
        Lease { handle: self.handle.clone(), in_use: self.in_use.clone(), last_used: self.last_used.clone() }
    }

    fn idle_for(&self) -> Option<Duration> {
        (self.in_use.load(Ordering::SeqCst) == 0).then(|| self.last_used.lock().map(|t| t.elapsed()).unwrap_or_default())
    }
}

/// One command's hold on a connection.
struct Lease {
    handle: Arc<Handle<Client>>,
    in_use: Arc<AtomicUsize>,
    last_used: Arc<Mutex<Instant>>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        if let Ok(mut t) = self.last_used.lock() {
            *t = Instant::now();
        }
        self.in_use.fetch_sub(1, Ordering::SeqCst);
    }
}

type Slot = Arc<tokio::sync::Mutex<Option<Entry>>>;

static POOL: Mutex<Option<HashMap<String, Slot>>> = Mutex::new(None);

fn slot_for(node_id: &str) -> Slot {
    let mut guard = POOL.lock().unwrap_or_else(|e| e.into_inner());
    guard.get_or_insert_with(HashMap::new).entry(node_id.to_string()).or_default().clone()
}

/// Close the connection of a node (settings changed, node removed).
pub fn drop_connection(node_id: &str) {
    let slot = slot_for(node_id);
    block(async move {
        if let Some(entry) = slot.lock().await.take() {
            let _ = entry.handle.disconnect(russh::Disconnect::ByApplication, "", "en").await;
        }
    });
}

async fn reap_slot(slot: &Slot, max: Duration) {
    let Ok(mut guard) = slot.try_lock() else { return };
    if guard.as_ref().and_then(Entry::idle_for).map(|idle| idle >= max).unwrap_or(false) {
        if let Some(entry) = guard.take() {
            let _ = entry.handle.disconnect(russh::Disconnect::ByApplication, "", "en").await;
        }
    }
}

/// Close connections that have had no command running for `max` (the pool does this every 30 seconds).
pub async fn reap_idle(max: Duration) {
    let slots: Vec<Slot> = POOL.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|m| m.values().cloned().collect()).unwrap_or_default();
    for slot in slots {
        reap_slot(&slot, max).await;
    }
}

/// `reap_idle` for one node.
pub async fn reap_idle_node(node_id: &str, max: Duration) {
    reap_slot(&slot_for(node_id), max).await;
}

/// Does the node hold an open connection right now?
pub fn is_connected(node_id: &str) -> bool {
    let slot = slot_for(node_id);
    // A slot that is busy connecting is in use, so it is connected or about to be.
    let connected = match slot.try_lock() {
        Ok(guard) => guard.as_ref().map(|e| !e.handle.is_closed()).unwrap_or(false),
        Err(_) => true,
    };
    connected
}

/// Put an authenticated session in the pool (the probe does this so the checks that follow reuse it).
pub async fn install_session(params: &SshParams, handle: Handle<Client>) {
    let slot = slot_for(&params.node_id);
    *slot.lock().await = Some(Entry::new(params.pool_key(), handle));
}

async fn session(params: &SshParams, fresh: bool) -> Result<Lease, CommandError> {
    let slot = slot_for(&params.node_id);
    let mut guard = slot.lock().await;
    if !fresh {
        if let Some(entry) = guard.as_ref() {
            if entry.key == params.pool_key() && !entry.handle.is_closed() {
                return Ok(entry.lease());
            }
        }
    }
    *guard = None;
    let mut transport = connect_transport(params).await.map_err(ConnectFailure::into_error)?;
    authenticate(&mut transport.handle, params).await?;
    let entry = Entry::new(params.pool_key(), transport.handle);
    let lease = entry.lease();
    *guard = Some(entry);
    Ok(lease)
}

// ------------------------------------------------------------------ running commands

/// What a remote command printed, bytes as they came.
pub struct RawOutput {
    pub status: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

async fn exec_once(
    handle: &Handle<Client>,
    command: &str,
    stdin: Option<&[u8]>,
    timeout: Duration,
    on_line: &mut dyn FnMut(&str),
) -> Result<RawOutput, CommandError> {
    let mut channel = handle.channel_open_session().await.map_err(unreachable_error)?;
    channel.exec(true, command.as_bytes().to_vec()).await.map_err(unreachable_error)?;
    if let Some(data) = stdin {
        channel.data(data).await.map_err(unreachable_error)?;
    }
    channel.eof().await.map_err(unreachable_error)?;
    let mut stdout: Vec<u8> = Vec::new();
    let mut stderr: Vec<u8> = Vec::new();
    let mut pending: Vec<u8> = Vec::new();
    let mut status: Option<i32> = None;
    let work = async {
        while let Some(msg) = channel.wait().await {
            match msg {
                russh::ChannelMsg::Data { data } => {
                    stdout.extend_from_slice(&data);
                    pending.extend_from_slice(&data);
                    while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
                        let raw: Vec<u8> = pending.drain(..=pos).collect();
                        let line = String::from_utf8_lossy(&raw[..raw.len() - 1]).trim_end_matches('\r').to_string();
                        on_line(&line);
                    }
                }
                russh::ChannelMsg::ExtendedData { data, .. } => stderr.extend_from_slice(&data),
                russh::ChannelMsg::ExitStatus { exit_status } => status = Some(exit_status as i32),
                russh::ChannelMsg::ExitSignal { .. } => status = status.or(Some(-1)),
                russh::ChannelMsg::Close => break,
                _ => {}
            }
        }
    };
    if tokio::time::timeout(timeout, work).await.is_err() {
        let _ = channel.close().await;
        return Err(CommandError::with_kind(ErrorKind::Timeout, tr!("远程命令运行超时")));
    }
    if !pending.is_empty() {
        on_line(String::from_utf8_lossy(&pending).trim_end_matches('\r'));
    }
    Ok(RawOutput { status: status.unwrap_or(-1), stdout, stderr })
}

/// Run a command line through `sh -c` on the node. A dropped connection is reopened once.
pub async fn exec_raw(
    params: &SshParams,
    command: &str,
    stdin: Option<&[u8]>,
    timeout: Duration,
    on_line: &mut dyn FnMut(&str),
) -> Result<RawOutput, CommandError> {
    let wrapped = format!("sh -c {}", sh_quote(command));
    for attempt in 0..2 {
        let lease = session(params, attempt == 1).await?;
        match exec_once(&lease.handle, &wrapped, stdin, timeout, on_line).await {
            Ok(out) => return Ok(out),
            Err(e) if e.kind == ErrorKind::SshUnreachable && attempt == 0 => continue,
            Err(e) => return Err(e),
        }
    }
    Err(unreachable_error(tr!("连接已断开")))
}

/// Marks the first line a cancellable command prints: the process id to end.
const PID_MARK: &str = "OPENSVN-PID ";
/// How long a terminated process gets before it is killed outright.
const KILL_GRACE: Duration = Duration::from_secs(5);

/// Like `exec_once`, but `cancel` ends the process on the server: closing the channel alone
/// would leave it running. `command` must print `PID_MARK<pid>` first and `exec` the program.
async fn exec_cancellable(
    params: &SshParams,
    command: &str,
    timeout: Duration,
    cancel: &AtomicBool,
    on_line: &mut dyn FnMut(&str),
) -> Result<RawOutput, CommandError> {
    let lease = session(params, false).await?;
    let mut channel = lease.handle.channel_open_session().await.map_err(unreachable_error)?;
    let wrapped = format!("sh -c {}", sh_quote(command));
    channel.exec(true, wrapped.into_bytes()).await.map_err(unreachable_error)?;
    channel.eof().await.map_err(unreachable_error)?;
    let (mut stdout, mut stderr, mut pending) = (Vec::new(), Vec::new(), Vec::new());
    let mut status: Option<i32> = None;
    let mut pid: Option<u32> = None;
    // When the process was told to stop, and whether `kill -9` followed.
    let mut stopping: Option<(Instant, bool)> = None;
    let started = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    loop {
        tokio::select! {
            msg = channel.wait() => match msg {
                Some(russh::ChannelMsg::Data { data }) => {
                    pending.extend_from_slice(&data);
                    while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
                        let raw: Vec<u8> = pending.drain(..=pos).collect();
                        let line = String::from_utf8_lossy(&raw[..raw.len() - 1]).trim_end_matches('\r').to_string();
                        match line.strip_prefix(PID_MARK).filter(|_| pid.is_none()) {
                            Some(n) => pid = n.trim().parse().ok(),
                            None => {
                                stdout.extend_from_slice(&raw);
                                on_line(&line);
                            }
                        }
                    }
                }
                Some(russh::ChannelMsg::ExtendedData { data, .. }) => stderr.extend_from_slice(&data),
                Some(russh::ChannelMsg::ExitStatus { exit_status }) => status = Some(exit_status as i32),
                Some(russh::ChannelMsg::ExitSignal { .. }) => status = status.or(Some(-1)),
                Some(russh::ChannelMsg::Close) | None => break,
                _ => {}
            },
            _ = tick.tick() => {
                let timed_out = started.elapsed() > timeout;
                if !timed_out && !cancel.load(Ordering::SeqCst) {
                    continue;
                }
                let signal = match stopping {
                    None => "TERM",
                    Some((at, false)) if at.elapsed() > KILL_GRACE => "KILL",
                    Some((at, true)) if at.elapsed() > KILL_GRACE => break,
                    Some(_) => continue,
                };
                if let Some(pid) = pid {
                    let kill = format!("sh -c {}", sh_quote(&format!("kill -{signal} {pid}")));
                    let _ = exec_once(&lease.handle, &kill, None, Duration::from_secs(10), &mut |_| {}).await;
                    stopping = Some((Instant::now(), signal == "KILL"));
                }
            }
        }
    }
    if cancel.load(Ordering::SeqCst) {
        return Err(super::node::cancelled_error());
    }
    if stopping.is_some() {
        return Err(CommandError::with_kind(ErrorKind::Timeout, tr!("远程命令运行超时")));
    }
    if !pending.is_empty() {
        stdout.extend_from_slice(&pending);
        on_line(String::from_utf8_lossy(&pending).trim_end_matches('\r'));
    }
    Ok(RawOutput { status: status.unwrap_or(-1), stdout, stderr })
}

/// Like `exec_cancellable`, but stdin and stdout are streamed and there is no time limit.
/// `command` must print `PID_MARK<pid>` to stderr first and `exec` the program.
async fn exec_stream(
    params: &SshParams,
    command: &str,
    io: Streams<'_>,
    cancel: &AtomicBool,
    on_line: &mut dyn FnMut(&str),
    on_bytes: &mut dyn FnMut(u64),
) -> Result<RunOutput, CommandError> {
    let lease = session(params, false).await?;
    let channel = lease.handle.channel_open_session().await.map_err(unreachable_error)?;
    let wrapped = format!("sh -c {}", sh_quote(command));
    channel.exec(true, wrapped.into_bytes()).await.map_err(unreachable_error)?;
    let (mut reader, writer) = channel.split();
    let Streams { input, mut output } = io;
    let sent = AtomicU64::new(0);
    let failed: Mutex<Option<String>> = Mutex::new(None);
    // Sending waits for the server's window, so reading goes on beside it.
    let send = async {
        if let Some(input) = input {
            let mut buf = vec![0u8; 32 * 1024];
            loop {
                match input.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        // The program ended early: its own message says why.
                        if writer.data_bytes(buf[..n].to_vec()).await.is_err() {
                            break;
                        }
                        sent.fetch_add(n as u64, Ordering::SeqCst);
                    }
                    Err(e) => {
                        *failed.lock().unwrap_or_else(|p| p.into_inner()) = Some(tr!("读取来源文件失败：{e}", e));
                        // No end of file: the program is killed instead of seeing a short input.
                        return;
                    }
                }
            }
        }
        let _ = writer.eof().await;
    };
    let kill = |signal: &'static str, pid: u32| {
        let handle = lease.handle.clone();
        async move {
            let line = format!("sh -c {}", sh_quote(&format!("kill -{signal} {pid}")));
            let _ = exec_once(&handle, &line, None, Duration::from_secs(10), &mut |_| {}).await;
        }
    };
    tokio::pin!(send);
    let mut killing: Option<std::pin::Pin<Box<dyn Future<Output = ()> + '_>>> = None;
    let mut send_done = false;
    let (mut said, mut pending_out, mut pending_err) = (Vec::new(), Vec::new(), Vec::new());
    let (mut status, mut pid, mut eof) = (None::<i32>, None::<u32>, false);
    let mut received = 0u64;
    let mut stopping: Option<(Instant, bool)> = None;
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    loop {
        tokio::select! {
            _ = &mut send, if !send_done => send_done = true,
            _ = async { if let Some(k) = killing.as_mut() { k.await } }, if killing.is_some() => killing = None,
            msg = reader.wait() => match msg {
                Some(russh::ChannelMsg::Data { data }) => match output.as_mut() {
                    Some(to) => {
                        let mut slot = failed.lock().unwrap_or_else(|p| p.into_inner());
                        if slot.is_none() {
                            match to.write_all(&data) {
                                Ok(()) => received += data.len() as u64,
                                Err(e) => *slot = Some(tr!("写入文件失败：{e}", e)),
                            }
                        }
                    }
                    None => {
                        pending_out.extend_from_slice(&data);
                        take_lines(&mut pending_out, &mut *on_line);
                    }
                },
                Some(russh::ChannelMsg::ExtendedData { data, .. }) => {
                    pending_err.extend_from_slice(&data);
                    take_lines(&mut pending_err, |line| match line.strip_prefix(PID_MARK).filter(|_| pid.is_none()) {
                        Some(n) => pid = n.trim().parse().ok(),
                        None => {
                            said.extend_from_slice(line.as_bytes());
                            said.push(b'\n');
                            on_line(line);
                        }
                    });
                    keep_tail(&mut said);
                }
                Some(russh::ChannelMsg::ExitStatus { exit_status }) => status = Some(exit_status as i32),
                Some(russh::ChannelMsg::ExitSignal { .. }) => status = status.or(Some(-1)),
                Some(russh::ChannelMsg::Eof) => eof = true,
                Some(russh::ChannelMsg::Close) | None => break,
                _ => {}
            },
            _ = tick.tick() => {
                on_bytes(received + sent.load(Ordering::SeqCst));
                if !cancel.load(Ordering::SeqCst) && failed.lock().map(|f| f.is_none()).unwrap_or(false) {
                    continue;
                }
                let signal = match stopping {
                    None => "TERM",
                    Some((at, false)) if at.elapsed() > KILL_GRACE => "KILL",
                    Some((at, true)) if at.elapsed() > KILL_GRACE => break,
                    Some(_) => continue,
                };
                if let Some(pid) = pid {
                    // Reading must not stop while the signal is sent.
                    killing = Some(Box::pin(kill(signal, pid)));
                    stopping = Some((Instant::now(), signal == "KILL"));
                }
            }
        }
        if eof && status.is_some() {
            break;
        }
    }
    on_bytes(received + sent.load(Ordering::SeqCst));
    if cancel.load(Ordering::SeqCst) {
        return Err(super::node::cancelled_error());
    }
    if let Some(e) = failed.lock().unwrap_or_else(|p| p.into_inner()).take() {
        return Err(CommandError::other(e));
    }
    if let Some(to) = output {
        to.flush().map_err(|e| CommandError::other(tr!("写入文件失败：{e}", e)))?;
    }
    said.extend_from_slice(&pending_err);
    let Some(status) = status else { return Err(unreachable_error(tr!("传输过程中连接断开"))) };
    Ok(RunOutput { status, stdout: String::new(), stderr: String::from_utf8_lossy(&said).into_owned() })
}

// ------------------------------------------------------------------ SshNode

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn random_hex() -> String {
    let mut bytes = [0u8; 6];
    let _ = getrandom::fill(&mut bytes);
    format!("{}{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>(), TEMP_COUNTER.fetch_add(1, Ordering::SeqCst))
}

/// Files the business code already backs up itself (or that are our own scratch files).
fn skip_backup(name: &str) -> bool {
    matches!(name, "authz" | "passwd") || name.starts_with('.') || name.contains("opensvn-") || name.ends_with(".json")
}

/// A remote Linux / Unix machine reached over SSH.
pub struct SshNode {
    id: String,
    params: SshParams,
    tools_dir: String,
    locale: OnceLock<&'static str>,
}

impl SshNode {
    pub fn new(cfg: &NodeConfig, config_dir: &Path) -> SshNode {
        SshNode {
            id: cfg.id.clone(),
            params: SshParams::from_config(cfg, config_dir),
            tools_dir: cfg.tools_dir.clone(),
            locale: OnceLock::new(),
        }
    }

    pub fn with_params(params: SshParams, tools_dir: &str) -> SshNode {
        SshNode { id: params.node_id.clone(), params, tools_dir: tools_dir.to_string(), locale: OnceLock::new() }
    }

    pub fn params(&self) -> &SshParams {
        &self.params
    }

    pub fn user(&self) -> &str {
        &self.params.user
    }

    /// Open (or check) the connection now, so failures show up as proper errors.
    pub fn ensure_connected(&self) -> NodeResult<()> {
        // A real command: a connection the server closed meanwhile is noticed and replaced here.
        let out = self.sh_timeout("true", Duration::from_secs(30))?;
        if out.success() {
            Ok(())
        } else {
            Err(CommandError::other(tr!("服务器上无法运行命令：{error}", error = out.failure_text())))
        }
    }

    /// Run a shell command line; both streams as text.
    pub fn sh(&self, command: &str) -> NodeResult<RunOutput> {
        self.sh_timeout(command, super::node::RUN_TIMEOUT)
    }

    pub fn sh_timeout(&self, command: &str, timeout: Duration) -> NodeResult<RunOutput> {
        let raw = self.raw(command, None, timeout, &mut |_| {})?;
        Ok(RunOutput {
            status: raw.status,
            stdout: String::from_utf8_lossy(&raw.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&raw.stderr).into_owned(),
        })
    }

    fn raw(&self, command: &str, stdin: Option<&[u8]>, timeout: Duration, on_line: &mut dyn FnMut(&str)) -> NodeResult<RawOutput> {
        block(exec_raw(&self.params, command, stdin, timeout, on_line))
    }

    fn locale(&self) -> &'static str {
        self.locale.get_or_init(|| {
            match self.sh("uname -s") {
                Ok(o) if o.stdout.trim() == "Darwin" => "en_US.UTF-8",
                _ => "C.UTF-8",
            }
        })
    }

    /// The error for a failed file command: no permission, or the command's own words.
    fn fail(&self, what: &str, path: &str, out: &RunOutput, write: bool) -> CommandError {
        let text = out.failure_text();
        if text.contains("Permission denied") || text.contains("Operation not permitted") || text.contains("Read-only file system") {
            return self.permission_error(path, write);
        }
        CommandError::other(tr!("{what}：{path}（{value}）", what, path, value = if text.is_empty() { tr!("退出码 {status}", status = out.status) } else { text }))
    }

    /// `remote_permission`: which path, and the command to run by hand (never run here).
    pub fn permission_error(&self, path: &str, write: bool) -> CommandError {
        // For a file that does not exist yet the directory is what lacks the permission.
        let probe = format!(
            "p={q}; [ -e \"$p\" ] || p=$(dirname \"$p\"); (stat -c '%U:%G' \"$p\" 2>/dev/null || stat -f '%Su:%Sg' \"$p\" 2>/dev/null); echo \"$p\"",
            q = sh_quote(path)
        );
        let mut target = path.to_string();
        let mut group = String::new();
        if let Ok(o) = self.sh(&probe) {
            let mut lines = o.stdout.lines();
            if let (Some(ownership), Some(p)) = (lines.next(), lines.next()) {
                group = ownership.split(':').nth(1).unwrap_or("").to_string();
                target = p.to_string();
            }
        }
        let user = self.user();
        let verb = if write { tr!("写入") } else { tr!("读取") };
        let (command, note) = if group == "svn" {
            (
                format!("sudo usermod -aG svn {}", sh_arg(user)),
                tr!("加入 svn 组后，需要重新登录服务器才生效；还要确认这个组对目录有写权限。OpenSvn 不会替你执行 sudo。"),
            )
        } else if write {
            (format!("sudo chown {} {}", sh_arg(user), sh_arg(&target)), tr!("需要在服务器上用管理员权限执行，OpenSvn 不会替你执行 sudo。"))
        } else {
            (format!("sudo chmod o+rX {}", sh_arg(&target)), tr!("需要在服务器上用管理员权限执行，OpenSvn 不会替你执行 sudo。"))
        };
        CommandError::with_kind(ErrorKind::RemotePermission, tr!("{user} 没有权限{verb}：{target}", user, verb, target))
            .with_remote(|r| {
                r.path = Some(target.clone());
                r.fix_command = Some(command);
                r.fix_note = Some(note);
            })
    }

    /// `rm -rf` and friends never get a path that is empty, `/` or a top-level directory.
    fn safe_to_remove(path: &str) -> bool {
        path.starts_with('/') && path.trim_matches('/').contains('/') && !path.contains("/../") && !path.ends_with("/..")
    }

    fn write_checked(&self, path: &Path, data: &[u8]) -> NodeResult<()> {
        let p = rp(path);
        let dir = p.rsplit_once('/').map(|(d, _)| if d.is_empty() { "/" } else { d }).unwrap_or(".").to_string();
        let name = p.rsplit('/').next().unwrap_or("").to_string();
        let existed = self.exists(path);
        // 1. keep a copy of what is there.
        if existed && !skip_backup(&name) {
            let backups = format!("{dir}/.opensvn-backups");
            let stamp = super::timeutil::stamp_local(super::timeutil::unix_now());
            let target = format!("{backups}/{name}.{stamp}-{}", random_hex());
            let cmd = format!("mkdir -p {} && cp -p {} {}", sh_quote(&backups), sh_quote(&p), sh_quote(&target));
            let out = self.sh(&cmd)?;
            if !out.success() {
                return Err(self.fail(&tr!("无法备份"), &p, &out, true));
            }
        }
        // 2. the content, through stdin, to a temporary file next to the target.
        let tmp = format!("{dir}/.{name}.opensvn-tmp-{}", random_hex());
        let cleanup = |node: &SshNode| {
            let _ = node.sh(&format!("rm -f {}", sh_quote(&tmp)));
        };
        let raw = self.raw(&format!("umask 077; cat > {}", sh_quote(&tmp)), Some(data), super::node::RUN_TIMEOUT, &mut |_| {})?;
        if raw.status != 0 {
            let out = RunOutput { status: raw.status, stdout: String::new(), stderr: String::from_utf8_lossy(&raw.stderr).into_owned() };
            cleanup(self);
            return Err(self.fail(&tr!("无法写入"), &p, &out, true));
        }
        // The temporary file must be complete before it replaces anything.
        let size = self.sh(&format!("wc -c < {}", sh_quote(&tmp)))?;
        if size.stdout.trim().parse::<usize>().ok() != Some(data.len()) {
            cleanup(self);
            return Err(CommandError::other(tr!("写到服务器上的临时文件不完整，没有改动：{p}", p)));
        }
        // 4. same inode, owner and mode when the file exists; a new file is moved into place.
        let replace = if existed {
            format!("cat {t} > {p} && rm -f {t}", t = sh_quote(&tmp), p = sh_quote(&p))
        } else {
            format!("chmod 644 {t} && mv {t} {p}", t = sh_quote(&tmp), p = sh_quote(&p))
        };
        let out = self.sh(&replace)?;
        if !out.success() {
            cleanup(self);
            return Err(self.fail(&tr!("无法写入"), &p, &out, true));
        }
        // 5. read it back.
        if self.read(path)? != data {
            return Err(CommandError::other(tr!("写入后重新读取的内容和预期不一致：{p}", p)));
        }
        Ok(())
    }
}

impl Node for SshNode {
    fn id(&self) -> &str {
        &self.id
    }

    fn platform(&self) -> &'static str {
        "unix"
    }

    fn is_local(&self) -> bool {
        false
    }

    fn find_tool_path(&self, name: &str) -> Option<String> {
        let mut dirs: Vec<String> = Vec::new();
        if !self.tools_dir.is_empty() {
            dirs.push(sh_quote(&self.tools_dir));
        }
        let script = format!(
            "t={name}; for d in {dirs} /usr/bin /usr/local/bin /opt/*/bin; do if [ -x \"$d/$t\" ]; then echo \"$d/$t\"; exit 0; fi; done; command -v \"$t\" 2>/dev/null",
            name = sh_quote(name),
            dirs = dirs.join(" ")
        );
        let out = self.sh(&script).ok()?;
        let path = out.stdout.lines().next()?.trim().to_string();
        (out.success() && path.starts_with('/')).then_some(path)
    }

    fn missing_tool_error(&self, name: &str) -> CommandError {
        super::remote::missing_tool_error(self, name)
    }

    fn exists(&self, path: &Path) -> bool {
        self.sh(&format!("test -e {}", sh_quote(&rp(path)))).map(|o| o.success()).unwrap_or(false)
    }

    fn is_dir(&self, path: &Path) -> bool {
        self.sh(&format!("test -d {}", sh_quote(&rp(path)))).map(|o| o.success()).unwrap_or(false)
    }

    fn read(&self, path: &Path) -> NodeResult<Vec<u8>> {
        let p = rp(path);
        let raw = self.raw(&format!("cat {}", sh_quote(&p)), None, super::node::RUN_TIMEOUT, &mut |_| {})?;
        if raw.status != 0 {
            let out = RunOutput { status: raw.status, stdout: String::new(), stderr: String::from_utf8_lossy(&raw.stderr).into_owned() };
            return Err(self.fail(&tr!("无法读取"), &p, &out, false));
        }
        Ok(raw.stdout)
    }

    fn write_atomic(&self, path: &Path, data: &[u8]) -> NodeResult<()> {
        self.write_checked(path, data)
    }

    fn list_dir(&self, path: &Path) -> NodeResult<Vec<DirEntry>> {
        let p = rp(path);
        let out = self.sh(&format!("ls -1Ap {}", sh_quote(&p)))?;
        if !out.success() {
            return Err(self.fail(&tr!("无法读取目录"), &p, &out, false));
        }
        let mut entries: Vec<DirEntry> = out
            .stdout
            .lines()
            .filter(|l| !l.is_empty())
            .map(|l| match l.strip_suffix('/') {
                Some(name) => DirEntry { name: name.to_string(), is_dir: true },
                None => DirEntry { name: l.to_string(), is_dir: false },
            })
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    fn mkdir_all(&self, path: &Path) -> NodeResult<()> {
        let p = rp(path);
        let out = self.sh(&format!("mkdir -p {}", sh_quote(&p)))?;
        if out.success() {
            Ok(())
        } else {
            Err(self.fail(&tr!("无法创建目录"), &p, &out, true))
        }
    }

    fn remove_file(&self, path: &Path) -> NodeResult<()> {
        let p = rp(path);
        let out = self.sh(&format!("rm {}", sh_quote(&p)))?;
        if out.success() {
            Ok(())
        } else {
            Err(self.fail(&tr!("无法删除"), &p, &out, true))
        }
    }

    fn remove_dir_all(&self, path: &Path) -> NodeResult<()> {
        let p = rp(path);
        if !Self::safe_to_remove(&p) {
            return Err(CommandError::other(tr!("拒绝删除这个路径：{p}", p)));
        }
        let out = self.sh(&format!("rm -rf {}", sh_quote(&p)))?;
        if out.success() {
            Ok(())
        } else {
            Err(self.fail(&tr!("无法删除"), &p, &out, true))
        }
    }

    fn rename(&self, from: &Path, to: &Path) -> NodeResult<()> {
        let (f, t) = (rp(from), rp(to));
        let out = self.sh(&format!("mv {} {}", sh_quote(&f), sh_quote(&t)))?;
        if out.success() {
            Ok(())
        } else {
            Err(self.fail(&tr!("无法移动"), &f, &out, true))
        }
    }

    fn replace(&self, from: &Path, to: &Path) -> NodeResult<()> {
        let (f, t) = (rp(from), rp(to));
        if !self.exists(to) {
            return self.rename(from, to);
        }
        let out = self.sh(&format!("cat {f} > {t} && cmp -s {f} {t} && rm -f {f}", f = sh_quote(&f), t = sh_quote(&t)))?;
        if out.success() {
            Ok(())
        } else {
            Err(self.fail(&tr!("无法写入"), &t, &out, true))
        }
    }

    fn copy_file(&self, from: &Path, to: &Path) -> NodeResult<()> {
        let (f, t) = (rp(from), rp(to));
        let out = self.sh(&format!("cp -p {} {}", sh_quote(&f), sh_quote(&t)))?;
        if out.success() {
            Ok(())
        } else {
            Err(self.fail(&tr!("无法复制"), &f, &out, true))
        }
    }

    fn set_executable(&self, path: &Path) -> NodeResult<()> {
        self.set_mode(path, 0o755)
    }

    fn file_mode(&self, path: &Path) -> Option<u32> {
        let p = sh_quote(&rp(path));
        let out = self.sh(&format!("stat -c %a {p} 2>/dev/null || stat -f %Lp {p}")).ok()?;
        if !out.success() {
            return None;
        }
        u32::from_str_radix(out.stdout.trim(), 8).ok()
    }

    fn set_mode(&self, path: &Path, mode: u32) -> NodeResult<()> {
        let p = rp(path);
        let out = self.sh(&format!("chmod {:o} {}", mode & 0o7777, sh_quote(&p)))?;
        if out.success() {
            Ok(())
        } else {
            Err(self.fail(&tr!("无法设置权限"), &p, &out, true))
        }
    }

    fn set_private(&self, path: &Path) -> NodeResult<()> {
        self.set_mode(path, 0o600)
    }

    fn dir_size(&self, path: &Path) -> u64 {
        let Ok(out) = self.sh(&format!("du -sk {}", sh_quote(&rp(path)))) else { return 0 };
        out.stdout.split_whitespace().next().and_then(|n| n.parse::<u64>().ok()).map(|kb| kb * 1024).unwrap_or(0)
    }

    fn trash(&self, path: &Path) -> NodeResult<()> {
        Err(CommandError::other(tr!("服务器没有废纸篓，不能移到废纸篓：{value}", value = rp(path))))
    }

    fn run(
        &self,
        program: &Path,
        args: &[String],
        stdin: Option<&[u8]>,
        timeout: Duration,
        on_line: &mut dyn FnMut(&str),
    ) -> NodeResult<RunOutput> {
        let command = format!("LC_ALL={} {}", self.locale(), command_line(program, args));
        let raw = self.raw(&command, stdin, timeout, on_line)?;
        Ok(RunOutput {
            status: raw.status,
            stdout: String::from_utf8_lossy(&raw.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&raw.stderr).into_owned(),
        })
    }

    fn run_cancellable(
        &self,
        program: &Path,
        args: &[String],
        timeout: Duration,
        cancel: &AtomicBool,
        on_line: &mut dyn FnMut(&str),
    ) -> NodeResult<RunOutput> {
        if cancel.load(Ordering::SeqCst) {
            return Err(super::node::cancelled_error());
        }
        let command = format!("echo \"{PID_MARK}$$\"; LC_ALL={} exec {}", self.locale(), command_line(program, args));
        let raw = block(exec_cancellable(&self.params, &command, timeout, cancel, on_line))?;
        Ok(RunOutput {
            status: raw.status,
            stdout: String::from_utf8_lossy(&raw.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&raw.stderr).into_owned(),
        })
    }

    fn run_stream(
        &self,
        program: &Path,
        args: &[String],
        io: Streams,
        cancel: &AtomicBool,
        on_line: &mut dyn FnMut(&str),
        on_bytes: &mut dyn FnMut(u64),
    ) -> NodeResult<RunOutput> {
        if cancel.load(Ordering::SeqCst) {
            return Err(super::node::cancelled_error());
        }
        let command = format!("echo \"{PID_MARK}$$\" >&2; LC_ALL={} exec {}", self.locale(), command_line(program, args));
        block(exec_stream(&self.params, &command, io, cancel, on_line, on_bytes))
    }
}

/// The program and its arguments, quoted for the remote shell.
fn command_line(program: &Path, args: &[String]) -> String {
    let mut command = sh_quote(&rp(program));
    for a in args {
        command.push(' ');
        // A remote path built on a Windows computer has `\` in it.
        let arg = if cfg!(windows) && a.starts_with('/') { a.replace('\\', "/") } else { a.clone() };
        command.push_str(&sh_quote(&arg));
    }
    command
}
