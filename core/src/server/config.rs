// OpenSvn original code. `server_nodes.json` in the config directory: one local node (id `local`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::svn::error::{CommandError, ErrorKind};

pub const NODES_FILE: &str = "server_nodes.json";
pub const LOCAL_ID: &str = "local";
pub const DEFAULT_PORT: u16 = 3690;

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
    /// `local` (the SSH kind comes with the second batch).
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
}

fn default_listen() -> String {
    "all".into()
}

impl NodeConfig {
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
        name: "这台电脑".into(),
        root: home.join("SvnRepos").to_string_lossy().into_owned(),
        port: DEFAULT_PORT,
        backup_dir: home.join("SvnBackups").to_string_lossy().into_owned(),
        schedule: Schedule::default(),
        listen: default_listen(),
        tools_dir: String::new(),
    }
}

/// All nodes; the local one is always there.
pub fn load(dir: &Path) -> Vec<NodeConfig> {
    let file: NodesFile = std::fs::read_to_string(dir.join(NODES_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let mut nodes = file.nodes;
    if !nodes.iter().any(|n| n.id == LOCAL_ID) {
        nodes.insert(0, default_local());
    }
    nodes
}

fn save(dir: &Path, nodes: &[NodeConfig]) -> Result<(), CommandError> {
    std::fs::create_dir_all(dir).map_err(|e| CommandError::other(format!("无法创建配置目录：{e}")))?;
    let text = serde_json::to_string_pretty(&NodesFile { nodes: nodes.to_vec() })
        .map_err(|e| CommandError::other(e.to_string()))?;
    let tmp = dir.join(format!("{NODES_FILE}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| CommandError::other(format!("无法写入服务端设置：{e}")))?;
    std::fs::rename(&tmp, dir.join(NODES_FILE)).map_err(|e| CommandError::other(format!("无法写入服务端设置：{e}")))
}

pub fn get(dir: &Path, id: &str) -> Result<NodeConfig, CommandError> {
    load(dir).into_iter().find(|n| n.id == id).ok_or_else(|| {
        CommandError::with_kind(ErrorKind::NotFound, format!("没有这个服务端节点：{id}（目前只支持本机节点）"))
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
        return Err(CommandError::other(format!("{what}必须是绝对路径")));
    }
    Ok(expanded)
}

pub fn apply_patch(current: &NodeConfig, patch: &NodePatch) -> Result<NodeConfig, CommandError> {
    let mut next = current.clone();
    if let Some(name) = &patch.name {
        let name = name.trim();
        if name.is_empty() {
            return Err(CommandError::other("节点名称不能为空"));
        }
        next.name = name.to_string();
    }
    if let Some(root) = &patch.root {
        next.root = absolute(root, "根目录")?;
    }
    if let Some(port) = patch.port {
        if port == 0 {
            return Err(CommandError::other("端口必须在 1 到 65535 之间"));
        }
        next.port = port;
    }
    if let Some(dir) = &patch.backup_dir {
        next.backup_dir = absolute(dir, "备份目录")?;
    }
    if let Some(s) = &patch.schedule {
        if let Some(enabled) = s.enabled {
            next.schedule.enabled = enabled;
        }
        if let Some(time) = &s.time {
            if !valid_time(time) {
                return Err(CommandError::other("定时备份的时间格式应为 HH:MM"));
            }
            next.schedule.time = time.clone();
        }
        if let Some(keep) = s.keep {
            next.schedule.keep = keep;
        }
        if let Some(days) = &s.weekdays {
            if days.iter().any(|d| *d > 6) {
                return Err(CommandError::other("星期要在 0（周日）到 6（周六）之间"));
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
            return Err(CommandError::other("谁能连接只能是 all 或 local"));
        }
        next.listen = listen.clone();
    }
    if let Some(dir) = &patch.tools_dir {
        let dir = dir.trim();
        if dir.is_empty() {
            next.tools_dir = String::new();
        } else {
            let dir = absolute(dir, "工具目录")?;
            if !Path::new(&dir).is_dir() {
                return Err(CommandError::other(format!("工具目录不存在：{dir}")));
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
        .ok_or_else(|| CommandError::with_kind(ErrorKind::NotFound, format!("没有这个服务端节点：{id}")))?;
    let next = apply_patch(&nodes[index], patch)?;
    nodes[index] = next.clone();
    save(dir, &nodes)?;
    Ok(next)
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
