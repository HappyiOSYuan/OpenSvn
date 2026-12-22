// OpenSvn original code. `server_nodes.json` in the config directory: the local node (id `local`)
// and SSH nodes. Passwords and key passphrases are never stored here (system keychain only).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::svn::error::{CommandError, ErrorKind};

pub const NODES_FILE: &str = "server_nodes.json";
pub const LOCAL_ID: &str = "local";
pub const DEFAULT_PORT: u16 = 3690;
pub const DEFAULT_SSH_PORT: u16 = 22;
pub const DEFAULT_KEY_PATH: &str = "~/.ssh/id_ed25519";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Schedule {
    pub enabled: bool,
    /// Local time, `HH:MM`.
    pub time: String,
    /// How many scheduled backups of each repository to keep; 0 keeps all.
    #[serde(default)]
    pub keep: u32,
    /// Days the backup runs on, 0 = Sunday .. 6 = Saturday; empty means every day.
    #[serde(default)]
    pub weekdays: Vec<u8>,
    /// The local date (`YYYY-MM-DD`) a scheduled run last finished.
    #[serde(default)]
    pub last_run: Option<String>,
}

impl Default for Schedule {
    fn default() -> Self {
        Schedule { enabled: false, time: "03:00".into(), keep: 7, weekdays: vec![], last_run: None }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NodeConfig {
    pub id: String,
    /// `local` or `ssh`.
    pub kind: String,
    pub name: String,
    pub root: String,
    pub port: u16,
    pub backup_dir: String,
    #[serde(default)]
    pub schedule: Schedule,
    /// Who may connect: `all` (0.0.0.0) or `local` (127.0.0.1). A change takes effect when svnserve restarts.
    #[serde(default = "default_listen")]
    pub listen: String,
    /// A directory to look for svnadmin / svnserve / svnlook in first; empty uses the usual places.
    #[serde(default)]
    pub tools_dir: String,
    /// SSH nodes: the host to connect to.
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_ssh_port")]
    pub ssh_port: u16,
    #[serde(default)]
    pub user: String,
    /// `key` or `password`.
    #[serde(default = "default_auth")]
    pub auth: String,
    /// Private key on this computer; `~` is this computer's home directory.
    #[serde(default = "default_key_path")]
    pub key_path: String,
}

fn default_listen() -> String {
    "all".into()
}

fn default_ssh_port() -> u16 {
    DEFAULT_SSH_PORT
}

fn default_auth() -> String {
    "key".into()
}

fn default_key_path() -> String {
    DEFAULT_KEY_PATH.into()
}

impl NodeConfig {
    pub fn is_ssh(&self) -> bool {
        self.kind == "ssh"
    }

    /// The address svnserve binds to.
    pub fn listen_host(&self) -> &'static str {
        if self.listen == "local" {
            "127.0.0.1"
        } else {
            "0.0.0.0"
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct NodesFile {
    #[serde(default)]
    nodes: Vec<NodeConfig>,
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// `~` and `~/x` to the home directory.
pub fn expand_home(path: &str) -> String {
    let path = path.trim();
    if path == "~" {
        return home_dir().to_string_lossy().into_owned();
    }
    if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        return home_dir().join(rest).to_string_lossy().into_owned();
    }
    path.to_string()
}

pub fn default_local() -> NodeConfig {
    let home = home_dir();
    NodeConfig {
        id: LOCAL_ID.into(),
        kind: "local".into(),
        name: tr!("这台电脑"),
        root: home.join("SvnRepos").to_string_lossy().into_owned(),
        port: DEFAULT_PORT,
        backup_dir: home.join("SvnBackups").to_string_lossy().into_owned(),
        schedule: Schedule::default(),
        listen: default_listen(),
        tools_dir: String::new(),
        host: String::new(),
        ssh_port: DEFAULT_SSH_PORT,
        user: String::new(),
        auth: default_auth(),
        key_path: default_key_path(),
    }
}

/// All nodes; the local one is always there.
pub fn load(dir: &Path) -> Vec<NodeConfig> {
    let file: NodesFile = std::fs::read_to_string(dir.join(NODES_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let mut nodes = file.nodes;
    // The local node's default name is saved with the settings; show it in the current language.
    // i18n-ignore: the two saved forms of the default name
    let defaults = ["这台电脑", "This computer"];
    if let Some(local) = nodes.iter_mut().find(|n| n.id == LOCAL_ID && defaults.contains(&n.name.as_str())) {
        local.name = tr!("这台电脑");
    }
    if !nodes.iter().any(|n| n.id == LOCAL_ID) {
        nodes.insert(0, default_local());
    }
    nodes
}

fn save(dir: &Path, nodes: &[NodeConfig]) -> Result<(), CommandError> {
    std::fs::create_dir_all(dir).map_err(|e| CommandError::other(tr!("无法创建配置目录：{e}", e)))?;
    let text = serde_json::to_string_pretty(&NodesFile { nodes: nodes.to_vec() })
        .map_err(|e| CommandError::other(e.to_string()))?;
    let tmp = dir.join(format!("{NODES_FILE}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| CommandError::other(tr!("无法写入服务端设置：{e}", e)))?;
    std::fs::rename(&tmp, dir.join(NODES_FILE)).map_err(|e| CommandError::other(tr!("无法写入服务端设置：{e}", e)))
}

pub fn get(dir: &Path, id: &str) -> Result<NodeConfig, CommandError> {
    load(dir).into_iter().find(|n| n.id == id).ok_or_else(|| {
        CommandError::with_kind(ErrorKind::NotFound, tr!("没有这个服务端节点：{id}", id))
    })
}

#[derive(Debug, Default, Deserialize)]
pub struct SchedulePatch {
    pub enabled: Option<bool>,
    pub time: Option<String>,
    pub keep: Option<u32>,
    pub weekdays: Option<Vec<u8>>,
}

#[derive(Debug, Default, Deserialize)]
pub struct NodePatch {
    pub name: Option<String>,
    pub root: Option<String>,
    pub port: Option<u16>,
    pub backup_dir: Option<String>,
    pub schedule: Option<SchedulePatch>,
    pub listen: Option<String>,
    pub tools_dir: Option<String>,
    // SSH nodes only.
    pub host: Option<String>,
    pub ssh_port: Option<u16>,
    pub user: Option<String>,
    pub auth: Option<String>,
    pub key_path: Option<String>,
}

impl NodePatch {
    /// Whether the patch changes how OpenSvn connects (an open connection must be dropped).
    pub fn changes_connection(&self) -> bool {
        self.host.is_some() || self.ssh_port.is_some() || self.user.is_some() || self.auth.is_some() || self.key_path.is_some()
    }
}

pub fn valid_time(text: &str) -> bool {
    let Some((h, m)) = text.split_once(':') else { return false };
    h.len() == 2
        && m.len() == 2
        && h.parse::<u32>().map(|v| v < 24).unwrap_or(false)
        && m.parse::<u32>().map(|v| v < 60).unwrap_or(false)
}

fn absolute(path: &str, what: &str) -> Result<String, CommandError> {
    let expanded = expand_home(path);
    if expanded.is_empty() || !Path::new(&expanded).is_absolute() {
        return Err(CommandError::other(tr!("{what}必须是绝对路径", what)));
    }
    Ok(expanded)
}

/// A path on the remote machine: absolute, no `~`, no line breaks.
fn remote_absolute(path: &str, what: &str) -> Result<String, CommandError> {
    let path = path.trim();
    if !path.starts_with('/') || path.contains(['\n', '\r', '\0']) {
        return Err(CommandError::other(tr!("{what}必须是服务器上的绝对路径（以 / 开头）", what)));
    }
    Ok(if path.len() > 1 { path.trim_end_matches('/').to_string() } else { path.to_string() })
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && !host.starts_with('-')
        && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '_' | '%'))
}

fn valid_user(user: &str) -> bool {
    !user.is_empty() && user.len() <= 64 && !user.starts_with('-') && user.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '@'))
}

pub fn apply_patch(current: &NodeConfig, patch: &NodePatch) -> Result<NodeConfig, CommandError> {
    let mut next = current.clone();
    if let Some(name) = &patch.name {
        let name = name.trim();
        if name.is_empty() {
            return Err(CommandError::other(tr!("节点名称不能为空")));
        }
        next.name = name.to_string();
    }
    let ssh = current.is_ssh();
    if let Some(root) = &patch.root {
        next.root = if ssh { remote_absolute(root, &tr!("根目录##field"))? } else { absolute(root, &tr!("根目录##field"))? };
    }
    if !ssh && (patch.host.is_some() || patch.ssh_port.is_some() || patch.user.is_some() || patch.auth.is_some() || patch.key_path.is_some()) {
        return Err(CommandError::other(tr!("本机节点没有 SSH 连接设置")));
    }
    if let Some(host) = &patch.host {
        let host = host.trim();
        if !valid_host(host) {
            return Err(CommandError::other(tr!("主机名或地址无效")));
        }
        next.host = host.to_string();
    }
    if let Some(port) = patch.ssh_port {
        if port == 0 {
            return Err(CommandError::other(tr!("SSH 端口必须在 1 到 65535 之间")));
        }
        next.ssh_port = port;
    }
    if let Some(user) = &patch.user {
        let user = user.trim();
        if !valid_user(user) {
            return Err(CommandError::other(tr!("用户名无效")));
        }
        next.user = user.to_string();
    }
    if let Some(auth) = &patch.auth {
        if !matches!(auth.as_str(), "key" | "password") {
            return Err(CommandError::other(tr!("认证方式只能是 key 或 password")));
        }
        next.auth = auth.clone();
    }
    if let Some(key) = &patch.key_path {
        let key = key.trim();
        next.key_path = if key.is_empty() { default_key_path() } else { key.to_string() };
    }
    if let Some(port) = patch.port {
        if port == 0 {
            return Err(CommandError::other(tr!("端口必须在 1 到 65535 之间")));
        }
        next.port = port;
    }
    if let Some(dir) = &patch.backup_dir {
        next.backup_dir = if ssh { remote_absolute(dir, &tr!("备份目录##field"))? } else { absolute(dir, &tr!("备份目录##field"))? };
    }
    if let Some(s) = &patch.schedule {
        if let Some(enabled) = s.enabled {
            next.schedule.enabled = enabled;
        }
        if let Some(time) = &s.time {
            if !valid_time(time) {
                return Err(CommandError::other(tr!("定时备份的时间格式应为 HH:MM")));
            }
            next.schedule.time = time.clone();
        }
        if let Some(keep) = s.keep {
            next.schedule.keep = keep;
        }
        if let Some(days) = &s.weekdays {
            if days.iter().any(|d| *d > 6) {
                return Err(CommandError::other(tr!("星期要在 0（周日）到 6（周六）之间")));
            }
            let mut days = days.clone();
            days.sort_unstable();
            days.dedup();
            // Every day selected is the same as no restriction.
            next.schedule.weekdays = if days.len() == 7 { vec![] } else { days };
        }
    }
    if let Some(listen) = &patch.listen {
        if !matches!(listen.as_str(), "all" | "local") {
            return Err(CommandError::other(tr!("谁能连接只能是 all 或 local")));
        }
        next.listen = listen.clone();
    }
    if let Some(dir) = &patch.tools_dir {
        let dir = dir.trim();
        if dir.is_empty() {
            next.tools_dir = String::new();
        } else if ssh {
            next.tools_dir = remote_absolute(dir, &tr!("工具目录##field"))?;
        } else {
            let dir = absolute(dir, &tr!("工具目录##field"))?;
            if !Path::new(&dir).is_dir() {
                return Err(CommandError::other(tr!("工具目录不存在：{dir}", dir)));
            }
            next.tools_dir = dir;
        }
    }
    Ok(next)
}

pub fn set(dir: &Path, id: &str, patch: &NodePatch) -> Result<NodeConfig, CommandError> {
    let mut nodes = load(dir);
    let index = nodes
        .iter()
        .position(|n| n.id == id)
        .ok_or_else(|| CommandError::with_kind(ErrorKind::NotFound, tr!("没有这个服务端节点：{id}", id)))?;
    let next = apply_patch(&nodes[index], patch)?;
    nodes[index] = next.clone();
    save(dir, &nodes)?;
    Ok(next)
}

/// Fields of a new SSH node, as the user typed them.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshDraft {
    #[serde(default)]
    pub name: String,
    pub host: String,
    pub ssh_port: Option<u16>,
    pub user: String,
    pub auth: Option<String>,
    pub key_path: Option<String>,
    /// Not stored here: a key passphrase or the password.
    #[serde(default)]
    pub secret: Option<String>,
    /// Empty: find it on the server.
    #[serde(default)]
    pub root: Option<String>,
}

impl SshDraft {
    /// A node config with the draft's connection settings (a temporary id, root as given or empty).
    pub fn to_config(&self, id: &str) -> Result<NodeConfig, CommandError> {
        let mut cfg = default_local();
        cfg.id = id.into();
        cfg.kind = "ssh".into();
        cfg.root = String::new();
        cfg.backup_dir = String::new();
        let host = self.host.trim();
        cfg.name = if self.name.trim().is_empty() { host.to_string() } else { self.name.trim().to_string() };
        let patch = NodePatch {
            host: Some(self.host.clone()),
            ssh_port: self.ssh_port,
            user: Some(self.user.clone()),
            auth: self.auth.clone(),
            key_path: self.key_path.clone(),
            root: self.root.as_deref().map(str::trim).filter(|r| !r.is_empty()).map(str::to_string),
            ..Default::default()
        };
        apply_patch(&cfg, &patch)
    }
}

/// The default backup directory of a remote node: `svn-backups` next to the root.
pub fn default_remote_backup_dir(root: &str) -> String {
    let parent = Path::new(root).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    if parent.is_empty() || parent == "/" {
        "/svn-backups".to_string()
    } else {
        format!("{parent}/svn-backups")
    }
}

/// A fresh id for an SSH node: `ssh-` and 8 hex digits.
pub fn new_ssh_id() -> String {
    let mut bytes = [0u8; 4];
    let _ = getrandom::fill(&mut bytes);
    format!("ssh-{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>())
}

/// Save a new node (SSH).
pub fn add(dir: &Path, node: NodeConfig) -> Result<NodeConfig, CommandError> {
    let mut nodes = load(dir);
    if nodes.iter().any(|n| n.id == node.id) {
        return Err(CommandError::with_kind(ErrorKind::DuplicateName, tr!("节点 id 重复")));
    }
    nodes.push(node.clone());
    save(dir, &nodes)?;
    Ok(node)
}

/// Forget an SSH node. The local node cannot be removed.
pub fn remove(dir: &Path, id: &str) -> Result<NodeConfig, CommandError> {
    let mut nodes = load(dir);
    let index = nodes
        .iter()
        .position(|n| n.id == id)
        .ok_or_else(|| CommandError::with_kind(ErrorKind::NotFound, tr!("没有这个服务端节点：{id}", id)))?;
    if !nodes[index].is_ssh() {
        return Err(CommandError::other(tr!("本机节点不能删除")));
    }
    let gone = nodes.remove(index);
    save(dir, &nodes)?;
    Ok(gone)
}

/// Remember the day a scheduled backup run finished.
pub fn mark_schedule_run(dir: &Path, id: &str, date: &str) -> Result<(), CommandError> {
    let mut nodes = load(dir);
    if let Some(n) = nodes.iter_mut().find(|n| n.id == id) {
        n.schedule.last_run = Some(date.to_string());
    }
    save(dir, &nodes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_node_exists_with_defaults_and_patches_apply() {
        let dir = tempfile::tempdir().unwrap();
        let nodes = load(dir.path());
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].id, "local");
        assert_eq!(nodes[0].port, 3690);
        assert!(nodes[0].root.ends_with("SvnRepos"));
        assert!(nodes[0].backup_dir.ends_with("SvnBackups"));
        assert!(!nodes[0].schedule.enabled);
        let patch = NodePatch {
            port: Some(4000),
            root: Some("~/x/repos".into()),
            schedule: Some(SchedulePatch { enabled: Some(true), time: Some("02:30".into()), keep: None, weekdays: Some(vec![5, 1, 1]) }),
            ..Default::default()
        };
        let next = set(dir.path(), "local", &patch).unwrap();
        assert_eq!(next.port, 4000);
        assert!(next.root.ends_with("x/repos") && !next.root.starts_with('~'));
        assert_eq!(get(dir.path(), "local").unwrap().schedule.time, "02:30");
        assert_eq!(get(dir.path(), "local").unwrap().schedule.weekdays, vec![1, 5]);
        assert_eq!(next.listen, "all");
        assert_eq!(next.listen_host(), "0.0.0.0");
        let local = set(dir.path(), "local", &NodePatch { listen: Some("local".into()), ..Default::default() }).unwrap();
        assert_eq!(local.listen_host(), "127.0.0.1");
        assert!(get(dir.path(), "ops").is_err());
    }

    #[test]
    fn bad_values_are_refused() {
        let cur = default_local();
        for patch in [
            NodePatch { port: Some(0), ..Default::default() },
            NodePatch { root: Some("relative/dir".into()), ..Default::default() },
            NodePatch { schedule: Some(SchedulePatch { time: Some("25:00".into()), ..Default::default() }), ..Default::default() },
            NodePatch { name: Some("  ".into()), ..Default::default() },
            NodePatch { listen: Some("everyone".into()), ..Default::default() },
            NodePatch { tools_dir: Some("/definitely/not/here".into()), ..Default::default() },
            NodePatch { schedule: Some(SchedulePatch { weekdays: Some(vec![7]), ..Default::default() }), ..Default::default() },
        ] {
            assert!(apply_patch(&cur, &patch).is_err());
        }
    }
}
