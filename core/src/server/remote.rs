// OpenSvn original code. What is special about remote (SSH) nodes: the connection probe the
// "add node" flow runs, finding the repository root, the read-only svnserve status, the install
// hint for missing tools, and the check that keeps a restore away from a running svnserve.

use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use super::config::{self, NodeConfig, SshDraft};
use super::env::Env;
use super::node::{Node, NodeResult, RunOutput};
use super::ssh::{self, ConnectFailure, SshNode, SshParams};
use super::svnserve::{base_url, ServerStatus};
use super::tools;
use crate::svn::error::{CommandError, ErrorKind, Fingerprint};

pub fn not_managed() -> String {
    tr!("远程 svnserve 由服务器自己管理，OpenSvn 不在这里启动或停止它。")
}
pub fn sudo_note() -> String {
    tr!("安装要用 sudo，OpenSvn 不会替你执行。")
}
/// Where repositories usually live when nothing says otherwise.
pub const ROOT_CANDIDATES: [&str; 4] = ["/srv/svn", "/var/svn", "/var/lib/svn", "/home/svn"];

/// Run a shell command line on any node.
pub fn node_sh(node: &dyn Node, script: &str) -> NodeResult<RunOutput> {
    node.run(Path::new("/bin/sh"), &["-c".to_string(), script.to_string()], None, Duration::from_secs(60), &mut |_| {})
}

pub fn remote_managed() -> CommandError {
    CommandError::with_kind(ErrorKind::RemoteManaged, not_managed())
}

// ------------------------------------------------------------------ install hint

/// The package manager command for the server's distribution, from `/etc/os-release`.
pub fn install_command(os_release: &str) -> Option<String> {
    let mut id = String::new();
    let mut like = String::new();
    let mut version = String::new();
    for line in os_release.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim().trim_matches('"').trim_matches('\'').to_ascii_lowercase();
        match k.trim() {
            "ID" => id = v,
            "ID_LIKE" => like = v,
            "VERSION_ID" => version = v,
            _ => {}
        }
    }
    let is = |name: &str| id == name || like.split_whitespace().any(|l| l == name);
    if is("debian") || is("ubuntu") {
        Some("sudo apt install subversion".into())
    } else if id == "centos" && version.starts_with('7') {
        Some("sudo yum install subversion".into())
    } else if is("fedora") || is("rhel") || is("centos") || is("rocky") || is("almalinux") || id == "alma" {
        Some("sudo dnf install subversion".into())
    } else {
        None
    }
}

/// `tool_missing` for a remote node, with the command to install it by hand.
pub fn missing_tool_error(node: &dyn Node, name: &str) -> CommandError {
    let release = node_sh(node, "cat /etc/os-release 2>/dev/null").map(|o| o.stdout).unwrap_or_default();
    let command = install_command(&release);
    let message = match &command {
        Some(_) => tr!("服务器上找不到 {name}。需要安装带服务端工具的 subversion。", name),
        None => tr!("服务器上找不到 {name}。用系统的包管理器安装 subversion。", name),
    };
    CommandError::with_kind(ErrorKind::ToolMissing, message).with_remote(|r| {
        r.fix_command = command;
        r.fix_note = Some(sudo_note());
    })
}

// ------------------------------------------------------------------ the root directory

/// The value of svnserve's `-r` / `--root` in a command line.
pub fn root_from_args(args: &str) -> Option<String> {
    let tokens: Vec<&str> = args.split_whitespace().collect();
    let clean = |s: &str| s.trim_matches('"').trim_matches('\'').to_string();
    for (i, t) in tokens.iter().enumerate() {
        if *t == "-r" || *t == "--root" {
            return tokens.get(i + 1).map(|v| clean(v));
        }
        if let Some(v) = t.strip_prefix("--root=") {
            return Some(clean(v));
        }
        if let Some(v) = t.strip_prefix("-r") {
            if v.starts_with('/') {
                return Some(clean(v));
            }
        }
    }
    None
}

/// The svnserve command lines in `ps -eo args` output (the program name must be svnserve).
pub fn svnserve_processes(ps: &str) -> Vec<String> {
    ps.lines()
        .map(str::trim)
        .filter(|l| {
            let first = l.split_whitespace().next().unwrap_or("");
            first.rsplit('/').next() == Some("svnserve")
        })
        .map(str::to_string)
        .collect()
}

fn ps_args(node: &dyn Node) -> String {
    node_sh(node, "ps -eo args 2>/dev/null").map(|o| o.stdout).unwrap_or_default()
}

fn dir_readable(node: &dyn Node, path: &str) -> bool {
    node_sh(node, &format!("test -d {p} && test -r {p} && test -x {p}", p = ssh::sh_quote(path))).map(|o| o.success()).unwrap_or(false)
}

fn holds_repository(node: &dyn Node, dir: &str) -> bool {
    let script = format!(
        "for d in {}/*/; do if [ -f \"${{d}}format\" ] && [ -d \"${{d}}db\" ]; then exit 0; fi; done; exit 1",
        ssh::sh_quote(dir.trim_end_matches('/'))
    );
    node_sh(node, &script).map(|o| o.success()).unwrap_or(false)
}

/// Where to look for the repository root. The usual search looks at everything; a test can
/// switch the process and unit look-ups off and name its own places.
#[derive(Debug, Clone, Copy)]
pub struct RootSearch<'a> {
    /// svnserve's own `-r`, the systemd unit and `/etc/default/svnserve`.
    pub running_server: bool,
    pub places: &'a [&'a str],
}

impl RootSearch<'static> {
    pub const USUAL: RootSearch<'static> = RootSearch { running_server: true, places: &ROOT_CANDIDATES };
}

/// Find the repository root: svnserve's own `-r`, the systemd unit, then the usual places.
pub fn discover_root(node: &dyn Node, search: &RootSearch) -> Option<String> {
    if search.running_server {
        for line in svnserve_processes(&ps_args(node)) {
            if let Some(root) = root_from_args(&line) {
                if dir_readable(node, &root) {
                    return Some(root);
                }
            }
        }
        let units = node_sh(
            node,
            "systemctl cat svnserve.service 2>/dev/null; cat /etc/default/svnserve 2>/dev/null; cat /etc/sysconfig/svnserve 2>/dev/null",
        )
        .map(|o| o.stdout)
        .unwrap_or_default();
        for line in units.lines() {
            let l = line.trim();
            if l.starts_with('#') || !(l.contains("ExecStart") || l.contains("OPTIONS") || l.contains("ARGS") || l.contains("svnserve")) {
                continue;
            }
            if let Some(root) = root_from_args(l) {
                if dir_readable(node, &root) {
                    return Some(root);
                }
            }
        }
    }
    search.places.iter().find(|c| dir_readable(node, c) && holds_repository(node, c)).map(|c| c.to_string())
}

// ------------------------------------------------------------------ the probe

#[derive(Debug, Clone, Serialize, Default)]
pub struct ProbeStep {
    /// `connect`, `auth`, `tools` or `root`
    pub key: &'static str,
    pub ok: bool,
    /// `tools`: the required tools that are not there.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix_note: Option<String>,
    /// The error kind when the step failed with one of the SSH kinds (`ssh_host_unknown`, ...).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

impl ProbeStep {
    fn ok(key: &'static str) -> ProbeStep {
        ProbeStep { key, ok: true, ..Default::default() }
    }

    fn failed(key: &'static str, error: &CommandError) -> ProbeStep {
        let extra = error.remote.as_deref().cloned().unwrap_or_default();
        ProbeStep {
            key,
            ok: false,
            message: Some(error.message.clone()),
            fix_command: extra.fix_command,
            fix_note: extra.fix_note,
            kind: serde_json::to_value(error.kind).ok().and_then(|v| v.as_str().map(str::to_string)),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ProbeResult {
    pub steps: Vec<ProbeStep>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<Fingerprint>,
    /// The fingerprint trusted before, when the host key changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_fingerprint: Option<Fingerprint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root_found: Option<String>,
}

impl ProbeResult {
    pub fn all_ok(&self) -> bool {
        self.steps.len() == 4 && self.steps.iter().all(|s| s.ok)
    }
}

/// Is `uname -s` something this app manages (Linux, BSD, macOS)?
pub fn unix_kernel(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty() && !["windows", "mingw", "msys", "cygwin"].iter().any(|w| n.to_ascii_lowercase().contains(w))
}

/// Check a node in four steps (connect, log in, tools, repository root); the first failing step ends it.
/// `root` is what the user typed (empty: find it with `search`).
pub fn probe(params: SshParams, tools_dir: &str, root: Option<&str>, search: &RootSearch) -> ProbeResult {
    let mut result = ProbeResult::default();
    // Steps 1 and 2: connect (the host key is checked inside) and log in.
    let params = ssh::block(async {
        // 1. nothing is sent to a server that is not trusted.
        let mut transport = match ssh::connect_transport(&params).await {
            Ok(t) => t,
            Err(ConnectFailure::HostKey { error, fingerprint }) => {
                result.fingerprint = Some(fingerprint);
                result.old_fingerprint = error.remote.as_ref().and_then(|r| r.old_fingerprint.clone());
                result.steps.push(ProbeStep::failed("connect", &error));
                return None;
            }
            Err(ConnectFailure::Error(error)) => {
                result.steps.push(ProbeStep::failed("connect", &error));
                return None;
            }
        };
        result.fingerprint = Some(transport.fingerprint.clone());
        result.steps.push(ProbeStep::ok("connect"));
        // 2. log in.
        if let Err(error) = ssh::authenticate(&mut transport.handle, &params).await {
            result.steps.push(ProbeStep::failed("auth", &error));
            return None;
        }
        result.steps.push(ProbeStep::ok("auth"));
        ssh::install_session(&params, transport.handle).await;
        Some(params)
    });
    let Some(params) = params else { return result };
    let node = SshNode::with_params(params, tools_dir);
    probe_remote(&node, root, search, &mut result);
    result
}

fn probe_remote(node: &SshNode, root: Option<&str>, search: &RootSearch, result: &mut ProbeResult) {
    // 3. a Unix machine with the Subversion server tools.
    let uname = node.sh("uname -s").map(|o| o.stdout.trim().to_string()).unwrap_or_default();
    if !unix_kernel(&uname) {
        let shown = if uname.is_empty() { tr!("无法判断") } else { uname.clone() };
        result.steps.push(ProbeStep {
            key: "tools",
            ok: false,
            message: Some(tr!("远程节点只支持 Linux 和其他 Unix 服务器（检测到：{shown}）", shown)),
            ..Default::default()
        });
        return;
    }
    result.os = Some(uname);
    let mut lines = Vec::new();
    let mut missing: Vec<&str> = Vec::new();
    for name in tools::REQUIRED.iter().chain(tools::OPTIONAL.iter()) {
        match tools::find(node, name, true) {
            Some(info) => lines.push(format!("{name}  {}  {}", info.version, info.path)),
            None if tools::REQUIRED.contains(name) => missing.push(name),
            None => lines.push(tr!("{name}  没有找到（可选）", name)),
        }
    }
    if !missing.is_empty() {
        let error = missing_tool_error(node, missing[0]);
        let mut step = ProbeStep::failed("tools", &error);
        step.message = Some(tr!("服务器上找不到 {names}", names = crate::i18n::list(&missing)));
        step.missing = missing.iter().map(|n| n.to_string()).collect();
        step.output = Some(lines.join("\n"));
        result.steps.push(step);
        return;
    }
    let mut step = ProbeStep::ok("tools");
    step.output = Some(lines.join("\n"));
    result.steps.push(step);
    // 4. the repository root.
    let found = match root.filter(|r| !r.is_empty()) {
        Some(r) => {
            if dir_readable(node, r) {
                Some(r.to_string())
            } else {
                result.steps.push(ProbeStep {
                    key: "root",
                    ok: false,
                    message: Some(tr!("{r} 不存在，或这个账号读不了", r)),
                    ..Default::default()
                });
                return;
            }
        }
        None => discover_root(node, search),
    };
    match found {
        Some(root) => {
            result.root_found = Some(root.clone());
            let mut step = ProbeStep::ok("root");
            step.output = Some(root);
            result.steps.push(step);
        }
        None => result.steps.push(ProbeStep {
            key: "root",
            ok: false,
            message: Some(tr!("没有找到仓库根目录，请手动填写服务器上存放仓库的目录")),
            ..Default::default()
        }),
    }
}

/// What `server_node_add` returns.
#[derive(Debug, Serialize)]
pub struct AddResult {
    pub saved: bool,
    pub node: Option<NodeConfig>,
    pub probe: ProbeResult,
}

fn params_for_draft(draft: &SshDraft, cfg: &NodeConfig, config_dir: &Path) -> SshParams {
    let mut params = SshParams::from_config(cfg, config_dir);
    params.secret = draft.secret.clone().filter(|s| !s.is_empty());
    params.secret_from_store = false;
    params
}

/// Probe a draft (nothing is saved, the connection is closed afterwards).
pub fn probe_draft(config_dir: &Path, draft: &SshDraft, search: &RootSearch) -> Result<ProbeResult, CommandError> {
    let id = config::new_ssh_id();
    let cfg = draft.to_config(&id)?;
    let params = params_for_draft(draft, &cfg, config_dir);
    let result = probe(params, "", draft.root.as_deref(), search);
    ssh::drop_connection(&id);
    Ok(result)
}

/// Probe a saved node with its keychain secret; the connection stays open for reuse.
pub fn probe_node(config_dir: &Path, cfg: &NodeConfig, search: &RootSearch) -> ProbeResult {
    let params = SshParams::from_config(cfg, config_dir);
    let root = (!cfg.root.is_empty()).then_some(cfg.root.as_str());
    probe(params, &cfg.tools_dir, root, search)
}

/// Probe, and save the node only when every step passed (which includes a trusted host key).
pub fn add_node(config_dir: &Path, draft: &SshDraft, search: &RootSearch) -> Result<AddResult, CommandError> {
    let id = config::new_ssh_id();
    let mut cfg = draft.to_config(&id)?;
    let params = params_for_draft(draft, &cfg, config_dir);
    let result = probe(params, "", draft.root.as_deref(), search);
    if !result.all_ok() {
        ssh::drop_connection(&id);
        return Ok(AddResult { saved: false, node: None, probe: result });
    }
    let root = result.root_found.clone().unwrap_or_default();
    cfg.root = root.clone();
    cfg.backup_dir = config::default_remote_backup_dir(&root);
    if let Some(secret) = draft.secret.as_deref().filter(|s| !s.is_empty()) {
        if let Err(e) = ssh::secret_store().set(&id, secret) {
            ssh::drop_connection(&id);
            return Err(e);
        }
    }
    match config::add(config_dir, cfg) {
        Ok(node) => Ok(AddResult { saved: true, node: Some(node), probe: result }),
        Err(e) => {
            ssh::secret_store().delete(&id);
            ssh::drop_connection(&id);
            Err(e)
        }
    }
}

/// Forget a node: OpenSvn's record, the keychain entry and the open connection. The server is not touched.
pub fn remove_node(config_dir: &Path, id: &str) -> Result<(), CommandError> {
    config::remove(config_dir, id)?;
    ssh::secret_store().delete(id);
    ssh::drop_connection(id);
    Ok(())
}

/// Change a node; a new secret goes to the keychain. Connection settings drop the open connection.
pub fn set_node(config_dir: &Path, id: &str, patch: &config::NodePatch, secret: Option<&str>) -> Result<NodeConfig, CommandError> {
    let current = config::get(config_dir, id)?;
    if secret.is_some() && !current.is_ssh() {
        return Err(CommandError::other(tr!("本机节点没有 SSH 密码或口令")));
    }
    let next = config::set(config_dir, id, patch)?;
    if let Some(secret) = secret {
        if secret.is_empty() {
            ssh::secret_store().delete(id);
        } else {
            ssh::secret_store().set(id, secret)?;
        }
    }
    if next.is_ssh() && (patch.changes_connection() || secret.is_some()) {
        ssh::drop_connection(id);
    }
    Ok(next)
}

// ------------------------------------------------------------------ svnserve status (read only)

/// `[[dd-]hh:]mm:ss` from `ps -o etime`, in seconds.
pub fn parse_etime(text: &str) -> Option<i64> {
    let t = text.trim();
    let (days, rest) = match t.split_once('-') {
        Some((d, r)) => (d.parse::<i64>().ok()?, r),
        None => (0, t),
    };
    let parts: Vec<i64> = rest.split(':').map(|p| p.trim().parse::<i64>().ok()).collect::<Option<Vec<_>>>()?;
    let secs = match parts.as_slice() {
        [m, s] => m * 60 + s,
        [h, m, s] => h * 3600 + m * 60 + s,
        _ => return None,
    };
    Some(days * 86400 + secs)
}

fn uptime_of(node: &dyn Node, pid: u32) -> Option<i64> {
    let out = node_sh(node, &format!("ps -o etime= -p {pid} 2>/dev/null")).ok()?;
    parse_etime(&out.stdout)
}

/// Where the user connects (`svn://host[:port]/repo`).
pub fn repo_url(cfg: &NodeConfig, repo: &str) -> String {
    format!("{}/{repo}", base_url(&cfg.host, cfg.port))
}

/// Is svnserve running on the server? Never starts or stops anything.
pub fn status(env: &Env) -> ServerStatus {
    let cfg = &env.cfg;
    let node = env.node.as_ref();
    let url = base_url(&cfg.host, cfg.port);
    let mut status = ServerStatus {
        state: "stopped".into(),
        pid: None,
        port: cfg.port,
        root: cfg.root.clone(),
        started_at: None,
        uptime_secs: None,
        local_url: url,
        lan_urls: vec![],
        lan_addresses: vec![],
        remote: true,
        manager: None,
        message: None,
        ssh: Some(format!("{}@{}:{}", cfg.user, cfg.host, cfg.ssh_port)),
        fingerprint: None,
    };
    let known_dir = ssh_config_dir(node);
    if let Some(dir) = known_dir {
        status.fingerprint = ssh::known_fingerprint(&dir, &cfg.host, cfg.ssh_port);
    }
    // systemd with an svnserve unit
    let systemd = node_sh(
        node,
        "command -v systemctl >/dev/null 2>&1 || exit 3; systemctl cat svnserve.service >/dev/null 2>&1 || exit 3; systemctl show svnserve -p ActiveState,ActiveEnterTimestamp,MainPID",
    );
    if let Ok(out) = systemd {
        if out.success() {
            let value = |key: &str| out.stdout.lines().find_map(|l| l.strip_prefix(&format!("{key}=")).map(str::to_string));
            let active = value("ActiveState").unwrap_or_default();
            status.manager = Some("systemd".into());
            if active == "active" {
                let pid = value("MainPID").and_then(|p| p.parse::<u32>().ok()).filter(|p| *p > 0);
                status.state = "running".into();
                status.pid = pid;
                status.uptime_secs = pid.and_then(|p| uptime_of(node, p));
                status.message = Some(tr!("运行中（由 systemd 管理）"));
            } else {
                status.message = Some(tr!("已停止（systemd 状态：{value}）", value = if active.is_empty() { tr!("未知") } else { active.clone() }));
            }
            return status;
        }
    }
    status.manager = Some("process".into());
    let procs = node_sh(node, "pgrep -a svnserve 2>/dev/null || pgrep svnserve 2>/dev/null").map(|o| o.stdout).unwrap_or_default();
    let pid = procs.lines().find_map(|l| l.split_whitespace().next().and_then(|p| p.parse::<u32>().ok()));
    match pid {
        Some(pid) => {
            status.state = "running".into();
            status.pid = Some(pid);
            status.uptime_secs = uptime_of(node, pid);
            status.message = Some(tr!("运行中（进程 svnserve，pid {pid}）", pid));
        }
        None => status.message = Some(tr!("没有检测到 svnserve 进程")),
    }
    status
}

/// The config directory an ssh node was built with (for the trusted fingerprint).
fn ssh_config_dir(node: &dyn Node) -> Option<std::path::PathBuf> {
    KNOWN_DIR.lock().ok().and_then(|m| m.get(node.id()).cloned())
}

static KNOWN_DIR: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, std::path::PathBuf>>> =
    std::sync::LazyLock::new(Default::default);

/// Remember where a node's known_hosts.json is (set when its environment is built).
pub fn remember_config_dir(node_id: &str, dir: &Path) {
    if let Ok(mut m) = KNOWN_DIR.lock() {
        m.insert(node_id.to_string(), dir.to_path_buf());
    }
}

/// Is an svnserve running that serves `repo_path`? (systemd active, or a process whose `-r` covers it.)
pub fn svnserve_serves(env: &Env, repo_path: &Path) -> bool {
    let node = env.node.as_ref();
    if status(env).manager.as_deref() == Some("systemd") && status(env).state == "running" {
        return true;
    }
    let target = ssh::rp(repo_path);
    svnserve_processes(&ps_args(node)).iter().any(|line| match root_from_args(line) {
        Some(root) => {
            let root = root.trim_end_matches('/');
            target == root || target.starts_with(&format!("{root}/"))
        }
        None => true,
    })
}

/// The refusal a restore gets while svnserve may be serving the repository.
pub fn busy_error() -> CommandError {
    CommandError::with_kind(ErrorKind::ServerBusy, tr!("恢复期间请先在服务器上停掉 svnserve")).with_remote(|r| {
        r.fix_command = Some("sudo systemctl stop svnserve".into());
        r.fix_note = Some(tr!("OpenSvn 不会替你执行 sudo；用别的方式启动的 svnserve 也要自己停掉。"));
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_commands_follow_the_distribution() {
        assert_eq!(install_command("ID=ubuntu\nID_LIKE=debian\n").as_deref(), Some("sudo apt install subversion"));
        assert_eq!(install_command("ID=debian\n").as_deref(), Some("sudo apt install subversion"));
        assert_eq!(install_command("ID=\"rocky\"\nID_LIKE=\"rhel centos fedora\"\n").as_deref(), Some("sudo dnf install subversion"));
        assert_eq!(install_command("ID=fedora\n").as_deref(), Some("sudo dnf install subversion"));
        assert_eq!(install_command("ID=\"centos\"\nVERSION_ID=\"7\"\n").as_deref(), Some("sudo yum install subversion"));
        assert_eq!(install_command("ID=alpine\n"), None);
        assert_eq!(install_command(""), None);
    }

    #[test]
    fn svnserve_root_is_read_from_command_lines() {
        assert_eq!(root_from_args("/usr/bin/svnserve -d --foreground -r /srv/svn --listen-port 3690").as_deref(), Some("/srv/svn"));
        assert_eq!(root_from_args("svnserve --root=/var/svn -d").as_deref(), Some("/var/svn"));
        assert_eq!(root_from_args("svnserve -r/home/svn").as_deref(), Some("/home/svn"));
        assert_eq!(root_from_args("svnserve -d"), None);
        let ps = "  PID\n/sbin/launchd\n/usr/bin/svnserve -d -r /srv/svn\nvim svnserve.conf\ngrep svnserve\nsvnserve: serving\n";
        assert_eq!(svnserve_processes(ps), vec!["/usr/bin/svnserve -d -r /srv/svn".to_string()]);
    }

    #[test]
    fn elapsed_time_formats_parse() {
        assert_eq!(parse_etime("05:09"), Some(309));
        assert_eq!(parse_etime(" 01:02:03 "), Some(3723));
        assert_eq!(parse_etime("2-00:00:10"), Some(172_810));
        assert_eq!(parse_etime("abc"), None);
    }

    #[test]
    fn only_unix_kernels_are_accepted() {
        for ok in ["Linux", "Darwin", "FreeBSD"] {
            assert!(unix_kernel(ok));
        }
        for bad in ["", "Windows_NT", "MINGW64_NT-10.0", "CYGWIN_NT-10.0"] {
            assert!(!unix_kernel(bad), "{bad}");
        }
    }
}
