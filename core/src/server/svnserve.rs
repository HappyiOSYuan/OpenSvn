// OpenSvn original code. The svnserve OpenSvn runs as a foreground child process (it stops
// with the app), the port probe that tells our svnserve from somebody else's, and the
// addresses clients can use.

use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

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

#[derive(Default)]
pub struct Manager {
    inner: Mutex<Option<Running>>,
}

pub static GLOBAL: Manager = Manager { inner: Mutex::new(None) };

impl Manager {
    pub fn new() -> Manager {
        Manager::default()
    }

    /// Whether our own svnserve is up (and forget it if it has exited).
    pub fn is_running(&self) -> bool {
        let Ok(mut guard) = self.inner.lock() else { return false };
        if let Some(r) = guard.as_mut() {
            if matches!(r.child.try_wait(), Ok(None)) {
                return true;
            }
            *guard = None;
        }
        false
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
        if self.is_running() {
            if let Ok(guard) = self.inner.lock() {
                if let Some(r) = guard.as_ref() {
                    status.state = "running".into();
                    status.pid = Some(r.child.id());
                    status.port = r.port;
                    status.root = r.root.clone();
                    status.started_at = Some(r.started);
                    status.uptime_secs = Some((unix_now() - r.started).max(0));
                    status.local_url = base_url("127.0.0.1", r.port);
                    status.lan_urls = status.lan_addresses.iter().map(|ip| base_url(ip, r.port)).collect();
                    return status;
                }
            }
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
        *self.inner.lock().map_err(|_| CommandError::other(tr!("svnserve 状态锁已损坏")))? =
            Some(Running { child, port, root: env.cfg.root.clone(), started: unix_now() });
        Ok(self.status(env))
    }

    /// Stop the svnserve OpenSvn started. Stopping one it did not start is refused.
    pub fn stop(&self, env: &Env) -> NodeResult<ServerStatus> {
        let taken = self.inner.lock().map_err(|_| CommandError::other(tr!("svnserve 状态锁已损坏")))?.take();
        match taken {
            Some(running) => drop(running),
            None => {
                if probe_port(env.cfg.port) == PortState::Svnserve {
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
        if let Ok(mut guard) = self.inner.lock() {
            guard.take();
        }
    }
}

/// The host part of `svn://host[:port]/repo` URLs for a repository.
pub fn repo_urls(status: &ServerStatus, repo: &str) -> (String, Vec<String>) {
    let local = format!("{}/{repo}", status.local_url);
    (local, status.lan_urls.iter().map(|u| format!("{u}/{repo}")).collect())
}
