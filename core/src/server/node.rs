// OpenSvn original code. The `Node` abstraction: everything server management needs from the
// machine it manages (files, commands). The local node uses std::fs and child processes; the
// second batch adds an SSH node behind the same trait.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::svn::error::CommandError;

pub type NodeResult<T> = Result<T, CommandError>;

pub const RUN_TIMEOUT: Duration = Duration::from_secs(120);
/// Backups and restores of big repositories take long.
pub const LONG_TIMEOUT: Duration = Duration::from_secs(4 * 3600);

/// What a finished command printed.
#[derive(Debug, Clone)]
pub struct RunOutput {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

impl RunOutput {
    pub fn success(&self) -> bool {
        self.status == 0
    }

    /// stderr, or stdout when stderr is empty: what to show when the command failed.
    pub fn failure_text(&self) -> String {
        let text = if self.stderr.trim().is_empty() { &self.stdout } else { &self.stderr };
        text.trim().to_string()
    }
}

#[derive(Debug, Clone)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
}

/// Data piped through a long command (dump, load) without holding it in memory.
#[derive(Default)]
pub struct Streams<'a> {
    /// Fed to stdin, as fast as the program takes it.
    pub input: Option<&'a mut (dyn Read + Send)>,
    /// Receives stdout. Without it stdout is read line by line like stderr.
    pub output: Option<&'a mut (dyn Write + Send)>,
}

pub trait Node: Send + Sync {
    fn id(&self) -> &str;
    /// `unix` or `windows`: which script flavour to generate.
    fn platform(&self) -> &'static str;
    fn is_local(&self) -> bool {
        true
    }
    /// Remote nodes: where `name` (svnadmin, ...) is installed, searched on the machine itself.
    fn find_tool_path(&self, _name: &str) -> Option<String> {
        None
    }
    /// The error for a missing Subversion tool (a remote node adds the install command).
    fn missing_tool_error(&self, name: &str) -> CommandError {
        super::tools::missing_error(name)
    }

    fn exists(&self, path: &Path) -> bool;
    fn is_dir(&self, path: &Path) -> bool;
    fn read(&self, path: &Path) -> NodeResult<Vec<u8>>;
    /// Write through a temporary file next to `path`, then replace it.
    fn write_atomic(&self, path: &Path, data: &[u8]) -> NodeResult<()>;
    fn list_dir(&self, path: &Path) -> NodeResult<Vec<DirEntry>>;
    fn mkdir_all(&self, path: &Path) -> NodeResult<()>;
    fn remove_file(&self, path: &Path) -> NodeResult<()>;
    fn remove_dir_all(&self, path: &Path) -> NodeResult<()>;
    fn rename(&self, from: &Path, to: &Path) -> NodeResult<()>;
    /// Replace `to` with the content of `from` (and remove `from`). A remote node keeps the
    /// inode, owner and mode of `to`.
    fn replace(&self, from: &Path, to: &Path) -> NodeResult<()> {
        self.rename(from, to)
    }
    fn copy_file(&self, from: &Path, to: &Path) -> NodeResult<()>;
    /// Make a file executable (a no-op where there are no mode bits).
    fn set_executable(&self, path: &Path) -> NodeResult<()>;
    /// The permission bits (`0o644`); none where there are no mode bits.
    fn file_mode(&self, path: &Path) -> Option<u32>;
    /// Set the permission bits (a no-op where there are none).
    fn set_mode(&self, path: &Path, mode: u32) -> NodeResult<()>;
    /// Make a file readable by its owner only (passwd holds plain text passwords).
    fn set_private(&self, path: &Path) -> NodeResult<()>;
    fn dir_size(&self, path: &Path) -> u64;
    /// Move to the trash / recycle bin; never deletes for good.
    fn trash(&self, path: &Path) -> NodeResult<()>;
    /// Run a program. `on_line` sees each stdout line as it arrives.
    fn run(
        &self,
        program: &Path,
        args: &[String],
        stdin: Option<&[u8]>,
        timeout: Duration,
        on_line: &mut dyn FnMut(&str),
    ) -> NodeResult<RunOutput>;
    /// Like `run`, but setting `cancel` ends the program itself (not only the waiting for it);
    /// the call then fails with `ErrorKind::Cancelled`.
    fn run_cancellable(
        &self,
        program: &Path,
        args: &[String],
        timeout: Duration,
        cancel: &AtomicBool,
        on_line: &mut dyn FnMut(&str),
    ) -> NodeResult<RunOutput>;
    /// A program with no time limit whose data is streamed; `cancel` ends it. `on_line` sees the
    /// lines of stderr (and of stdout when there is no `output`), `on_bytes` the bytes moved so far.
    /// `stderr` of the result holds the end of what the program complained.
    fn run_stream(
        &self,
        program: &Path,
        args: &[String],
        io: Streams,
        cancel: &AtomicBool,
        on_line: &mut dyn FnMut(&str),
        on_bytes: &mut dyn FnMut(u64),
    ) -> NodeResult<RunOutput>;
}

/// How much of a long command's error text is kept.
pub const STREAM_TEXT_MAX: usize = 64 * 1024;

pub fn keep_tail(text: &mut Vec<u8>) {
    if text.len() > STREAM_TEXT_MAX {
        text.drain(..text.len() - STREAM_TEXT_MAX);
    }
}

/// Split complete lines off `pending`.
pub fn take_lines(pending: &mut Vec<u8>, mut each: impl FnMut(&str)) {
    while let Some(pos) = pending.iter().position(|&b| b == b'\n' || b == b'\r') {
        let raw: Vec<u8> = pending.drain(..=pos).collect();
        if raw.len() > 1 {
            each(&String::from_utf8_lossy(&raw[..raw.len() - 1]));
        }
    }
    if pending.len() > STREAM_TEXT_MAX {
        pending.clear();
    }
}

pub fn cancelled_error() -> CommandError {
    CommandError::with_kind(crate::svn::error::ErrorKind::Cancelled, tr!("已取消"))
}

fn io_err(what: &str, path: &Path, e: std::io::Error) -> CommandError {
    CommandError::other(tr!("{what}：{path}（{e}）", what, path = path.display(), e))
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The machine OpenSvn runs on.
pub struct LocalNode {
    /// Tests move "trashed" things here instead of the user's real trash.
    pub trash_dir: Option<PathBuf>,
}

impl LocalNode {
    pub fn new() -> LocalNode {
        LocalNode { trash_dir: None }
    }
}

impl Default for LocalNode {
    fn default() -> Self {
        LocalNode::new()
    }
}

impl Node for LocalNode {
    fn id(&self) -> &str {
        "local"
    }

    fn platform(&self) -> &'static str {
        if cfg!(windows) {
            "windows"
        } else {
            "unix"
        }
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }

    fn read(&self, path: &Path) -> NodeResult<Vec<u8>> {
        std::fs::read(path).map_err(|e| io_err(&tr!("无法读取"), path, e))
    }

    fn write_atomic(&self, path: &Path, data: &[u8]) -> NodeResult<()> {
        let dir = path.parent().ok_or_else(|| CommandError::other(tr!("路径无效")))?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let tmp = dir.join(format!(".{name}.opensvn-tmp-{}", TEMP_COUNTER.fetch_add(1, Ordering::SeqCst)));
        let result = (|| {
            let mut file = std::fs::File::create(&tmp)?;
            file.write_all(data)?;
            file.sync_all()?;
            // Keep the mode of the file being replaced (passwd may be 600).
            if let Ok(meta) = std::fs::metadata(path) {
                let _ = std::fs::set_permissions(&tmp, meta.permissions());
            }
            std::fs::rename(&tmp, path)
        })();
        result.map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            io_err(&tr!("无法写入"), path, e)
        })
    }

    fn list_dir(&self, path: &Path) -> NodeResult<Vec<DirEntry>> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(path).map_err(|e| io_err(&tr!("无法读取目录"), path, e))? {
            let entry = entry.map_err(|e| io_err(&tr!("无法读取目录"), path, e))?;
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            out.push(DirEntry { name: entry.file_name().to_string_lossy().into_owned(), is_dir });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    fn mkdir_all(&self, path: &Path) -> NodeResult<()> {
        std::fs::create_dir_all(path).map_err(|e| io_err(&tr!("无法创建目录"), path, e))
    }

    fn remove_file(&self, path: &Path) -> NodeResult<()> {
        std::fs::remove_file(path).map_err(|e| io_err(&tr!("无法删除"), path, e))
    }

    fn remove_dir_all(&self, path: &Path) -> NodeResult<()> {
        std::fs::remove_dir_all(path).map_err(|e| io_err(&tr!("无法删除"), path, e))
    }

    fn rename(&self, from: &Path, to: &Path) -> NodeResult<()> {
        std::fs::rename(from, to).map_err(|e| io_err(&tr!("无法移动"), from, e))
    }

    fn copy_file(&self, from: &Path, to: &Path) -> NodeResult<()> {
        std::fs::copy(from, to).map(|_| ()).map_err(|e| io_err(&tr!("无法复制"), from, e))
    }

    fn set_executable(&self, path: &Path) -> NodeResult<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| io_err(&tr!("无法设置权限"), path, e))?;
        }
        #[cfg(not(unix))]
        let _ = path;
        Ok(())
    }

    fn file_mode(&self, path: &Path) -> Option<u32> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(path).ok().map(|m| m.permissions().mode() & 0o7777)
        }
        #[cfg(not(unix))]
        {
            let _ = path;
            None
        }
    }

    fn set_mode(&self, path: &Path, mode: u32) -> NodeResult<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
                .map_err(|e| io_err(&tr!("无法设置权限"), path, e))?;
        }
        #[cfg(not(unix))]
        let _ = (path, mode);
        Ok(())
    }

    fn set_private(&self, path: &Path) -> NodeResult<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                .map_err(|e| io_err(&tr!("无法设置权限"), path, e))?;
        }
        #[cfg(not(unix))]
        let _ = path;
        Ok(())
    }

    fn dir_size(&self, path: &Path) -> u64 {
        fn walk(path: &Path) -> u64 {
            let Ok(meta) = std::fs::symlink_metadata(path) else { return 0 };
            if meta.is_file() {
                return meta.len();
            }
            if !meta.is_dir() {
                return 0;
            }
            std::fs::read_dir(path)
                .map(|it| it.flatten().map(|e| walk(&e.path())).sum())
                .unwrap_or(0)
        }
        walk(path)
    }

    fn trash(&self, path: &Path) -> NodeResult<()> {
        if let Some(dir) = &self.trash_dir {
            std::fs::create_dir_all(dir).map_err(|e| io_err(&tr!("无法创建目录"), dir, e))?;
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let target = dir.join(format!("{name}-{}", TEMP_COUNTER.fetch_add(1, Ordering::SeqCst)));
            return std::fs::rename(path, &target).map_err(|e| io_err(&tr!("无法移动"), path, e));
        }
        trash::delete(path).map_err(|e| CommandError::other(tr!("无法移到废纸篓：{path}（{e}）", path = path.display(), e)))
    }

    fn run(
        &self,
        program: &Path,
        args: &[String],
        stdin: Option<&[u8]>,
        timeout: Duration,
        on_line: &mut dyn FnMut(&str),
    ) -> NodeResult<RunOutput> {
        run_local(program, args, stdin, timeout, None, on_line)
    }

    fn run_cancellable(
        &self,
        program: &Path,
        args: &[String],
        timeout: Duration,
        cancel: &AtomicBool,
        on_line: &mut dyn FnMut(&str),
    ) -> NodeResult<RunOutput> {
        run_local(program, args, None, timeout, Some(cancel), on_line)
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
        stream_local(program, args, io, cancel, on_line, on_bytes)
    }
}

fn command(program: &Path, args: &[String]) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args);
    #[cfg(unix)]
    {
        // Same locale rule as the svn executor: the tools must speak UTF-8.
        #[cfg(target_os = "macos")]
        cmd.env("LC_ALL", "en_US.UTF-8");
        #[cfg(not(target_os = "macos"))]
        cmd.env("LC_ALL", "C.UTF-8");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

fn stream_local(
    program: &Path,
    args: &[String],
    io: Streams,
    cancel: &AtomicBool,
    on_line: &mut dyn FnMut(&str),
    on_bytes: &mut dyn FnMut(u64),
) -> NodeResult<RunOutput> {
    if cancel.load(Ordering::SeqCst) {
        return Err(cancelled_error());
    }
    let Streams { input, output } = io;
    let mut cmd = command(program, args);
    cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| CommandError::other(tr!("无法运行 {path}：{e}", path = program.display(), e)))?;
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let moved = AtomicU64::new(0);
    let broken = AtomicBool::new(false);
    let data_out = output.is_some();
    let (tx, rx) = std::sync::mpsc::channel::<(bool, Vec<u8>)>();
    std::thread::scope(|scope| {
        let (moved, broken) = (&moved, &broken);
        let mut failure: Option<CommandError> = None;
        let writer = input.zip(stdin).map(|(input, mut pipe)| {
            scope.spawn(move || {
                let mut buf = vec![0u8; 64 * 1024];
                loop {
                    let n = match input.read(&mut buf) {
                        Ok(0) => return None,
                        Ok(n) => n,
                        Err(e) => {
                            broken.store(true, Ordering::SeqCst);
                            return Some(e.to_string());
                        }
                    };
                    // The program ended early: its own message says why.
                    if pipe.write_all(&buf[..n]).is_err() {
                        return None;
                    }
                    moved.fetch_add(n as u64, Ordering::SeqCst);
                }
            })
        });
        let pump = |mut from: Box<dyn Read + Send>, is_err: bool, tx: std::sync::mpsc::Sender<(bool, Vec<u8>)>| {
            move || {
                let mut buf = [0u8; 8192];
                while let Ok(n) = from.read(&mut buf) {
                    if n == 0 || tx.send((is_err, buf[..n].to_vec())).is_err() {
                        break;
                    }
                }
            }
        };
        let mut saver = None;
        match (stdout, output) {
            (Some(mut out), Some(to)) => {
                saver = Some(scope.spawn(move || {
                    let mut buf = vec![0u8; 64 * 1024];
                    loop {
                        match out.read(&mut buf) {
                            Ok(0) | Err(_) => return to.flush().err().map(|e| e.to_string()),
                            Ok(n) => {
                                if let Err(e) = to.write_all(&buf[..n]) {
                                    broken.store(true, Ordering::SeqCst);
                                    return Some(e.to_string());
                                }
                                moved.fetch_add(n as u64, Ordering::SeqCst);
                            }
                        }
                    }
                }));
            }
            (Some(out), None) => {
                scope.spawn(pump(Box::new(out), false, tx.clone()));
            }
            _ => {}
        }
        if let Some(err) = stderr {
            scope.spawn(pump(Box::new(err), true, tx.clone()));
        }
        drop(tx);
        let (mut said, mut pending_out, mut pending_err) = (Vec::new(), Vec::new(), Vec::new());
        let mut take = |is_err: bool, data: Vec<u8>, on_line: &mut dyn FnMut(&str)| {
            if is_err {
                said.extend_from_slice(&data);
                keep_tail(&mut said);
            }
            let pending = if is_err { &mut pending_err } else { &mut pending_out };
            pending.extend_from_slice(&data);
            take_lines(pending, on_line);
        };
        let status = loop {
            match rx.recv_timeout(Duration::from_millis(15)) {
                Ok((is_err, data)) => take(is_err, data, on_line),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => std::thread::sleep(Duration::from_millis(15)),
            }
            on_bytes(moved.load(Ordering::SeqCst));
            match child.try_wait() {
                Ok(Some(status)) => break status.code().unwrap_or(-1),
                Ok(None) => {}
                Err(e) => {
                    failure = Some(CommandError::other(tr!("无法等待 {path}：{e}", path = program.display(), e)));
                }
            }
            if cancel.load(Ordering::SeqCst) || broken.load(Ordering::SeqCst) || failure.is_some() {
                let _ = child.kill();
                let _ = child.wait();
                break -1;
            }
        };
        for (is_err, data) in rx.iter() {
            take(is_err, data, on_line);
        }
        let read_failed = writer.and_then(|w| w.join().ok().flatten());
        let write_failed = saver.and_then(|w| w.join().ok().flatten());
        on_bytes(moved.load(Ordering::SeqCst));
        if cancel.load(Ordering::SeqCst) {
            return Err(cancelled_error());
        }
        if let Some(e) = read_failed {
            return Err(CommandError::other(tr!("读取来源文件失败：{e}", e)));
        }
        if let Some(e) = write_failed.filter(|_| data_out) {
            return Err(CommandError::other(tr!("写入文件失败：{e}", e)));
        }
        if let Some(e) = failure {
            return Err(e);
        }
        Ok(RunOutput { status, stdout: String::new(), stderr: String::from_utf8_lossy(&said).into_owned() })
    })
}

fn run_local(
    program: &Path,
    args: &[String],
    stdin: Option<&[u8]>,
    timeout: Duration,
    cancel: Option<&AtomicBool>,
    on_line: &mut dyn FnMut(&str),
) -> NodeResult<RunOutput> {
    let cancelled = || cancel.is_some_and(|c| c.load(Ordering::SeqCst));
    if cancelled() {
        return Err(cancelled_error());
    }
    let mut cmd = command(program, args);
    cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| CommandError::other(tr!("无法运行 {path}：{e}", path = program.display(), e)))?;
    if let (Some(data), Some(mut pipe)) = (stdin, child.stdin.take()) {
        let data = data.to_vec();
        std::thread::spawn(move || {
            let _ = pipe.write_all(&data);
        });
    }
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let stdout = child.stdout.take();
    let out_thread = std::thread::spawn(move || {
        let mut collected = Vec::new();
        if let Some(mut out) = stdout {
            let mut buf = [0u8; 8192];
            let mut pending: Vec<u8> = Vec::new();
            while let Ok(n) = out.read(&mut buf) {
                if n == 0 {
                    break;
                }
                collected.extend_from_slice(&buf[..n]);
                pending.extend_from_slice(&buf[..n]);
                while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
                    let raw: Vec<u8> = pending.drain(..=pos).collect();
                    let line = String::from_utf8_lossy(&raw[..raw.len() - 1]).trim_end_matches('\r').to_string();
                    let _ = tx.send(line);
                }
            }
            if !pending.is_empty() {
                let _ = tx.send(String::from_utf8_lossy(&pending).trim_end_matches('\r').to_string());
            }
        }
        collected
    });
    let stderr = child.stderr.take();
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut err) = stderr {
            let _ = err.read_to_end(&mut buf);
        }
        buf
    });
    let started = Instant::now();
    let status = loop {
        while let Ok(line) = rx.try_recv() {
            on_line(&line);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => return Err(CommandError::other(tr!("无法等待 {path}：{e}", path = program.display(), e))),
        }
        if cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(cancelled_error());
        }
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(CommandError::with_kind(
                crate::svn::error::ErrorKind::Timeout,
                tr!("{path} 运行超时", path = program.display()),
            ));
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    let stdout = out_thread.join().unwrap_or_default();
    while let Ok(line) = rx.try_recv() {
        on_line(&line);
    }
    let stderr = err_thread.join().unwrap_or_default();
    Ok(RunOutput {
        status: status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

/// Run without watching the output line by line.
pub fn run_simple(node: &dyn Node, program: &Path, args: &[&str], timeout: Duration) -> NodeResult<RunOutput> {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    node.run(program, &args, None, timeout, &mut |_| {})
}
