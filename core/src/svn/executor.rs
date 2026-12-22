// Adapted from OrcaSVN (MIT) src/svn/executor.rs.
// Copyright (c) 2026 VoidOrca. See THIRD_PARTY_NOTICES.md.
// Changes: Windows runtime/encoding hooks removed (M2); the executable path is
// set by `locate.rs` via `configure_svn_executable`.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;
use thiserror::Error;
use tokio::process::Command;
use tokio::sync::Notify;
use tokio::time::timeout;

use crate::extras::cmdlog::Run;

pub const SVN_TIMEOUT: Duration = Duration::from_secs(120);
static SVN_EXECUTABLE: OnceLock<RwLock<PathBuf>> = OnceLock::new();

fn command_failed(detail: &str) -> String {
    tr!("SVN 命令执行失败：{detail}", detail)
}

fn parse_failed(detail: &str) -> String {
    tr!("解析输出失败：{detail}", detail)
}

fn bad_argument(detail: &str) -> String {
    tr!("无效的 SVN 参数：{detail}", detail)
}

#[derive(Error, Debug)]
pub enum SvnError {
    #[error("{}", command_failed(.0))]
    CommandFailed(String),
    #[error("{}", tr!("SVN 未安装或不在 PATH 中"))]
    SvnNotFound,
    #[error("{}", parse_failed(.0))]
    ParseError(String),
    #[error("{}", bad_argument(.0))]
    InvalidArguments(String),
    #[error("{}", tr!("SVN 操作超时"))]
    Timeout,
    #[error("{0}")]
    EmptyOutput(String),
    #[error("{}", tr!("操作已取消"))]
    Cancelled,
    #[error("{0}")]
    Binary(String),
    #[error("{0}")]
    DestNotEmpty(String),
    /// A refusal with a ready-made message for the user (no prefix added).
    #[error("{0}")]
    Refused(String),
    /// The local snapshot could not be written, so the operation was not run.
    #[error("{0}")]
    SnapshotFailed(String),
    /// The working copy has unresolved conflicts that block the operation.
    #[error("{0}")]
    HasConflicts(String),
    /// A changelist, branch or tag with this name already exists.
    #[error("{0}")]
    DuplicateName(String),
    /// A branch or tag name with characters svn paths should not carry.
    #[error("{0}")]
    InvalidName(String),
    /// The working copy has local changes that block a merge.
    #[error("{0}")]
    NotClean(String),
    /// The working copy mixes revisions, which blocks a merge.
    #[error("{0}")]
    MixedRevisions(String),
    /// A path (a parent directory, a source) does not exist in the repository.
    #[error("{0}")]
    PathNotFound(String),
    /// The revision is not in the working copy yet (newer than its revision), so it cannot be reverted.
    #[error("{0}")]
    NotInWorkingCopy(String),
    /// The new address belongs to another repository (different UUID).
    #[error("{0}")]
    UuidMismatch(String),
    /// An error that already is the frontend's: kind and details decided by the caller.
    #[error("{}", .0.message)]
    Structured(Box<super::error::CommandError>),
}

pub async fn execute_svn(args: &[&str], path: Option<&str>) -> Result<String, SvnError> {
    let executable = current_svn_executable()?;
    execute_svn_inner(executable, args, path).await
}

/// Like `execute_svn`, but returns stdout as it is (file content: `svn cat`), without a lossy
/// UTF-8 conversion.
pub async fn execute_svn_bytes(args: &[&str], path: Option<&str>) -> Result<Vec<u8>, SvnError> {
    let run = Run::begin(&logged_args(args), path);
    let result = execute_svn_bytes_run(args, path).await;
    match &result {
        Ok(data) => run.ok_binary(data.len()),
        Err(error) => run.fail(error),
    }
    result
}

async fn execute_svn_bytes_run(args: &[&str], path: Option<&str>) -> Result<Vec<u8>, SvnError> {
    let executable = current_svn_executable()?;
    let args_vec: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let mut cmd = Command::new(&executable);
    cmd.args(build_command_args(&args_vec));
    apply_common(&mut cmd, path);
    let output = timeout(SVN_TIMEOUT, cmd.output()).await.map_err(|_| SvnError::Timeout)?.map_err(map_spawn_error)?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(wc_format_failure(
            SvnError::CommandFailed(format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))),
            path,
        ))
    }
}

/// Like `execute_svn_bytes`, but reads at most `max_bytes` of stdout: a bigger file (`svn cat`)
/// is cut there, svn is stopped and the flag says so. Returns `(bytes, truncated)`.
pub async fn execute_svn_head(
    args: &[&str],
    path: Option<&str>,
    stdin: Option<&str>,
    max_bytes: usize,
) -> Result<(Vec<u8>, bool), SvnError> {
    let run = Run::begin(&logged_args(args), path);
    let result = execute_svn_head_run(args, path, stdin, max_bytes).await;
    match &result {
        Ok((data, _)) => run.ok_binary(data.len()),
        Err(error) => run.fail(error),
    }
    result
}

async fn execute_svn_head_run(
    args: &[&str],
    path: Option<&str>,
    stdin: Option<&str>,
    max_bytes: usize,
) -> Result<(Vec<u8>, bool), SvnError> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let executable = current_svn_executable()?;
    let args_vec: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let mut cmd = Command::new(&executable);
    cmd.args(build_command_args(&args_vec));
    apply_common(&mut cmd, path);
    cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = cmd.spawn().map_err(map_spawn_error)?;
    if let (Some(input), Some(mut pipe)) = (stdin, child.stdin.take()) {
        let data = input.as_bytes().to_vec();
        tokio::spawn(async move {
            let _ = pipe.write_all(&data).await;
            let _ = pipe.shutdown().await;
        });
    }
    let mut stdout = child.stdout.take().ok_or_else(|| SvnError::CommandFailed(tr!("无法读取 svn 输出")))?;
    let mut stderr = child.stderr.take().ok_or_else(|| SvnError::CommandFailed(tr!("无法读取 svn 输出")))?;
    let err_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf).await;
        String::from_utf8_lossy(&buf).into_owned()
    });
    let run = async {
        let mut data: Vec<u8> = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut truncated = false;
        loop {
            let n = stdout.read(&mut buf).await.map_err(|e| SvnError::CommandFailed(e.to_string()))?;
            if n == 0 {
                break;
            }
            let room = max_bytes.saturating_sub(data.len());
            if n > room {
                data.extend_from_slice(&buf[..room]);
                truncated = true;
                break;
            }
            data.extend_from_slice(&buf[..n]);
        }
        if truncated {
            let _ = child.kill().await;
            return Ok::<_, SvnError>((data, true, None));
        }
        let status = child.wait().await.map_err(|e| SvnError::CommandFailed(e.to_string()))?;
        Ok((data, false, Some(status)))
    };
    let (data, truncated, status) = timeout(SVN_TIMEOUT, run).await.map_err(|_| SvnError::Timeout)??;
    if truncated {
        err_task.abort();
        return Ok((data, true));
    }
    let stderr_text = err_task.await.unwrap_or_default();
    match status {
        Some(s) if !s.success() => Err(SvnError::CommandFailed(stderr_text)),
        _ => Ok((data, false)),
    }
}

/// Like `execute_svn`, but feeds `stdin` to the child (for `--password-from-stdin`).
pub async fn execute_svn_with_stdin(
    args: &[&str],
    path: Option<&str>,
    stdin: &str,
) -> Result<String, SvnError> {
    let executable = current_svn_executable()?;
    execute_svn_full(executable, args, path, Some(stdin)).await
}

/// Timeout for streaming operations (update can legitimately take long).
const SVN_STREAM_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// Run svn and call `on_line` for every stdout line as it arrives. Returns the
/// whole stdout on success.
pub async fn execute_svn_streaming(
    args: &[&str],
    path: Option<&str>,
    on_line: impl FnMut(&str),
) -> Result<String, SvnError> {
    execute_svn_stream(args, path, None, None, on_line).await
}

/// Streaming run that can feed `stdin` (for `--password-from-stdin`) and be
/// stopped through a [`CancelHandle`]. A cancelled run kills the svn process and
/// returns `SvnError::Cancelled`.
pub async fn execute_svn_stream(
    args: &[&str],
    path: Option<&str>,
    stdin: Option<&str>,
    cancel: Option<&CancelHandle>,
    mut on_line: impl FnMut(&str),
) -> Result<String, SvnError> {
    execute_svn_stream_output(args, path, stdin, cancel, |text, complete| {
        if complete {
            on_line(text)
        }
    })
    .await
}

/// Like [`execute_svn_stream`], but also reports the unfinished last line each
/// time more of it arrives (`complete == false`). svn prints commit progress as
/// dots on one line ("Transmitting file data ....") and only ends it at the end.
pub async fn execute_svn_stream_output(
    args: &[&str],
    path: Option<&str>,
    stdin: Option<&str>,
    cancel: Option<&CancelHandle>,
    on_output: impl FnMut(&str, bool),
) -> Result<String, SvnError> {
    let run = Run::begin(&logged_args(args), path);
    let result = execute_svn_stream_run(args, path, stdin, cancel, on_output).await;
    match &result {
        Ok(text) => run.ok_text(text),
        Err(error) => run.fail(error),
    }
    result
}

async fn execute_svn_stream_run(
    args: &[&str],
    path: Option<&str>,
    stdin: Option<&str>,
    cancel: Option<&CancelHandle>,
    mut on_output: impl FnMut(&str, bool),
) -> Result<String, SvnError> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let executable = current_svn_executable()?;
    let args_vec: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let mut cmd = Command::new(&executable);
    cmd.args(build_command_args(&args_vec));
    apply_common(&mut cmd, path);
    cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = cmd.spawn().map_err(map_spawn_error)?;
    if let (Some(input), Some(mut pipe)) = (stdin, child.stdin.take()) {
        let data = input.as_bytes().to_vec();
        tokio::spawn(async move {
            let _ = pipe.write_all(&data).await;
            let _ = pipe.shutdown().await;
        });
    }
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| SvnError::CommandFailed(tr!("无法读取 svn 输出")))?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| SvnError::CommandFailed(tr!("无法读取 svn 输出")))?;
    let err_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf).await;
        String::from_utf8_lossy(&buf).into_owned()
    });
    let cancelled = async {
        match cancel {
            Some(handle) => handle.notify.notified().await,
            None => std::future::pending::<()>().await,
        }
    };
    let run = async {
        let mut stdout = stdout;
        let mut buf = vec![0u8; 8192];
        let mut pending: Vec<u8> = Vec::new();
        let mut collected = String::new();
        loop {
            let n = stdout
                .read(&mut buf)
                .await
                .map_err(|e| SvnError::CommandFailed(e.to_string()))?;
            if n == 0 {
                break;
            }
            pending.extend_from_slice(&buf[..n]);
            while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
                let raw: Vec<u8> = pending.drain(..=pos).collect();
                let line = String::from_utf8_lossy(&raw[..raw.len() - 1]);
                let line = line.trim_end_matches('\r');
                on_output(line, true);
                collected.push_str(line);
                collected.push('\n');
            }
            if !pending.is_empty() {
                // Unfinished line: reported for progress only, collected once it ends.
                on_output(&String::from_utf8_lossy(&pending), false);
            }
        }
        if !pending.is_empty() {
            let line = String::from_utf8_lossy(&pending);
            let line = line.trim_end_matches('\r');
            on_output(line, true);
            collected.push_str(line);
            collected.push('\n');
        }
        let status = child
            .wait()
            .await
            .map_err(|e| SvnError::CommandFailed(e.to_string()))?;
        Ok::<_, SvnError>((collected, status))
    };
    let outcome = tokio::select! {
        result = timeout(SVN_STREAM_TIMEOUT, run) => Some(result),
        _ = cancelled => None,
    };
    let Some(result) = outcome else {
        let _ = child.kill().await;
        err_task.abort();
        return Err(SvnError::Cancelled);
    };
    let (stdout_text, status) = result.map_err(|_| SvnError::Timeout)??;
    let stderr_text = err_task.await.unwrap_or_default();
    if status.success() {
        Ok(stdout_text)
    } else {
        Err(wc_format_failure(SvnError::CommandFailed(format!("{}\n{}", stdout_text, stderr_text)), path))
    }
}

/// Registered handle for a long-running operation. Dropping it unregisters.
pub struct CancelHandle {
    id: u64,
    notify: Arc<Notify>,
}

type CancelRegistry = Vec<(u64, String, Arc<Notify>)>;
static CANCELS: Mutex<CancelRegistry> = Mutex::new(Vec::new());
static NEXT_CANCEL_ID: AtomicU64 = AtomicU64::new(1);

/// Make an operation (`"checkout"`, `"update"`) cancellable by `cancel_op`.
pub fn register_cancel(op: &str) -> CancelHandle {
    let id = NEXT_CANCEL_ID.fetch_add(1, Ordering::SeqCst);
    let notify = Arc::new(Notify::new());
    if let Ok(mut list) = CANCELS.lock() {
        list.push((id, op.to_string(), notify.clone()));
    }
    CancelHandle { id, notify }
}

impl CancelHandle {
    /// Stop the operation this handle belongs to from inside (the caller has what it wanted).
    pub fn request_stop(&self) {
        self.notify.notify_one();
    }

    /// Whether a cancel was requested since the last check (non-blocking; consumes the request).
    pub async fn take_cancelled(&self) -> bool {
        timeout(Duration::from_millis(0), self.notify.notified()).await.is_ok()
    }
}

impl Drop for CancelHandle {
    fn drop(&mut self) {
        if let Ok(mut list) = CANCELS.lock() {
            list.retain(|(id, _, _)| *id != self.id);
        }
    }
}

/// Ask every running operation named `op` to stop. Returns how many were signalled.
pub fn cancel_op(op: &str) -> usize {
    let Ok(list) = CANCELS.lock() else { return 0 };
    let mut count = 0;
    for (_, name, notify) in list.iter() {
        if name == op {
            notify.notify_one();
            count += 1;
        }
    }
    count
}

/// Run `svn --force-interactive` (no `--non-interactive`) with a closed stdin and
/// return everything it printed to stderr. Used only to read the server
/// certificate details svn prints before it asks whether to trust it.
pub async fn probe_interactive_stderr(args: &[&str]) -> Result<String, SvnError> {
    let mut logged = vec!["--force-interactive".to_string()];
    logged.extend(args.iter().map(|a| a.to_string()));
    let run = Run::begin(&logged, None);
    let result = probe_interactive_stderr_run(args).await;
    match &result {
        Ok(text) => run.ok_text(text),
        Err(error) => run.fail(error),
    }
    result
}

async fn probe_interactive_stderr_run(args: &[&str]) -> Result<String, SvnError> {
    let executable = current_svn_executable()?;
    let mut cmd = Command::new(&executable);
    cmd.arg("--force-interactive").args(args);
    apply_common(&mut cmd, None);
    cmd.stdin(Stdio::null());
    let output = timeout(Duration::from_secs(20), cmd.output())
        .await
        .map_err(|_| SvnError::Timeout)?
        .map_err(map_spawn_error)?;
    Ok(String::from_utf8_lossy(&output.stderr).into_owned())
}

/// Verify `executable` (None / empty = plain `svn` on PATH) and make it the
/// executable used by every later call. Returns the trimmed version string.
pub async fn configure_svn_executable(executable: Option<&str>) -> Result<String, SvnError> {
    let executable = normalize_svn_executable(executable);

    let version = execute_svn_inner(executable.clone(), &["--version", "--quiet"], None).await?;

    let mut configured = svn_executable_lock()
        .write()
        .map_err(|_| SvnError::CommandFailed(tr!("SVN 可执行文件配置锁已损坏")))?;
    *configured = executable;
    let version = version.trim().to_string();
    if let Ok(mut known) = LOCAL_VERSION.lock() {
        *known = Some(version.clone());
    }
    Ok(version)
}

static LOCAL_VERSION: Mutex<Option<String>> = Mutex::new(None);

/// The version of the svn in use (`1.14.5`): what `configure_svn_executable` read, or, when none
/// was configured, one `svn --version --quiet` run that is remembered.
pub fn local_svn_version() -> Option<String> {
    if let Some(known) = LOCAL_VERSION.lock().ok().and_then(|k| k.clone()) {
        return Some(known);
    }
    let output = std::process::Command::new(configured_svn_executable()).args(["--version", "--quiet"]).output().ok()?;
    let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !output.status.success() || version.is_empty() {
        return None;
    }
    if let Ok(mut known) = LOCAL_VERSION.lock() {
        *known = Some(version.clone());
    }
    Some(version)
}

/// Run `--version --quiet` against an arbitrary candidate without touching the
/// configured executable. Used by `locate.rs`.
pub async fn probe_version(executable: &std::path::Path) -> Result<String, SvnError> {
    let version = execute_svn_inner(
        executable.to_path_buf(),
        &["--version", "--quiet"],
        None,
    )
    .await?;
    Ok(version.trim().to_string())
}

pub(super) fn normalize_svn_executable(executable: Option<&str>) -> PathBuf {
    executable
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("svn"))
}

fn svn_executable_lock() -> &'static RwLock<PathBuf> {
    SVN_EXECUTABLE.get_or_init(|| RwLock::new(PathBuf::from("svn")))
}

/// The `svn` executable in use (a bare `svn` when none was configured).
pub fn configured_svn_executable() -> PathBuf {
    svn_executable_lock().read().map(|p| p.clone()).unwrap_or_else(|_| PathBuf::from("svn"))
}

pub(super) fn current_svn_executable() -> Result<PathBuf, SvnError> {
    let executable = svn_executable_lock()
        .read()
        .map(|path| path.clone())
        .map_err(|_| SvnError::CommandFailed(tr!("SVN 可执行文件配置锁已损坏")))?;
    // M2: windows bundled runtime -- when the configured path is the bare "svn"
    // on Windows, resolve to the bundled, UTF-8-manifested svn.exe here.
    Ok(executable)
}

/// The argument list of a call as it is run (for the command log).
fn logged_args(args: &[&str]) -> Vec<String> {
    build_command_args(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
}

fn build_command_args(args: &[String]) -> Vec<String> {
    let mut command_args = vec!["--non-interactive".to_string()];
    command_args.extend(args.iter().cloned());
    command_args
}

async fn execute_svn_inner(
    executable: PathBuf,
    args: &[&str],
    path: Option<&str>,
) -> Result<String, SvnError> {
    execute_svn_full(executable, args, path, None).await.map_err(|e| wc_format_failure(e, path))
}

/// A failed svn command whose working copy has a format this svn cannot work with is reported as
/// that, whatever error code this svn version used for it (some report a newer working copy
/// with another code): the format is read from the working copy itself and the text rewritten in
/// svn's own wording for E155036 / E155021, which the error classification understands.
pub(crate) fn wc_format_failure(error: SvnError, path: Option<&str>) -> SvnError {
    let SvnError::CommandFailed(text) = &error else { return error };
    let Some(path) = path else { return error };
    if text.contains("E155036") || text.contains("E155021") {
        return error;
    }
    let Ok(check) = crate::access::wcformat::check(path) else { return error };
    let (code, what) = match check.state {
        "too_old" => ("E155036", "is too old"),
        "too_new" => ("E155021", "is too new"),
        _ => return error,
    };
    let version = check.svn_version.clone().unwrap_or_default();
    let expected = check.expected_format.map(|e| e.to_string()).unwrap_or_default();
    let root = &check.wc_root;
    let format = check.format;
    SvnError::CommandFailed(if code == "E155036" {
        format!("svn: {code}: The working copy at '{root}'\n{what} (format {format}) to work with client version '{version}' (expects format {expected}). You need to upgrade the working copy first.\n")
    } else {
        format!("svn: {code}: This client is too old to work with the working copy at\n'{root}' (format {format}).\nYou need to get a newer Subversion client.\n")
    })
}

fn apply_common(cmd: &mut Command, path: Option<&str>) {
    // SVN converts paths and messages using the process locale. Desktop launches
    // may inherit no locale, an ASCII locale, or a non-UTF-8 locale even though
    // Rust passes UTF-8 arguments. Override LC_ALL (which takes precedence over
    // LANG and LC_CTYPE) for the child only, keeping its output UTF-8 as well.
    #[cfg(unix)]
    {
        // macOS ships en_US.UTF-8; C.UTF-8 is available on Linux without
        // installing or generating an additional language locale.
        #[cfg(target_os = "macos")]
        const SVN_LOCALE: &str = "en_US.UTF-8";
        #[cfg(not(target_os = "macos"))]
        const SVN_LOCALE: &str = "C.UTF-8";
        cmd.env("LC_ALL", SVN_LOCALE);
    }
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    // Dropping the output future on timeout kills the child rather than leaving
    // an SVN process running. Tokio drains stdout and stderr concurrently.
    cmd.kill_on_drop(true);
    if let Some(path) = path {
        cmd.current_dir(path);
    }

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

fn map_spawn_error(error: std::io::Error) -> SvnError {
    if error.kind() == std::io::ErrorKind::NotFound {
        SvnError::SvnNotFound
    } else {
        SvnError::CommandFailed(error.to_string())
    }
}

async fn execute_svn_full(
    executable: PathBuf,
    args: &[&str],
    path: Option<&str>,
    stdin: Option<&str>,
) -> Result<String, SvnError> {
    let run = Run::begin(&logged_args(args), path);
    let result = execute_svn_full_run(executable, args, path, stdin).await;
    match &result {
        Ok(text) => run.ok_text(text),
        Err(error) => run.fail(error),
    }
    result
}

async fn execute_svn_full_run(
    executable: PathBuf,
    args: &[&str],
    path: Option<&str>,
    stdin: Option<&str>,
) -> Result<String, SvnError> {
    // M2: windows bundled runtime -- validate non-ASCII argument handling of an
    // external svn.exe and fall back to the bundled client (OrcaSVN windows_encoding).
    let args_vec: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let mut cmd = Command::new(&executable);
    cmd.args(build_command_args(&args_vec));
    apply_common(&mut cmd, path);

    let output = match stdin {
        Some(input) => collect_command_output_stdin(&mut cmd, SVN_TIMEOUT, input).await?,
        None => collect_command_output(&mut cmd, SVN_TIMEOUT).await?,
    };
    if output.trim().is_empty() && always_prints_output(&args_vec) {
        return Err(SvnError::EmptyOutput(tr!(
            "SVN 命令成功退出但没有任何输出：svn {args}\n{program} 的输出未能送达 OpenSvn，可能是透明加密或数据防泄漏软件的进程策略所致。请联系管理员，将 OpenSvn 及其启动的 SVN 程序加入策略。",
            args = args_vec.join(" "),
            program = executable.display()
        )));
    }
    Ok(output)
}

/// Commands whose successful output is never empty. With some transparent
/// encryption agents, `svn.exe` started by an unlisted parent exits with 0 without
/// delivering any stdout. The XML parsers accept empty input, so this would
/// otherwise look like a clean working copy. Report it rather than work around it:
/// the agent's policy is the owner's to change.
fn always_prints_output(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--xml" || arg == "--version")
}

pub(super) async fn collect_command_output(
    cmd: &mut Command,
    deadline: Duration,
) -> Result<String, SvnError> {
    let output = timeout(deadline, cmd.output())
        .await
        .map_err(|_| SvnError::Timeout)?
        .map_err(map_spawn_error)?;
    finish_output(output)
}

async fn collect_command_output_stdin(
    cmd: &mut Command,
    deadline: Duration,
    input: &str,
) -> Result<String, SvnError> {
    use tokio::io::AsyncWriteExt;
    cmd.stdin(Stdio::piped());
    let mut child = cmd.spawn().map_err(map_spawn_error)?;
    if let Some(mut stdin) = child.stdin.take() {
        let data = input.as_bytes().to_vec();
        tokio::spawn(async move {
            let _ = stdin.write_all(&data).await;
            let _ = stdin.shutdown().await;
        });
    }
    let output = timeout(deadline, child.wait_with_output())
        .await
        .map_err(|_| SvnError::Timeout)?
        .map_err(map_spawn_error)?;
    finish_output(output)
}

fn finish_output(output: std::process::Output) -> Result<String, SvnError> {
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    if output.status.success() {
        Ok(stdout)
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(SvnError::CommandFailed(format!("{}\n{}", stdout, stderr)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn empty_output_is_only_an_error_for_commands_that_always_print() {
        let args = |list: &[&str]| list.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
        assert!(always_prints_output(&args(&["status", "--xml"])));
        assert!(always_prints_output(&args(&["info", "--xml"])));
        assert!(always_prints_output(&args(&["--version", "--quiet"])));
        assert!(!always_prints_output(&args(&["diff"])));
        assert!(!always_prints_output(&args(&[
            "info",
            "--show-item",
            "revision"
        ])));
    }

    // A stand-in for the affected Windows behaviour: exit 0 with no stdout.
    #[cfg(unix)]
    #[test]
    fn silent_svn_is_reported_instead_of_parsed_as_a_clean_working_copy() {
        use std::os::unix::fs::PermissionsExt;
        let directory =
            std::env::temp_dir().join(format!("opensvn-silent-svn-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let fake = directory.join("svn");
        std::fs::write(&fake, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let status = runtime.block_on(execute_svn_inner(fake.clone(), &["status", "--xml"], None));
        assert!(status.unwrap_err().to_string().contains("没有任何输出"));
        let diff = runtime.block_on(execute_svn_inner(fake, &["diff"], None));
        assert_eq!(diff.unwrap(), "");
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn non_ascii_paths_work_without_a_utf8_parent_locale() {
        const CHILD_MARKER: &str = "OPENSVN_ENCODING_TEST_CHILD";
        if std::env::var_os(CHILD_MARKER).is_none() {
            for executable in ["svn", "svnadmin"] {
                if std::process::Command::new(executable)
                    .arg("--version")
                    .output()
                    .is_err()
                {
                    eprintln!("Skipping encoding regression test: {executable} is unavailable");
                    return;
                }
            }
            // Isolate parent locale changes from other tests running in parallel.
            for locale in [None, Some("C"), Some("invalid_OPENSVN_locale")] {
                let mut child = std::process::Command::new(std::env::current_exe().unwrap());
                child.args([
                    "--exact",
                    "svn::executor::tests::non_ascii_paths_work_without_a_utf8_parent_locale",
                    "--nocapture",
                ]);
                child.env(CHILD_MARKER, "1");
                for variable in ["LC_ALL", "LC_CTYPE", "LANG"] {
                    match locale {
                        Some(value) => {
                            child.env(variable, value);
                        }
                        None => {
                            child.env_remove(variable);
                        }
                    }
                }
                let output = child.output().unwrap();
                assert!(
                    output.status.success(),
                    "encoding regression failed with parent locale {locale:?}:\n{}\n{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
            }
            return;
        }

        let directory = std::env::temp_dir().join(format!(
            "opensvn-encoding-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(directory.clone());
        let repository = directory.join("repository");
        let created = std::process::Command::new("svnadmin")
            .arg("create")
            .arg(&repository)
            .output()
            .unwrap();
        assert!(created.status.success());
        let url = format!("file://{}", repository.to_str().unwrap());
        let wc = directory.join("工作副本");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let run = |args: &[&str], path: Option<&str>| {
            runtime
                .block_on(execute_svn_inner(PathBuf::from("svn"), args, path))
                .unwrap()
        };
        run(&["checkout", &url, wc.to_str().unwrap()], None);
        std::fs::create_dir(wc.join("子目录")).unwrap();
        std::fs::write(wc.join("子目录/文件.xlsx"), "中文内容").unwrap();
        run(&["add", "子目录"], Some(wc.to_str().unwrap()));
        run(
            &["commit", "-m", "提交中文文件", "子目录/文件.xlsx", "子目录"],
            Some(wc.to_str().unwrap()),
        );
        let log = run(&["log", "--xml", "-v", &url], None);
        assert!(log.contains("提交中文文件"));
        assert!(log.contains("/子目录/文件.xlsx"));
        let second_wc = directory.join("第二副本");
        run(
            &[
                "checkout",
                &format!("{url}/子目录"),
                second_wc.to_str().unwrap(),
            ],
            None,
        );
        assert_eq!(
            std::fs::read_to_string(second_wc.join("文件.xlsx")).unwrap(),
            "中文内容"
        );
    }

    #[test]
    fn captures_svn_stdout() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("failed to build tokio runtime");

        let result = runtime.block_on(execute_svn(&["--version", "--quiet"], None));

        match result {
            Ok(output) => assert!(!output.trim().is_empty()),
            Err(SvnError::SvnNotFound) => {}
            Err(err) => panic!("unexpected svn executor error: {err}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn drains_large_stdout_and_stderr_without_blocking() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut command = Command::new("sh");
        command.args([
            "-c",
            "i=0; while [ $i -lt 10000 ]; do echo output; echo error >&2; i=$((i+1)); done",
        ]);
        command.kill_on_drop(true);
        let output = runtime
            .block_on(collect_command_output(
                &mut command,
                Duration::from_secs(10),
            ))
            .unwrap();
        assert_eq!(output.lines().count(), 10000);
    }

    #[cfg(unix)]
    #[test]
    fn timeout_kills_the_child() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut command = Command::new("sh");
        command.args(["-c", "echo $$; exec sleep 10"]);
        command.kill_on_drop(true);
        // Spawn explicitly so the test can check that the timed-out PID exits.
        command.stdout(Stdio::piped());
        runtime.block_on(async {
            let child = command.spawn().unwrap();
            let pid = child.id().unwrap();
            assert!(timeout(Duration::from_millis(30), child.wait_with_output())
                .await
                .is_err());
            for _ in 0..100 {
                let alive = std::process::Command::new("kill")
                    .args(["-0", &pid.to_string()])
                    .output()
                    .unwrap()
                    .status
                    .success();
                if !alive {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("timed-out child is still alive");
        });
    }

    #[test]
    fn empty_executable_uses_default_command() {
        assert_eq!(normalize_svn_executable(Some("   ")), Path::new("svn"));
        assert_eq!(normalize_svn_executable(None), Path::new("svn"));
    }

    #[test]
    fn configured_executable_is_trimmed() {
        assert_eq!(
            normalize_svn_executable(Some("  C:\\Tools\\svn.exe  ")),
            Path::new("C:\\Tools\\svn.exe")
        );
    }

    #[test]
    fn global_options_precede_target_separator() {
        let args = vec![
            "diff".to_string(),
            "-c".to_string(),
            "12".to_string(),
            "--".to_string(),
            "https://example.test/repo/file@12".to_string(),
        ];

        assert_eq!(
            build_command_args(&args),
            [
                "--non-interactive",
                "diff",
                "-c",
                "12",
                "--",
                "https://example.test/repo/file@12"
            ]
        );
    }
}
