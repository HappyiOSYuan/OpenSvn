// OpenSvn original code. One node plus its settings: the context every server operation runs in.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use super::config::NodeConfig;
use super::node::{LocalNode, Node, NodeResult, RunOutput, RUN_TIMEOUT};
use super::tools;
use crate::svn::error::CommandError;

pub struct Env {
    pub node: Arc<dyn Node>,
    pub cfg: NodeConfig,
}

impl Env {
    pub fn new(node: Arc<dyn Node>, cfg: NodeConfig) -> Env {
        Env { node, cfg }
    }

    pub fn local(cfg: NodeConfig) -> Env {
        tools::set_search_dir(&cfg.tools_dir);
        Env::new(Arc::new(LocalNode::new()), cfg)
    }

    /// A path as shown in the interface: a remote path always uses `/`, even from a Windows client.
    pub fn shown(&self, path: &std::path::Path) -> String {
        let text = path.to_string_lossy().into_owned();
        if self.node.is_local() {
            text
        } else {
            text.replace('\\', "/")
        }
    }

    pub fn root(&self) -> PathBuf {
        PathBuf::from(&self.cfg.root)
    }

    /// Node-level files shared by all repositories: `<root>/conf/passwd`, `<root>/conf/authz`.
    pub fn conf_dir(&self) -> PathBuf {
        self.root().join("conf")
    }

    pub fn passwd_path(&self) -> PathBuf {
        self.conf_dir().join("passwd")
    }

    pub fn authz_path(&self) -> PathBuf {
        self.conf_dir().join("authz")
    }

    pub fn repo_path(&self, name: &str) -> PathBuf {
        self.root().join(name)
    }

    pub fn backup_root(&self) -> PathBuf {
        PathBuf::from(&self.cfg.backup_dir)
    }

    /// Run a Subversion tool (found on the node) and return what it printed.
    pub fn run_tool(&self, tool: &str, args: &[&str]) -> NodeResult<RunOutput> {
        self.run_tool_timeout(tool, args, RUN_TIMEOUT, &mut |_| {})
    }

    pub fn run_tool_timeout(
        &self,
        tool: &str,
        args: &[&str],
        timeout: Duration,
        on_line: &mut dyn FnMut(&str),
    ) -> NodeResult<RunOutput> {
        let info = tools::require(self.node.as_ref(), tool)?;
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        self.node.run(Path::new(&info.path), &args, None, timeout, on_line)
    }

    /// Like `run_tool`, but a failing exit becomes an error carrying the tool's own message.
    pub fn run_tool_ok(&self, tool: &str, args: &[&str]) -> NodeResult<String> {
        let out = self.run_tool(tool, args)?;
        if out.success() {
            Ok(out.stdout)
        } else {
            Err(CommandError::other(tr!("{tool} 失败：{error}", tool, error = out.failure_text())))
        }
    }

    pub fn read_text(&self, path: &Path) -> NodeResult<String> {
        let bytes = self.node.read(path)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

/// Resolve `.` and `..` without touching the disk.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// A `file://` URL for a local path.
pub fn file_url(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");
    if !text.starts_with('/') {
        out.push('/');
    }
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~' | b':') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Letters, digits, `-`, `_`, `.`; not starting with `.`; not a name the server uses itself.
pub fn valid_repo_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && name != "conf"
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

#[cfg(test)]
pub mod test_support {
    use super::*;
    use crate::server::config::{NodeConfig, Schedule};

    /// A local node whose root, backups and trash live in a temp directory.
    pub fn env_in(dir: &Path, port: u16) -> Env {
        let cfg = NodeConfig {
            id: "local".into(),
            kind: "local".into(),
            name: "test".into(),
            root: dir.join("repos").to_string_lossy().into_owned(),
            port,
            backup_dir: dir.join("backups").to_string_lossy().into_owned(),
            schedule: Schedule::default(),
            listen: "all".into(),
            tools_dir: String::new(),
            host: String::new(),
            ssh_port: 22,
            user: String::new(),
            auth: "key".into(),
            key_path: String::new(),
        };
        Env::new(Arc::new(LocalNode { trash_dir: Some(dir.join("trash")) }), cfg)
    }

    pub fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_urls() {
        assert!(valid_repo_name("team-docs"));
        assert!(valid_repo_name("a.b_c-1"));
        for bad in ["", ".hidden", "conf", "a b", "a/b", "中文", "a\\b", "x;y"] {
            assert!(!valid_repo_name(bad), "{bad}");
        }
        assert_eq!(file_url(Path::new("/tmp/a b/r")), "file:///tmp/a%20b/r");
        assert_eq!(file_url(Path::new("C:\\Repos\\r")), "file:///C:/Repos/r");
        assert_eq!(normalize(Path::new("/r/team/conf/../../conf/passwd")), PathBuf::from("/r/conf/passwd"));
    }
}
