// OpenSvn original code. The svnserve OpenSvn runs as a foreground child process (it stops
// with the app), the port probe that tells our svnserve from somebody else's, and the
// addresses clients can use.

use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::env::Env;
use super::node::NodeResult;
use super::timeutil::unix_now;
use super::tools;
use crate::svn::error::{CommandError, ErrorKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortState {
    Free,
    /// Something answers with the svn protocol greeting.
    Svnserve,
    /// Taken by something else.
    Other,
}

/// `127.0.0.1:port` answers with the svn greeting `( success ( 2 2 ( ) ...`.
pub fn probe_port(port: u16) -> PortState {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    match TcpStream::connect_timeout(&addr, Duration::from_millis(700)) {
        Ok(mut stream) => {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
            let mut buf = [0u8; 64];
            let n = stream.read(&mut buf).unwrap_or(0);
            let text = String::from_utf8_lossy(&buf[..n]);
            if is_svn_greeting(&text) {
                PortState::Svnserve
            } else {
                PortState::Other
            }
        }
        Err(_) => match TcpListener::bind(("0.0.0.0", port)) {
            Ok(_) => PortState::Free,
            Err(_) => PortState::Other,
        },
    }
}

pub fn is_svn_greeting(text: &str) -> bool {
    text.starts_with("( success (")
}

/// Who listens on `port` (best effort; unix only), e.g. `nginx（pid 412）`.
fn port_holder(port: u16) -> Option<String> {
    #[cfg(unix)]
    {
        let out = Command::new("lsof")
            .args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN", "-Fpc"])
            .stdin(Stdio::null())
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let pid = text.lines().find_map(|l| l.strip_prefix('p'))?.to_string();
        let name = text.lines().find_map(|l| l.strip_prefix('c')).map_or_else(|| tr!("未知程序"), str::to_string);
        Some(tr!("{name}（pid {pid}）", name, pid))
    }
    #[cfg(not(unix))]
    {
        let _ = port;
        None
    }
}

pub fn parse_ifconfig(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        if words.next() == Some("inet") {
            if let Some(ip) = words.next().and_then(|w| w.parse::<Ipv4Addr>().ok()) {
                push_lan(&mut out, ip);
            }
        }
    }
    out
}

pub fn parse_ipconfig(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.contains("IPv4") {
            if let Some((_, value)) = line.rsplit_once(':') {
                // i18n-ignore: ipconfig output of a Chinese Windows
                let value = value.trim().trim_end_matches("(Preferred)").trim_end_matches("(首选)").trim();
                if let Ok(ip) = value.parse::<Ipv4Addr>() {
                    push_lan(&mut out, ip);
                }
            }
        }
    }
    out
}

fn push_lan(out: &mut Vec<String>, ip: Ipv4Addr) {
    if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() {
        return;
    }
    let text = ip.to_string();
    if !out.contains(&text) {
        out.push(text);
    }
}

/// This machine's IPv4 addresses on the local network.
pub fn lan_addresses() -> Vec<String> {
    let mut out = Vec::new();
    #[cfg(target_os = "macos")]
    if let Ok(o) = Command::new("/sbin/ifconfig").stdin(Stdio::null()).output() {
        out = parse_ifconfig(&String::from_utf8_lossy(&o.stdout));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if let Ok(o) = Command::new("ipconfig").creation_flags(0x0800_0000).stdin(Stdio::null()).output() {
            out = parse_ipconfig(&String::from_utf8_lossy(&o.stdout));
        }
    }
    if out.is_empty() {
        // The address the system would use to reach the outside; no packet is sent.
        if let Ok(socket) = UdpSocket::bind("0.0.0.0:0") {
            if socket.connect("192.0.2.1:9").is_ok() {
                if let Ok(SocketAddr::V4(addr)) = socket.local_addr() {
                    push_lan(&mut out, *addr.ip());
                }
            }
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ServerStatus {
    /// `running` (started by OpenSvn), `stopped`, `external` (an svnserve OpenSvn did not
    /// start answers on the port) or `port_in_use` (something else holds the port).
    pub state: String,
    pub pid: Option<u32>,
    pub port: u16,
    pub root: String,
    pub started_at: Option<i64>,
    pub uptime_secs: Option<i64>,
    /// `svn://127.0.0.1[:port]`
    pub local_url: String,
    pub lan_urls: Vec<String>,
    pub lan_addresses: Vec<String>,
    /// A remote node: svnserve is managed by the server itself and only looked at.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub remote: bool,
    /// Remote: `systemd` or `process`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manager: Option<String>,
    /// Remote: one line saying what was found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Remote: `user@host:port` of the SSH connection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssh: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<crate::svn::error::Fingerprint>,
}

pub fn base_url(host: &str, port: u16) -> String {
    if port == 3690 {
        format!("svn://{host}")
    } else {
        format!("svn://{host}:{port}")
    }
}

/// What identifies the svnserve we started, kept in the config directory while it runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Record {
    pid: u32,
    port: u16,
    root: String,
    exe: String,
    listen_host: String,
    /// The process start time as the system tells it: a reused pid has another one.
    process_start: String,
    started_at: i64,
}

const RECORD_FILE: &str = "svnserve_process.json";
/// How long a verified process is believed before the system is asked again.
const CHECK_TTL: Duration = Duration::from_secs(10);

struct Running {
    child: Child,
    port: u16,
    root: String,
    started: i64,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// (command line, start time) of a running process.
#[cfg(unix)]
fn query(pid: u32) -> Option<(String, String)> {
    let ps = |field: &str| {
        let locale = if cfg!(target_os = "macos") { "en_US.UTF-8" } else { "C.UTF-8" };
        let out = Command::new("/bin/ps")
            .args(["-ww", "-p", &pid.to_string(), "-o", field])
            .env("LC_ALL", locale)
            .env("TZ", "UTC")
            .stdin(Stdio::null())
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (out.status.success() && !text.is_empty()).then_some(text)
    };
    Some((ps("command=")?, ps("lstart=")?))
}

#[cfg(windows)]
fn query(pid: u32) -> Option<(String, String)> {
    use std::os::windows::process::CommandExt;
    let script = format!(
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; $p=Get-CimInstance Win32_Process -Filter 'ProcessId={pid}'; \
if($p){{$p.ExecutablePath; $p.CommandLine; $p.CreationDate.ToUniversalTime().ToString('o')}}"
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(0x0800_0000)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut lines = text.lines().map(str::trim);
    let (exe, command, start) = (lines.next()?, lines.next()?, lines.next()?);
    Some((format!("{exe}\n{command}"), start.to_string()))
}

/// Executable, root and port of the process are the recorded ones.
#[cfg(unix)]
fn same_command(record: &Record, command: &str) -> bool {
    command == format!("{} -d --foreground -r {} --listen-port {} --listen-host {}", record.exe, record.root, record.port, record.listen_host)
}

#[cfg(windows)]
fn same_command(record: &Record, command: &str) -> bool {
    let Some((exe, line)) = command.split_once('\n') else { return false };
    let line = line.replace('"', "");
    exe.eq_ignore_ascii_case(&record.exe) && line.contains(&format!("-r {} --listen-port {} ", record.root, record.port))
}

fn verified(record: &Record) -> bool {
    record.pid > 1
        && i32::try_from(record.pid).is_ok()
        && query(record.pid).is_some_and(|(command, start)| start == record.process_start && same_command(record, &command))
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists; `pid` was checked to be above 1.
    i32::try_from(pid).is_ok_and(|p| p > 1 && unsafe { libc::kill(p, 0) } == 0)
}

#[cfg(windows)]
fn alive(_pid: u32) -> bool {
    true
}

/// End a process that was just verified to be ours, and wait until it is gone.
fn end(record: &Record) -> Result<(), CommandError> {
    #[cfg(unix)]
    {
        // SAFETY: `verified` accepted the pid (above 1, fits i32) a moment ago.
        unsafe { libc::kill(record.pid as i32, libc::SIGKILL) };
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill").args(["/F", "/PID", &record.pid.to_string()]).creation_flags(0x0800_0000).output();
    }
    let started = Instant::now();
    while verified(record) {
        if started.elapsed() > Duration::from_secs(3) {
            return Err(CommandError::other(tr!("没能停止 svnserve（进程 {pid}）", pid = record.pid)));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

#[derive(Default)]
pub struct Manager {
    inner: Mutex<Option<Running>>,
    /// Where the record lives; without it nothing is recorded and nothing taken over.
    record_dir: Mutex<Option<PathBuf>>,
    /// A recorded svnserve that is not our child, and when it was last verified.
    adopted: Mutex<Option<(Record, Instant)>>,
}

pub static GLOBAL: Manager = Manager { inner: Mutex::new(None), record_dir: Mutex::new(None), adopted: Mutex::new(None) };

impl Manager {
    pub fn new() -> Manager {
        Manager::default()
    }

    pub fn set_record_dir(&self, dir: &Path) {
        if let Ok(mut slot) = self.record_dir.lock() {
            *slot = Some(dir.to_path_buf());
        }
    }

    fn record_file(&self) -> Option<PathBuf> {
        Some(self.record_dir.lock().ok()?.as_ref()?.join(RECORD_FILE))
    }

    fn write_record(&self, record: &Record) {
        let Some(file) = self.record_file() else { return };
        let tmp = file.with_extension("json.tmp");
        // Failing to record only means the server cannot be taken over later.
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_vec(record) {
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, &file);
            }
        }
    }

    fn forget_record(&self) {
        if let Some(file) = self.record_file() {
            let _ = std::fs::remove_file(file);
        }
    }

    /// The svnserve a previous core left running, if the record still describes exactly it.
    /// `fresh` asks the system again; a record that no longer fits is dropped, nothing is killed.
    fn adopted(&self, fresh: bool) -> Option<Record> {
        let mut slot = self.adopted.lock().ok()?;
        if let Some((record, checked)) = slot.as_ref() {
            if !fresh && checked.elapsed() < CHECK_TTL && alive(record.pid) {
                return Some(record.clone());
            }
        }
        *slot = None;
        let file = self.record_file()?;
        let text = std::fs::read(&file).ok()?;
        match serde_json::from_slice::<Record>(&text).ok().filter(verified) {
            Some(record) => {
                *slot = Some((record.clone(), Instant::now()));
                Some(record)
            }
            None => {
                let _ = std::fs::remove_file(&file);
                None
            }
        }
    }

    /// Whether our own svnserve is up as a child (and forget it if it has exited).
    fn child_running(&self) -> bool {
        let Ok(mut guard) = self.inner.lock() else { return false };
        if let Some(r) = guard.as_mut() {
            if matches!(r.child.try_wait(), Ok(None)) {
                return true;
            }
            *guard = None;
            self.forget_record();
        }
        false
    }

    /// Whether our own svnserve is up: a child, or one taken over from the record.
    pub fn is_running(&self) -> bool {
        self.child_running() || self.adopted(false).is_some()
    }

    pub fn status(&self, env: &Env) -> ServerStatus {
        let port = env.cfg.port;
        // Bound to 127.0.0.1 only, nobody on the network can reach it: no LAN addresses to hand out.
        let lan = if env.cfg.listen == "local" { Vec::new() } else { lan_addresses() };
        let mut status = ServerStatus {
            state: "stopped".into(),
            pid: None,
            port,
            root: env.cfg.root.clone(),
            started_at: None,
            uptime_secs: None,
            local_url: base_url("127.0.0.1", port),
            lan_urls: lan.iter().map(|ip| base_url(ip, port)).collect(),
            lan_addresses: lan,
            remote: false,
            manager: None,
            message: None,
            ssh: None,
            fingerprint: None,
        };
        let child = if self.child_running() {
            self.inner.lock().ok().and_then(|g| g.as_ref().map(|r| (r.child.id(), r.port, r.root.clone(), r.started)))
        } else {
            None
        };
        if let Some((pid, port, root, started)) = child.or_else(|| self.adopted(false).map(|r| (r.pid, r.port, r.root, r.started_at))) {
            status.state = "running".into();
            status.pid = Some(pid);
            status.port = port;
            status.root = root;
            status.started_at = Some(started);
            status.uptime_secs = Some((unix_now() - started).max(0));
            status.local_url = base_url("127.0.0.1", port);
            status.lan_urls = status.lan_addresses.iter().map(|ip| base_url(ip, port)).collect();
            return status;
        }
        status.state = match probe_port(port) {
            PortState::Free => "stopped",
            PortState::Svnserve => "external",
            PortState::Other => "port_in_use",
        }
        .into();
        status
    }

    pub fn start(&self, env: &Env) -> NodeResult<ServerStatus> {
        if self.is_running() {
            return Ok(self.status(env));
        }
        let svnserve = tools::require(env.node.as_ref(), "svnserve")?;
        let port = env.cfg.port;
        match probe_port(port) {
            PortState::Free => {}
            PortState::Svnserve => {
                return Err(CommandError::with_kind(
                    ErrorKind::ExternalSvnserve,
                    tr!("端口 {port} 上已经有 svnserve 在运行（不是 OpenSvn 启动的），OpenSvn 不会停止它。", port),
                ))
            }
            PortState::Other => {
                let holder = port_holder(port).map(|h| tr!("占用者：{h}。", h)).unwrap_or_default();
                return Err(CommandError::with_kind(
                    ErrorKind::PortInUse,
                    tr!("端口 {port} 已被其他程序占用。{holder}可以改用别的端口。", port, holder),
                ));
            }
        }
        env.node.mkdir_all(&env.root())?;
        let mut cmd = Command::new(&svnserve.path);
        cmd.args(["-d", "--foreground", "-r", &env.cfg.root, "--listen-port", &port.to_string(), "--listen-host", env.cfg.listen_host()]);
        #[cfg(unix)]
        {
            #[cfg(target_os = "macos")]
            cmd.env("LC_ALL", "en_US.UTF-8");
            #[cfg(not(target_os = "macos"))]
            cmd.env("LC_ALL", "C.UTF-8");
        }
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| CommandError::other(tr!("无法启动 svnserve：{e}", e)))?;
        let errors = Arc::new(Mutex::new(String::new()));
        if let Some(mut stderr) = child.stderr.take() {
            let sink = errors.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 2048];
                while let Ok(n) = stderr.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    if let Ok(mut text) = sink.lock() {
                        if text.len() < 8192 {
                            text.push_str(&String::from_utf8_lossy(&buf[..n]));
                        }
                    }
                }
            });
        }
        // Ready when it accepts connections; failed when it exits first.
        let started = Instant::now();
        loop {
            if let Ok(Some(_)) = child.try_wait() {
                std::thread::sleep(Duration::from_millis(100));
                let text = errors.lock().map(|t| t.trim().to_string()).unwrap_or_default();
                return Err(CommandError::other(tr!("svnserve 启动后马上退出了：{text}", text)));
            }
            let addr = SocketAddr::from(([127, 0, 0, 1], port));
            if TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok() {
                break;
            }
            if started.elapsed() > Duration::from_secs(5) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(CommandError::other(tr!("svnserve 没有在 5 秒内开始监听端口")));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let started = unix_now();
        if let Some((_, process_start)) = self.record_file().and_then(|_| query(child.id())) {
            self.write_record(&Record {
                pid: child.id(),
                port,
                root: env.cfg.root.clone(),
                exe: svnserve.path.clone(),
                listen_host: env.cfg.listen_host().to_string(),
                process_start,
                started_at: started,
            });
        }
        *self.inner.lock().map_err(|_| CommandError::other(tr!("svnserve 状态锁已损坏")))? =
            Some(Running { child, port, root: env.cfg.root.clone(), started });
        Ok(self.status(env))
    }

    /// Stop the svnserve OpenSvn started. Stopping one it did not start is refused.
    pub fn stop(&self, env: &Env) -> NodeResult<ServerStatus> {
        let taken = self.inner.lock().map_err(|_| CommandError::other(tr!("svnserve 状态锁已损坏")))?.take();
        match taken {
            Some(running) => {
                drop(running);
                self.forget_record();
            }
            None => {
                // Verified again right before it is ended: the pid may have been reused.
                if let Some(record) = self.adopted(true) {
                    end(&record)?;
                    self.forget_record();
                    if let Ok(mut slot) = self.adopted.lock() {
                        *slot = None;
                    }
                } else if probe_port(env.cfg.port) == PortState::Svnserve {
                    return Err(CommandError::with_kind(
                        ErrorKind::ExternalSvnserve,
                        tr!("正在运行的 svnserve 不是 OpenSvn 启动的，OpenSvn 不会停止它。"),
                    ));
                }
            }
        }
        Ok(self.status(env))
    }

    /// Stop quietly (the app is going away).
    pub fn shutdown(&self) {
        let child = self.inner.lock().ok().and_then(|mut guard| guard.take());
        if child.is_some() {
            drop(child);
            self.forget_record();
        } else if let Some(record) = self.adopted(true) {
            if end(&record).is_ok() {
                self.forget_record();
            }
        }
    }
}

/// The host part of `svn://host[:port]/repo` URLs for a repository.
pub fn repo_urls(status: &ServerStatus, repo: &str) -> (String, Vec<String>) {
    let local = format!("{}/{repo}", status.local_url);
    (local, status.lan_urls.iter().map(|u| format!("{u}/{repo}")).collect())
}
