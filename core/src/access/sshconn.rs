// svn+ssh: the ssh program svn uses, a connection test with its failures told apart, and trusting
// a host key. OpenSvn original code.
//
// svn+ssh runs `ssh host svnserve -t` as a tunnel. OpenSvn uses the system ssh (or the program the
// user chose) with `BatchMode`, so nothing ever waits for a prompt that has nobody to answer it.
// Keys and known_hosts are the user's own (`~/.ssh`); OpenSvn only reads them, and writes
// known_hosts only to trust a host whose key fingerprint the user confirmed.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;
use tokio::time::timeout;

use crate::svn::error::{AccessExtra, CommandError, ErrorKind, Fingerprint};

/// Which ssh program svn+ssh uses.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SshProgram {
    /// `system` (ssh on the path), `openssh` (the program at `path`), `tortoiseplink` or `custom`.
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default)]
    pub path: Option<String>,
}

fn default_kind() -> String {
    "system".into()
}

impl Default for SshProgram {
    fn default() -> Self {
        SshProgram { kind: default_kind(), path: None }
    }
}

/// Apply the `ssh_program` part of a settings patch.
pub fn apply_patch(current: &SshProgram, patch: &serde_json::Value) -> Result<SshProgram, String> {
    let Some(map) = patch.as_object() else { return Err(tr!("ssh_program 必须是对象")) };
    let mut next = current.clone();
    if let Some(kind) = map.get("kind") {
        match kind.as_str() {
            Some(k @ ("system" | "openssh" | "tortoiseplink" | "custom")) => next.kind = k.to_string(),
            _ => return Err(tr!("ssh_program.kind 只能是 system、openssh、tortoiseplink 或 custom")),
        }
    }
    if let Some(path) = map.get("path") {
        next.path = match path {
            serde_json::Value::Null => None,
            serde_json::Value::String(p) => Some(p.trim().to_string()).filter(|p| !p.is_empty()),
            _ => return Err(tr!("ssh_program.path 必须是字符串或 null")),
        };
    }
    if next.kind != "system" && next.path.is_none() && next.kind != "openssh" {
        return Err(tr!("要给出 ssh 程序的路径"));
    }
    Ok(next)
}

/// The program and the arguments that make it quiet (no prompt) for a direct run.
pub fn program_command(program: &SshProgram) -> (String, Vec<String>) {
    let path = program.path.clone().filter(|p| !p.is_empty());
    match program.kind.as_str() {
        "tortoiseplink" => (path.unwrap_or_else(|| "TortoisePlink.exe".into()), vec!["-batch".into()]),
        "custom" => {
            // The user wrote the whole command (plink gets -batch from them).
            let text = path.unwrap_or_else(|| "ssh".into());
            let mut parts = split_command(&text);
            let exe = if parts.is_empty() { "ssh".to_string() } else { parts.remove(0) };
            (exe, parts)
        }
        _ => (path.unwrap_or_else(|| "ssh".into()), vec!["-o".into(), "BatchMode=yes".into()]),
    }
}

/// Words of a command line: spaces split, double quotes group.
pub fn split_command(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut any = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any || !current.is_empty() {
                    words.push(std::mem::take(&mut current));
                    any = false;
                }
            }
            c => current.push(c),
        }
    }
    if any || !current.is_empty() {
        words.push(current);
    }
    words
}

fn quote_for_svn(word: &str) -> String {
    let word = word.replace('\\', "/");
    if word.contains(' ') {
        format!("\"{word}\"")
    } else {
        word
    }
}

/// The `config:tunnels:ssh` value for svn, or None to leave svn's own choice alone: the user's
/// `[tunnels] ssh` line in their svn config and `SVN_SSH` win when the program setting is the
/// default.
pub fn tunnel_value(program: &SshProgram, svn_config_dir: Option<&Path>) -> Option<String> {
    if program.kind == "system" && program.path.is_none() {
        let configured = svn_config_dir.and_then(|d| std::fs::read_to_string(d.join("config")).ok()).is_some_and(|t| user_tunnel_configured(&t));
        if configured || std::env::var_os("SVN_SSH").is_some() {
            return None;
        }
    }
    let (exe, args) = program_command(program);
    let mut words = vec![quote_for_svn(&exe)];
    words.extend(args.iter().map(|a| quote_for_svn(a)));
    Some(words.join(" "))
}

/// Does the svn config file name an ssh tunnel under `[tunnels]`?
pub fn user_tunnel_configured(config: &str) -> bool {
    let mut in_tunnels = false;
    for line in config.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_tunnels = line.eq_ignore_ascii_case("[tunnels]");
        } else if in_tunnels && !line.starts_with('#') {
            if let Some((name, _)) = line.split_once('=') {
                if name.trim() == "ssh" {
                    return true;
                }
            }
        }
    }
    false
}

// ---- addresses -----------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshTarget {
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
}

/// `svn+ssh://[user@]host[:port]/path`.
pub fn parse_url(url: &str) -> Option<SshTarget> {
    let lower = url.get(..10)?.to_ascii_lowercase();
    if lower != "svn+ssh://" {
        return None;
    }
    let authority = url[10..].split(['/', '?', '#']).next()?;
    let (user, hostport) = match authority.rsplit_once('@') {
        Some((u, h)) => (Some(u.to_string()).filter(|u| !u.is_empty()), h),
        None => (None, authority),
    };
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => (h.to_string(), p.parse().ok()),
        _ => (hostport.to_string(), None),
    };
    (!host.is_empty()).then_some(SshTarget { user, host: host.trim_matches(['[', ']']).to_string(), port })
}

// ---- keys and the agent ---------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyFile {
    pub path: String,
    pub encrypted: bool,
}

/// The tools and places ssh work uses; tests point them at fakes and a temporary home.
#[derive(Debug, Clone)]
pub struct SshTools {
    pub home: PathBuf,
    pub keyscan: String,
    pub keygen: String,
    pub ssh_add: String,
}

impl SshTools {
    pub fn system() -> Self {
        #[cfg(windows)]
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        #[cfg(not(windows))]
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        SshTools { home, keyscan: "ssh-keyscan".into(), keygen: "ssh-keygen".into(), ssh_add: "ssh-add".into() }
    }

    pub fn known_hosts(&self) -> PathBuf {
        self.home.join(".ssh").join("known_hosts")
    }
}

const KEY_NAMES: [&str; 6] = ["id_ed25519", "id_rsa", "id_ecdsa", "id_dsa", "id_ed25519_sk", "id_ecdsa_sk"];

/// The private keys ssh tries by default.
pub fn find_keys(home: &Path) -> Vec<KeyFile> {
    KEY_NAMES
        .iter()
        .filter_map(|name| {
            let path = home.join(".ssh").join(name);
            let text = std::fs::read_to_string(&path).ok()?;
            Some(KeyFile { path: path.to_string_lossy().into_owned(), encrypted: key_is_encrypted(&text) })
        })
        .collect()
}

fn b64_value(c: u8) -> Option<u32> {
    match c {
        b'A'..=b'Z' => Some(u32::from(c - b'A')),
        b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn b64_decode(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let Some(v) = b64_value(c) else { continue };
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

/// Does the private key file ask for a passphrase?
pub fn key_is_encrypted(text: &str) -> bool {
    if text.contains("ENCRYPTED") {
        return true;
    }
    if !text.contains("BEGIN OPENSSH PRIVATE KEY") {
        return false;
    }
    let body: String = text.lines().filter(|l| !l.starts_with("-----")).collect();
    let data = b64_decode(&body);
    let magic = b"openssh-key-v1\0";
    if !data.starts_with(magic) || data.len() < magic.len() + 4 {
        return false;
    }
    let at = magic.len();
    let len = u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]) as usize;
    data.get(at + 4..at + 4 + len).is_some_and(|cipher| cipher != b"none")
}

async fn run_tool(program: &str, args: &[&str], stdin: Option<&str>, limit: Duration) -> Option<(bool, String, String)> {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let mut child = cmd.spawn().ok()?;
    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        use tokio::io::AsyncWriteExt;
        let data = text.as_bytes().to_vec();
        tokio::spawn(async move {
            let _ = pipe.write_all(&data).await;
            let _ = pipe.shutdown().await;
        });
    }
    let output = timeout(limit, child.wait_with_output()).await.ok()?.ok()?;
    Some((output.status.success(), String::from_utf8_lossy(&output.stdout).into_owned(), String::from_utf8_lossy(&output.stderr).into_owned()))
}

/// Does ssh-agent hold any identity?
pub async fn agent_has_keys(tools: &SshTools) -> bool {
    matches!(run_tool(&tools.ssh_add, &["-l"], None, Duration::from_secs(5)).await, Some((true, out, _)) if !out.trim().is_empty())
}

/// What the failure classifier needs to know about this computer.
#[derive(Debug, Clone, Default)]
pub struct SshEnv {
    pub keys: Vec<KeyFile>,
    pub agent_keys: bool,
}

pub async fn current_env(tools: &SshTools) -> SshEnv {
    SshEnv { keys: find_keys(&tools.home), agent_keys: agent_has_keys(tools).await }
}

// ---- failures -----------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SshProblem {
    HostUnknown { fingerprint: Option<Fingerprint> },
    /// `known_hosts` is the `file:line` of the old record, when ssh said.
    HostChanged { fingerprint: Option<Fingerprint>, known_hosts: Option<String> },
    NoKey,
    KeyLocked,
    KeyRejected,
    Unreachable,
}

impl SshProblem {
    pub fn kind(&self) -> ErrorKind {
        match self {
            SshProblem::HostUnknown { .. } => ErrorKind::SshHostUnknown,
            SshProblem::HostChanged { .. } => ErrorKind::SshHostChanged,
            SshProblem::NoKey => ErrorKind::SshNoKey,
            SshProblem::KeyLocked => ErrorKind::SshKeyLocked,
            SshProblem::KeyRejected => ErrorKind::SshAuthFailed,
            SshProblem::Unreachable => ErrorKind::SshUnreachable,
        }
    }
}

/// `SHA256:xxx` (with its key type when the text names one) from ssh's or plink's output.
pub fn parse_fingerprint(text: &str) -> Option<Fingerprint> {
    let at = text.find("SHA256:")?;
    let sha: String = text[at + 7..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '+' || *c == '/').collect();
    if sha.len() < 20 {
        return None;
    }
    let before = &text[..at];
    let algo = ["ED25519", "ECDSA", "RSA", "DSA"]
        .iter()
        .filter_map(|a| before.rfind(a).map(|i| (i, *a)))
        .max_by_key(|(i, _)| *i)
        .map(|(_, a)| a.to_string())
        .or_else(|| {
            let lower = before.to_ascii_lowercase();
            [("ssh-ed25519", "ED25519"), ("ecdsa-sha2", "ECDSA"), ("ssh-rsa", "RSA")].iter().find(|(k, _)| lower.contains(k)).map(|(_, a)| a.to_string())
        })
        .unwrap_or_default();
    Some(Fingerprint { algo, sha256: sha.trim_end_matches('=').to_string() })
}

/// What a failed ssh (or svn running ssh) printed, as one of the known problems; None when it is
/// none of them.
pub fn classify(stderr: &str, env: &SshEnv) -> Option<SshProblem> {
    let lower = stderr.to_ascii_lowercase();
    if stderr.contains("REMOTE HOST IDENTIFICATION HAS CHANGED") || lower.contains("host key does not match") || lower.contains("potential security breach") {
        let known_hosts = stderr.lines().find_map(|l| l.split("Offending ").nth(1)).and_then(|rest| rest.split(" in ").nth(1)).map(|s| s.trim().trim_end_matches(':').to_string());
        let fingerprint = stderr.find("The fingerprint for the").and_then(|i| parse_fingerprint(&stderr[i..])).or_else(|| parse_fingerprint(stderr));
        return Some(SshProblem::HostChanged { fingerprint, known_hosts });
    }
    if stderr.contains("Host key verification failed") || lower.contains("host key is not cached") || lower.contains("no host key is known") || lower.contains("the server's host key is not cached") {
        return Some(SshProblem::HostUnknown { fingerprint: parse_fingerprint(stderr) });
    }
    if stderr.contains("Permission denied (") || lower.contains("no supported authentication methods") || lower.contains("permission denied, please try again") {
        return Some(if env.keys.is_empty() && !env.agent_keys {
            SshProblem::NoKey
        } else if !env.agent_keys && env.keys.iter().all(|k| k.encrypted) {
            SshProblem::KeyLocked
        } else {
            SshProblem::KeyRejected
        });
    }
    const UNREACHABLE: [&str; 8] = ["connection refused", "connection timed out", "operation timed out", "could not resolve hostname", "no route to host", "network is unreachable", "connection reset", "unable to open connection"];
    if UNREACHABLE.iter().any(|p| lower.contains(p)) {
        return Some(SshProblem::Unreachable);
    }
    None
}

fn message_for(problem: &SshProblem, host: &str) -> String {
    match problem {
        SshProblem::HostUnknown { .. } => tr!("还没有信任主机 {host}", host),
        SshProblem::HostChanged { .. } => tr!("主机 {host} 的指纹和上次记录的不一样", host),
        SshProblem::NoKey => tr!("这台电脑上还没有 ssh 密钥"),
        SshProblem::KeyLocked => tr!("密钥有口令，ssh 在后台用不了"),
        SshProblem::KeyRejected => tr!("服务器 {host} 没有接受你的密钥", host),
        SshProblem::Unreachable => tr!("连不上 {host}", host),
    }
}

/// The error for a problem, with what the dialogs show.
pub fn problem_error(problem: &SshProblem, target: &SshTarget, command: &str, output: &str, env: &SshEnv) -> CommandError {
    let mut error = CommandError::with_kind(problem.kind(), message_for(problem, &target.host)).with_access(|a: &mut AccessExtra| {
        a.ssh_host = Some(target.host.clone());
        a.ssh_user = target.user.clone();
        a.ssh_port = target.port;
        a.ssh_command = Some(command.to_string());
        a.ssh_output = Some(output.trim().to_string());
        a.key_files = env.keys.iter().map(|k| k.path.clone()).collect();
    });
    match problem {
        SshProblem::HostUnknown { fingerprint } => error = error.with_remote(|r| r.fingerprint = fingerprint.clone()),
        SshProblem::HostChanged { fingerprint, known_hosts } => {
            error = error.with_remote(|r| {
                r.fingerprint = fingerprint.clone();
                r.path = known_hosts.clone();
                r.fix_command = Some(format!("ssh-keygen -R {}", host_for_keygen(&target.host, target.port)));
            })
        }
        _ => {}
    }
    error
}

/// How known_hosts names a host: `host`, or `[host]:port` for a port other than 22.
pub fn known_hosts_name(host: &str, port: Option<u16>) -> String {
    match port {
        Some(p) if p != 22 => format!("[{host}]:{p}"),
        _ => host.to_string(),
    }
}

fn host_for_keygen(host: &str, port: Option<u16>) -> String {
    known_hosts_name(host, port)
}

/// Refine an svn failure whose text is ssh's own: `kind` and the details the ssh dialogs need.
/// svn prints ssh's stderr as it is, then `svn: E170013: Unable to connect to a repository at URL 'svn+ssh://…'`.
pub fn annotate_svn_failure(error: &mut CommandError, text: &str) {
    if !text.contains("svn+ssh://") && !text.contains("Host key verification failed") && !text.contains("Permission denied (") {
        return;
    }
    let tools = SshTools::system();
    let env = SshEnv { keys: find_keys(&tools.home), agent_keys: blocking_agent_has_keys(&tools) };
    let Some(problem) = classify(text, &env) else { return };
    let url = text.find("svn+ssh://").map(|i| text[i..].split(['\'', ' ', '\n']).next().unwrap_or("").to_string());
    let target = url.as_deref().and_then(parse_url).unwrap_or(SshTarget { user: None, host: String::new(), port: None });
    let detailed = problem_error(&problem, &target, "", text, &env);
    error.kind = detailed.kind;
    error.access = detailed.access;
    error.remote = detailed.remote;
}

fn blocking_agent_has_keys(tools: &SshTools) -> bool {
    std::process::Command::new(&tools.ssh_add)
        .arg("-l")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|o| o.status.success() && !o.stdout.is_empty())
        .unwrap_or(false)
}

// ---- the connection test --------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SshTestResult {
    pub ok: bool,
    pub host: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    /// The command that was run, to show.
    pub command: String,
    /// The key the server accepted (`Server accepts key:`), when ssh said.
    pub key_used: Option<String>,
    /// The keys ssh offered.
    pub keys_tried: Vec<String>,
}

fn display_command(exe: &str, args: &[String]) -> String {
    std::iter::once(exe.to_string()).chain(args.iter().cloned()).map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a }).collect::<Vec<_>>().join(" ")
}

/// Build the arguments of a direct `ssh … svnserve -t` for the target.
pub fn test_args(program: &SshProgram, target: &SshTarget) -> (String, Vec<String>) {
    let (exe, mut args) = program_command(program);
    let plink = program.kind == "tortoiseplink" || exe.to_ascii_lowercase().contains("plink");
    if plink {
        if let Some(port) = target.port {
            args.extend(["-P".into(), port.to_string()]);
        }
    } else {
        args.extend(["-o".into(), "ConnectTimeout=10".into(), "-v".into()]);
        if let Some(port) = target.port {
            args.extend(["-p".into(), port.to_string()]);
        }
    }
    if let Some(user) = &target.user {
        args.extend(["-l".into(), user.clone()]);
    }
    args.extend([target.host.clone(), "svnserve".into(), "-t".into()]);
    (exe, args)
}

/// Connect once the way svn would (`ssh host svnserve -t`) and wait for svnserve's greeting.
pub async fn test(url: &str, program: &SshProgram, tools: &SshTools) -> Result<SshTestResult, CommandError> {
    let target = parse_url(url).ok_or_else(|| CommandError::with_kind(ErrorKind::InvalidValue, tr!("不是 svn+ssh 地址")))?;
    let (exe, args) = test_args(program, &target);
    let command = display_command(&exe, &args);
    let mut cmd = Command::new(&exe);
    cmd.args(&args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let mut child = cmd.spawn().map_err(|e| CommandError::with_kind(ErrorKind::ToolNotFound, tr!("没有找到 ssh 程序 {exe}：{e}", exe, e)))?;
    let stdin = child.stdin.take();
    let mut stderr = child.stderr.take();
    let stdout = child.stdout.take();
    let err_task = tokio::spawn(async move {
        let mut text = String::new();
        if let Some(pipe) = stderr.as_mut() {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf).await;
            text = String::from_utf8_lossy(&buf).into_owned();
        }
        text
    });
    let greeted = async {
        let mut lines = BufReader::new(stdout?).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if line.trim_start().starts_with("( success") {
                return Some(());
            }
        }
        None
    };
    let outcome = timeout(Duration::from_secs(25), greeted).await;
    let connected = matches!(outcome, Ok(Some(())));
    // The handshake is all that was wanted: ending stdin ends svnserve, the process is stopped.
    drop(stdin);
    if connected {
        let _ = child.kill().await;
        let text = timeout(Duration::from_secs(2), err_task).await.ok().and_then(Result::ok).unwrap_or_default();
        let key_used = text.lines().rev().find_map(|l| l.split("Server accepts key: ").nth(1)).map(|k| k.trim().to_string());
        let keys_tried = text.lines().filter_map(|l| l.split("Offering public key: ").nth(1)).map(|k| k.trim().to_string()).collect();
        return Ok(SshTestResult { ok: true, host: target.host, user: target.user, port: target.port, command, key_used, keys_tried });
    }
    let _ = child.kill().await;
    let text = timeout(Duration::from_secs(3), err_task).await.ok().and_then(Result::ok).unwrap_or_default();
    let env = current_env(tools).await;
    match classify(&text, &env) {
        Some(mut problem) => {
            fill_fingerprints(&mut problem, &target, tools).await;
            let mut error = problem_error(&problem, &target, &command, &text, &env);
            if let SshProblem::HostChanged { .. } = &problem {
                if let Some(old) = known_fingerprints(tools, &target.host, target.port).await.into_iter().next() {
                    error = error.with_remote(|r| r.old_fingerprint = Some(old));
                }
            }
            Err(error)
        }
        None => {
            let message = text.lines().map(str::trim).rfind(|l| !l.is_empty() && !l.starts_with("debug1:")).map_or_else(|| tr!("ssh 没有连上"), str::to_string);
            Err(CommandError::other(message).with_access(|a| {
                a.ssh_host = Some(target.host.clone());
                a.ssh_command = Some(command.clone());
                a.ssh_output = Some(text.trim().to_string());
            }))
        }
    }
}

/// An unknown or changed host without a fingerprint in ssh's output: ask the server for its key.
async fn fill_fingerprints(problem: &mut SshProblem, target: &SshTarget, tools: &SshTools) {
    let missing = matches!(problem, SshProblem::HostUnknown { fingerprint: None } | SshProblem::HostChanged { fingerprint: None, .. });
    if !missing {
        return;
    }
    let found = scan_host(tools, &target.host, target.port).await.ok().and_then(|keys| keys.into_iter().next()).map(|k| k.fingerprint);
    match problem {
        SshProblem::HostUnknown { fingerprint } | SshProblem::HostChanged { fingerprint, .. } => *fingerprint = found,
        _ => {}
    }
}

// ---- host keys -----------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedKey {
    pub line: String,
    pub fingerprint: Fingerprint,
}

/// `ssh-keygen -lf -` of one known_hosts style line.
async fn fingerprint_of_line(tools: &SshTools, line: &str) -> Option<Fingerprint> {
    let (ok, out, _) = run_tool(&tools.keygen, &["-l", "-f", "-"], Some(&format!("{line}\n")), Duration::from_secs(5)).await?;
    if !ok {
        return None;
    }
    let first = out.lines().next()?;
    let sha = first.split_whitespace().find(|w| w.starts_with("SHA256:"))?;
    let algo = first.rsplit('(').next().map(|a| a.trim_end_matches(')').trim().to_string()).unwrap_or_default();
    Some(Fingerprint { algo, sha256: sha.trim_start_matches("SHA256:").trim_end_matches('=').to_string() })
}

/// Ask the host for its public keys (`ssh-keyscan`).
pub async fn scan_host(tools: &SshTools, host: &str, port: Option<u16>) -> Result<Vec<ScannedKey>, CommandError> {
    let mut args: Vec<String> = vec!["-T".into(), "10".into(), "-t".into(), "ed25519,ecdsa,rsa".into()];
    if let Some(p) = port {
        args.extend(["-p".into(), p.to_string()]);
    }
    args.push(host.to_string());
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (_, out, err) = run_tool(&tools.keyscan, &refs, None, Duration::from_secs(20))
        .await
        .ok_or_else(|| CommandError::with_kind(ErrorKind::SshUnreachable, tr!("没能取得 {host} 的主机密钥", host)))?;
    let mut keys = Vec::new();
    for line in out.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if let Some(fingerprint) = fingerprint_of_line(tools, line).await {
            keys.push(ScannedKey { line: line.to_string(), fingerprint });
        }
    }
    if keys.is_empty() {
        let why = err.lines().map(str::trim).rfind(|l| !l.is_empty() && !l.starts_with('#')).map_or_else(|| tr!("主机没有回应"), str::to_string);
        return Err(CommandError::with_kind(ErrorKind::SshUnreachable, tr!("没能取得 {host} 的主机密钥：{why}", host, why)));
    }
    Ok(keys)
}

/// The fingerprints known_hosts holds for the host.
pub async fn known_fingerprints(tools: &SshTools, host: &str, port: Option<u16>) -> Vec<Fingerprint> {
    let file = tools.known_hosts();
    if !file.is_file() {
        return Vec::new();
    }
    let name = known_hosts_name(host, port);
    let file_text = file.to_string_lossy().into_owned();
    let Some((true, out, _)) = run_tool(&tools.keygen, &["-F", &name, "-f", &file_text], None, Duration::from_secs(5)).await else { return Vec::new() };
    let mut found = Vec::new();
    for line in out.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if let Some(fp) = fingerprint_of_line(tools, line).await {
            found.push(fp);
        }
    }
    found
}

fn normalize_fingerprint(text: &str) -> String {
    text.trim().trim_start_matches("SHA256:").trim_end_matches('=').to_string()
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TrustResult {
    /// `trusted` (written to known_hosts) or `already_trusted`.
    pub state: &'static str,
    pub fingerprint: Fingerprint,
}

/// Trust the host key whose fingerprint the user confirmed: it is written to known_hosts only when
/// the host is not known yet and the server's key has exactly this fingerprint. A host that is known
/// with another key is never touched.
pub async fn trust_host(tools: &SshTools, host: &str, port: Option<u16>, fingerprint: &str) -> Result<TrustResult, CommandError> {
    let wanted = normalize_fingerprint(fingerprint);
    if wanted.len() < 20 || host.trim().is_empty() {
        return Err(CommandError::with_kind(ErrorKind::InvalidValue, tr!("要给出主机和它的指纹")));
    }
    let known = known_fingerprints(tools, host, port).await;
    if !known.is_empty() {
        return match known.into_iter().find(|k| k.sha256 == wanted) {
            Some(same) => Ok(TrustResult { state: "already_trusted", fingerprint: same }),
            None => Err(CommandError::with_kind(ErrorKind::SshHostChanged, tr!("主机 {host} 已经记录了另一把密钥，不能在这里信任新的", host))
                .with_remote(|r| r.fingerprint = Some(Fingerprint { algo: String::new(), sha256: wanted.clone() }))),
        };
    }
    let scanned = scan_host(tools, host, port).await?;
    let Some(matching) = scanned.iter().find(|k| k.fingerprint.sha256 == wanted) else {
        let shown = scanned.first().map(|k| k.fingerprint.clone());
        return Err(CommandError::with_kind(ErrorKind::SshHostChanged, tr!("主机 {host} 现在给出的指纹和你核对过的不一样，没有信任", host))
            .with_remote(|r| {
                r.fingerprint = shown;
                r.old_fingerprint = Some(Fingerprint { algo: String::new(), sha256: wanted.clone() });
            }));
    };
    append_known_host(&tools.known_hosts(), &matching.line)?;
    Ok(TrustResult { state: "trusted", fingerprint: matching.fingerprint.clone() })
}

fn append_known_host(file: &Path, line: &str) -> Result<(), CommandError> {
    use std::io::Write;
    let dir = file.parent().ok_or_else(|| CommandError::other(tr!("找不到 .ssh 目录")))?;
    if !dir.exists() {
        std::fs::create_dir_all(dir).map_err(|e| CommandError::other(tr!("无法创建 {path}：{e}", path = dir.display(), e)))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
    }
    let existing = std::fs::read_to_string(file).unwrap_or_default();
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut out = options.open(file).map_err(|e| CommandError::other(tr!("无法写入 known_hosts：{e}", e)))?;
    let prefix = if existing.is_empty() || existing.ends_with('\n') { "" } else { "\n" };
    out.write_all(format!("{prefix}{line}\n").as_bytes()).map_err(|e| CommandError::other(tr!("无法写入 known_hosts：{e}", e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_split_into_user_host_and_port() {
        assert_eq!(parse_url("svn+ssh://lin@svn.example.cn:2222/repos/x"), Some(SshTarget { user: Some("lin".into()), host: "svn.example.cn".into(), port: Some(2222) }));
        assert_eq!(parse_url("svn+ssh://svn.example.cn/repos"), Some(SshTarget { user: None, host: "svn.example.cn".into(), port: None }));
        assert_eq!(parse_url("https://x/y"), None);
        assert_eq!(known_hosts_name("h", Some(2222)), "[h]:2222");
        assert_eq!(known_hosts_name("h", Some(22)), "h");
    }

    #[test]
    fn words_of_a_command_keep_quoted_paths() {
        assert_eq!(split_command("\"C:/Program Files/PuTTY/plink.exe\" -batch -ssh"), ["C:/Program Files/PuTTY/plink.exe", "-batch", "-ssh"]);
        assert_eq!(split_command("ssh  -o BatchMode=yes"), ["ssh", "-o", "BatchMode=yes"]);
    }

    #[test]
    fn the_tunnel_option_follows_the_chosen_program() {
        let plink = SshProgram { kind: "tortoiseplink".into(), path: Some("C:\\Program Files\\TortoiseSVN\\bin\\TortoisePlink.exe".into()) };
        assert_eq!(tunnel_value(&plink, None).unwrap(), "\"C:/Program Files/TortoiseSVN/bin/TortoisePlink.exe\" -batch");
        let open = SshProgram { kind: "openssh".into(), path: Some("/usr/bin/ssh".into()) };
        assert_eq!(tunnel_value(&open, None).unwrap(), "/usr/bin/ssh -o BatchMode=yes");
        // The default leaves a tunnel the user configured themselves alone.
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("config"), "[tunnels]\nssh = ssh -i /k\n").unwrap();
        if std::env::var_os("SVN_SSH").is_none() {
            assert_eq!(tunnel_value(&SshProgram::default(), Some(dir.path())), None);
            assert_eq!(tunnel_value(&SshProgram::default(), None).unwrap(), "ssh -o BatchMode=yes");
        }
        assert!(user_tunnel_configured("[miscellany]\nx=1\n[tunnels]\n# ssh = x\nssh = ssh\n"));
        assert!(!user_tunnel_configured("[tunnels]\n# ssh = x\nrsh = rsh\n"));
    }

    #[test]
    fn program_patch_is_checked() {
        let base = SshProgram::default();
        let next = apply_patch(&base, &serde_json::json!({"kind": "tortoiseplink", "path": " C:/p.exe "})).unwrap();
        assert_eq!((next.kind.as_str(), next.path.as_deref()), ("tortoiseplink", Some("C:/p.exe")));
        assert!(apply_patch(&base, &serde_json::json!({"kind": "telnet"})).is_err());
        assert!(apply_patch(&base, &serde_json::json!({"kind": "custom"})).is_err());
        assert!(apply_patch(&base, &serde_json::json!("x")).is_err());
    }

    const UNKNOWN: &str = "Host key verification failed.\nsvn: E170013: Unable to connect to a repository at URL 'svn+ssh://svn.example.cn/repos/x'\nsvn: E210002: Network connection closed unexpectedly\n";
    const CHANGED: &str = "@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@\n@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @\n@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@\nIT IS POSSIBLE THAT SOMEONE IS DOING SOMETHING NASTY!\nThe fingerprint for the ED25519 key sent by the remote host is\nSHA256:abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG.\nPlease contact your system administrator.\nOffending ECDSA key in /home/u/.ssh/known_hosts:3\nHost key verification failed.\n";
    const DENIED: &str = "lin@svn.example.cn: Permission denied (publickey).\n";

    fn env(keys: &[(&str, bool)], agent: bool) -> SshEnv {
        SshEnv { keys: keys.iter().map(|(p, e)| KeyFile { path: (*p).into(), encrypted: *e }).collect(), agent_keys: agent }
    }

    #[test]
    fn failures_are_told_apart() {
        let none = env(&[], false);
        assert!(matches!(classify(UNKNOWN, &none), Some(SshProblem::HostUnknown { fingerprint: None })));
        match classify(CHANGED, &none) {
            Some(SshProblem::HostChanged { fingerprint: Some(fp), known_hosts: Some(at) }) => {
                assert_eq!(fp.algo, "ED25519");
                assert_eq!(fp.sha256, "abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG");
                assert_eq!(at, "/home/u/.ssh/known_hosts:3");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(classify(DENIED, &none), Some(SshProblem::NoKey));
        assert_eq!(classify(DENIED, &env(&[("k", true)], false)), Some(SshProblem::KeyLocked));
        assert_eq!(classify(DENIED, &env(&[("k", true)], true)), Some(SshProblem::KeyRejected));
        assert_eq!(classify(DENIED, &env(&[("k", false)], false)), Some(SshProblem::KeyRejected));
        assert_eq!(classify("ssh: connect to host h port 22: Connection refused\n", &none), Some(SshProblem::Unreachable));
        assert_eq!(classify("ssh: Could not resolve hostname nope: nodename nor servname provided", &none), Some(SshProblem::Unreachable));
        assert_eq!(classify("something else entirely", &none), None);
        // plink
        assert!(matches!(classify("The host key is not cached for this server:\n  h (port 22)\nssh-ed25519 255 SHA256:abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG\n", &none), Some(SshProblem::HostUnknown { fingerprint: Some(_) })));
        assert_eq!(classify("Unable to authenticate\nNo supported authentication methods available (server sent: publickey)", &none), Some(SshProblem::NoKey));
    }

    #[test]
    fn problems_become_errors_with_the_dialog_details() {
        let target = SshTarget { user: Some("lin".into()), host: "svn.example.cn".into(), port: None };
        let fp = Fingerprint { algo: "ED25519".into(), sha256: "AAAA".into() };
        let error = problem_error(&SshProblem::HostUnknown { fingerprint: Some(fp.clone()) }, &target, "ssh -l lin h svnserve -t", "raw", &env(&[], false));
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["kind"], "ssh_host_unknown");
        assert_eq!(json["fingerprint"]["sha256"], "AAAA");
        assert_eq!(json["ssh_host"], "svn.example.cn");
        assert_eq!(json["ssh_user"], "lin");
        assert_eq!(json["ssh_command"], "ssh -l lin h svnserve -t");
        let changed = problem_error(&SshProblem::HostChanged { fingerprint: Some(fp), known_hosts: Some("/x/known_hosts:2".into()) }, &target, "c", "raw", &env(&[], false));
        let json = serde_json::to_value(&changed).unwrap();
        assert_eq!(json["kind"], "ssh_host_changed");
        assert_eq!(json["fix_command"], "ssh-keygen -R svn.example.cn");
        assert_eq!(json["path"], "/x/known_hosts:2");
        for (problem, kind) in [(SshProblem::NoKey, "ssh_no_key"), (SshProblem::KeyLocked, "ssh_key_locked"), (SshProblem::KeyRejected, "ssh_auth_failed"), (SshProblem::Unreachable, "ssh_unreachable")] {
            assert_eq!(serde_json::to_value(problem_error(&problem, &target, "c", "raw", &env(&[], false))).unwrap()["kind"], kind);
        }
    }

    #[test]
    fn svn_failures_that_are_really_ssh_ones_change_kind() {
        let mut error = CommandError::from(crate::svn::executor::SvnError::CommandFailed(UNKNOWN.into()));
        // `annotate` ran inside `from`: the kind is the ssh one, with the host from the address.
        assert_eq!(error.kind, ErrorKind::SshHostUnknown);
        assert_eq!(error.access.as_ref().and_then(|a| a.ssh_host.clone()).as_deref(), Some("svn.example.cn"));
        error.kind = ErrorKind::Other;
    }

    #[test]
    fn encrypted_keys_are_recognized() {
        assert!(key_is_encrypted("-----BEGIN RSA PRIVATE KEY-----\nProc-Type: 4,ENCRYPTED\nDEK-Info: AES-128-CBC,x\n"));
        assert!(!key_is_encrypted("-----BEGIN RSA PRIVATE KEY-----\nMIIE\n"));
        // openssh-key-v1, cipher "none" / "aes256-ctr"
        let build = |cipher: &str| {
            let mut data = b"openssh-key-v1\0".to_vec();
            data.extend((cipher.len() as u32).to_be_bytes());
            data.extend(cipher.as_bytes());
            data.extend([0u8; 8]);
            data
        };
        let b64 = |data: &[u8]| {
            let table = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut out = String::new();
            for chunk in data.chunks(3) {
                let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
                for i in 0..4 {
                    if i <= chunk.len() {
                        out.push(table[(n >> (18 - 6 * i)) as usize & 63] as char);
                    }
                }
            }
            out
        };
        for (cipher, encrypted) in [("none", false), ("aes256-ctr", true)] {
            let text = format!("-----BEGIN OPENSSH PRIVATE KEY-----\n{}\n-----END OPENSSH PRIVATE KEY-----\n", b64(&build(cipher)));
            assert_eq!(key_is_encrypted(&text), encrypted, "{cipher}");
        }
    }
}
