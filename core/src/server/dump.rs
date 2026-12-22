// OpenSvn original code. `svnadmin dump` / `load`: export a repository to a file and import a file
// into a new repository, on this computer or a remote server. The data is streamed, never held in
// memory, and there is no time limit; the user can cancel.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::env::Env;
use super::node::{NodeResult, RunOutput, Streams};
use super::repos::{self, require_repo, RepoSummary};
use super::timeutil::unix_now;
use super::tools;
use crate::svn::error::{CommandError, ErrorKind};

const PROGRESS_EVERY: Duration = Duration::from_millis(200);
/// How much of a dump file is read to see what it is.
const HEAD_BYTES: usize = 4 * 1024 * 1024;
/// Marks a repository an import made, so that only that one is removed when the import fails.
const MARKER: &str = "opensvn-load-marker";
const MESSAGE_MAX_CHARS: usize = 4000;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DumpParams {
    pub repo: String,
    /// `local` (this computer) or `server`.
    pub target: String,
    pub path: String,
    pub from: Option<u64>,
    pub to: Option<u64>,
    #[serde(default)]
    pub deltas: bool,
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadParams {
    /// The new repository.
    pub repo: String,
    /// `local` (this computer) or `server`.
    pub source: String,
    pub path: String,
    /// Give the repository a new UUID instead of the one in the file.
    #[serde(default)]
    pub new_uuid: bool,
    #[serde(default)]
    pub bypass_prop_validation: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DumpProgress {
    pub node: String,
    pub repo: String,
    /// `dump` or `load`
    pub op: &'static str,
    /// `start`, `run` or `done`
    pub phase: &'static str,
    /// The last version written or read (of the original, when loading).
    pub revision: u64,
    /// Dump: the first version to write.
    pub from: u64,
    /// Dump: the last version to write. 0 when unknown.
    pub total: u64,
    pub bytes: u64,
    /// Load: the size of the file. 0 when unknown.
    pub total_bytes: u64,
}

pub type ProgressFn<'a> = &'a mut dyn FnMut(DumpProgress);

#[derive(Debug, Clone, Serialize)]
pub struct DumpResult {
    pub path: String,
    pub target: String,
    pub bytes: u64,
    pub revision_from: u64,
    pub revision_to: u64,
    /// svnadmin's own warnings (a range that refers to older versions cannot be loaded alone).
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LoadResult {
    #[serde(flatten)]
    pub repo: RepoSummary,
}

#[derive(Debug, Clone, Serialize)]
pub struct Job {
    pub node: String,
    pub repo: String,
    pub op: &'static str,
    pub path: String,
    /// `local` or `server`: where the file is.
    pub place: String,
    pub running: bool,
    pub cancelling: bool,
    pub started: i64,
    pub revision: u64,
    pub from: u64,
    pub total: u64,
    pub bytes: u64,
    pub total_bytes: u64,
    /// Set once it has finished: the result, or the error.
    pub result: Option<Value>,
    pub error: Option<Box<CommandError>>,
}

struct Entry {
    job: Job,
    /// The repository's full path: two roots may hold the same name.
    repo_path: PathBuf,
    cancel: Arc<AtomicBool>,
}

/// Running jobs and the last finished one of each repository.
static JOBS: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

fn jobs() -> MutexGuard<'static, Vec<Entry>> {
    JOBS.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn status(node: &str) -> Vec<Job> {
    jobs().iter().filter(|e| e.job.node == node).map(|e| e.job.clone()).collect()
}

pub fn cancel(node: &str, repo: &str) -> bool {
    let mut found = false;
    for e in jobs().iter_mut().filter(|e| e.job.running && e.job.node == node && e.job.repo == repo) {
        e.job.cancelling = true;
        e.cancel.store(true, Ordering::SeqCst);
        found = true;
    }
    found
}

/// Set while the app is closing: no new job may start.
static CLOSING: AtomicBool = AtomicBool::new(false);

pub fn cancel_all() {
    for e in jobs().iter() {
        e.cancel.store(true, Ordering::SeqCst);
    }
}

/// `cancel_all` for good (the app is closing).
pub fn shutdown() {
    CLOSING.store(true, Ordering::SeqCst);
    cancel_all();
}

/// Whether no job is running; one stops counting only after it has cleaned up.
pub fn idle() -> bool {
    !jobs().iter().any(|e| e.job.running)
}

/// Refused while the repository is being exported or imported.
pub fn ensure_idle(env: &Env, repo: &str, verb: &str) -> NodeResult<()> {
    let path = env.repo_path(repo);
    if jobs().iter().any(|e| e.job.running && e.job.node == env.cfg.id && e.repo_path == path) {
        return Err(CommandError::with_kind(
            ErrorKind::ServerBusy,
            tr!("仓库 {repo} 正在导出或导入，不能{verb}。请等它完成或先取消。", repo, verb),
        ));
    }
    Ok(())
}

/// A registered job; reports progress and records how it ended.
struct Running {
    node: String,
    repo_path: PathBuf,
    cancel: Arc<AtomicBool>,
    sent: Instant,
    finished: bool,
}

impl Running {
    fn start(env: &Env, repo: &str, op: &'static str, path: &str, place: &str, (from, total): (u64, u64), total_bytes: u64) -> NodeResult<Running> {
        let repo_path = env.repo_path(repo);
        let node = env.cfg.id.clone();
        let mut jobs = jobs();
        // Looked at under the lock `cancel_all` takes: a job is either cancelled or never starts.
        if CLOSING.load(Ordering::SeqCst) {
            return Err(super::node::cancelled_error());
        }
        if jobs.iter().any(|e| e.job.running && e.job.node == node && e.repo_path == repo_path) {
            return Err(CommandError::with_kind(ErrorKind::ServerBusy, tr!("仓库 {repo} 正在导出或导入，请等它完成", repo)));
        }
        if op == "dump" && jobs.iter().any(|e| e.job.running && e.job.op == "dump" && e.job.path == path && e.job.place == place) {
            return Err(CommandError::with_kind(ErrorKind::ServerBusy, tr!("另一个导出正在写这个文件")));
        }
        jobs.retain(|e| !(e.job.node == node && e.repo_path == repo_path));
        let cancel = Arc::new(AtomicBool::new(false));
        let job = Job {
            node: node.clone(),
            repo: repo.into(),
            op,
            path: path.into(),
            place: place.into(),
            running: true,
            cancelling: false,
            started: unix_now(),
            revision: 0,
            from,
            total,
            bytes: 0,
            total_bytes,
            result: None,
            error: None,
        };
        jobs.push(Entry { job, repo_path: repo_path.clone(), cancel: cancel.clone() });
        Ok(Running { node, repo_path, cancel, sent: Instant::now(), finished: false })
    }

    fn with_job<T>(&self, f: impl FnOnce(&mut Job) -> T) -> Option<T> {
        jobs().iter_mut().find(|e| e.job.node == self.node && e.repo_path == self.repo_path).map(|e| f(&mut e.job))
    }

    fn report(&mut self, phase: &'static str, revision: Option<u64>, bytes: Option<u64>, progress: &mut dyn FnMut(DumpProgress)) {
        let event = self.with_job(|j| {
            j.revision = revision.unwrap_or(j.revision);
            j.bytes = bytes.unwrap_or(j.bytes);
            DumpProgress {
                node: j.node.clone(),
                repo: j.repo.clone(),
                op: j.op,
                phase,
                revision: j.revision,
                from: j.from,
                total: j.total,
                bytes: j.bytes,
                total_bytes: j.total_bytes,
            }
        });
        if phase != "run" || self.sent.elapsed() >= PROGRESS_EVERY {
            self.sent = Instant::now();
            if let Some(event) = event {
                progress(event);
            }
        }
    }

    fn finish<T: Serialize>(mut self, outcome: NodeResult<T>, progress: &mut dyn FnMut(DumpProgress)) -> NodeResult<T> {
        self.with_job(|j| {
            j.running = false;
            match &outcome {
                Ok(r) => j.result = serde_json::to_value(r).ok(),
                Err(e) => j.error = Some(Box::new(e.clone())),
            }
        });
        self.finished = true;
        self.report("done", None, None, progress);
        outcome
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if !self.finished {
            self.with_job(|j| j.running = false);
        }
    }
}

// ------------------------------------------------------------------ paths

/// `target` / `source`: whether the file is on the server (a local node has only this computer).
fn on_server(env: &Env, place: &str) -> NodeResult<bool> {
    match place {
        "local" => Ok(false),
        "server" => Ok(!env.node.is_local()),
        _ => Err(CommandError::other(tr!("位置只能是 local 或 server"))),
    }
}

fn file_path(server: bool, path: &str) -> NodeResult<String> {
    if path.contains(['\n', '\r', '\0']) {
        return Err(CommandError::other(tr!("文件路径无效")));
    }
    if server {
        if !path.starts_with('/') || path.ends_with('/') {
            return Err(CommandError::other(tr!("请填服务器上的完整文件路径（以 / 开头）")));
        }
        return Ok(path.to_string());
    }
    let path = super::config::expand_home(path);
    if !Path::new(&path).is_absolute() {
        return Err(CommandError::other(tr!("请填完整的文件路径")));
    }
    Ok(path)
}

/// `/bin/sh -c <script> sh <args>` on the node, streamed.
fn sh_stream(
    env: &Env,
    script: &str,
    args: Vec<String>,
    io: Streams,
    cancel: &AtomicBool,
    on_line: &mut dyn FnMut(&str),
    on_bytes: &mut dyn FnMut(u64),
) -> NodeResult<RunOutput> {
    let mut all = vec!["-c".to_string(), script.to_string(), "sh".to_string()];
    all.extend(args);
    env.node.run_stream(Path::new("/bin/sh"), &all, io, cancel, on_line, on_bytes)
}

fn server_size(env: &Env, path: &str) -> Option<u64> {
    let out = env
        .node
        .run(Path::new("/bin/sh"), &["-c".into(), "wc -c < \"$1\"".into(), "sh".into(), path.into()], None, super::node::RUN_TIMEOUT, &mut |_| {})
        .ok()?;
    out.success().then(|| out.stdout.trim().parse().ok()).flatten()
}

fn short(text: &str) -> String {
    let chars: Vec<char> = text.trim().chars().collect();
    chars[chars.len().saturating_sub(MESSAGE_MAX_CHARS)..].iter().collect()
}

// ------------------------------------------------------------------ dump

fn random_hex(len: usize) -> String {
    let mut random = vec![0u8; len];
    let _ = getrandom::fill(&mut random);
    random.iter().map(|b| format!("{b:02x}")).collect()
}

/// Make the empty temporary file; fails when something is already there.
fn create_partial(env: &Env, server: bool, partial: &str) -> NodeResult<()> {
    let failed = |why: String| CommandError::other(tr!("无法写入 {partial}：{why}", partial, why));
    if !server {
        return File::options().write(true).create_new(true).open(partial).map(|_| ()).map_err(|e| failed(e.to_string()));
    }
    let args = ["-c".into(), "set -C; : > \"$1\"".into(), "sh".into(), partial.into()];
    let out = env.node.run(Path::new("/bin/sh"), &args, None, super::node::RUN_TIMEOUT, &mut |_| {})?;
    if out.success() {
        Ok(())
    } else {
        Err(failed(out.failure_text()))
    }
}

/// `* Dumped revision 12.`
fn dumped_revision(line: &str) -> Option<u64> {
    line.strip_prefix("* Dumped revision ")?.trim_end_matches('.').parse().ok()
}

pub fn dump(env: &Env, p: &DumpParams, progress: ProgressFn) -> NodeResult<DumpResult> {
    let source = require_repo(env, &p.repo)?;
    let server = on_server(env, &p.target)?;
    let path = file_path(server, &p.path)?;
    let repo_text = source.to_string_lossy().into_owned();
    let youngest: u64 = env
        .run_tool_ok("svnlook", &["youngest", &repo_text])?
        .trim()
        .parse()
        .map_err(|_| CommandError::other(tr!("读不到仓库的版本号")))?;
    let (from, to) = (p.from.unwrap_or(0), p.to.unwrap_or(youngest));
    if from > to || to > youngest {
        return Err(CommandError::other(tr!("版本范围无效：仓库现在是 r{youngest}", youngest)));
    }
    // A name of its own: `<path>.partial` may be a file of the user's.
    let partial = format!("{path}.{}.partial", random_hex(6));
    let exists = |file: &str| if server { env.node.exists(Path::new(file)) } else { Path::new(file).exists() };
    let is_dir = if server { env.node.is_dir(Path::new(&path)) } else { Path::new(&path).is_dir() };
    if is_dir {
        return Err(CommandError::other(tr!("这是一个目录，请填文件名：{path}", path)));
    }
    if exists(&path) && !p.overwrite {
        return Err(CommandError::with_kind(ErrorKind::DuplicateName, tr!("文件已经存在：{path}", path)));
    }
    let svnadmin = tools::require(env.node.as_ref(), "svnadmin")?.path;
    let mut args: Vec<String> = vec![svnadmin, "dump".into(), repo_text, "-r".into(), format!("{from}:{to}")];
    if p.deltas {
        args.push("--deltas".into());
    }
    let place = if server { "server" } else { "local" };
    let mut job = Running::start(env, &p.repo, "dump", &path, place, (from, to), 0)?;
    job.report("start", None, None, progress);
    if let Err(e) = create_partial(env, server, &partial) {
        return job.finish(Err(e), progress);
    }
    // From here on the file is ours, to rename or to remove.
    let outcome = dump_into(env, &mut job, args, server, &partial, progress).and_then(|(out, bytes)| {
        if !out.success() {
            return Err(CommandError::other(tr!("导出没有完成：{value}", value = short(&out.stderr))));
        }
        // Looked at again: a file may have appeared while the export ran.
        if exists(&path) && !p.overwrite {
            return Err(CommandError::with_kind(ErrorKind::DuplicateName, tr!("文件已经存在：{path}", path)));
        }
        let bytes = if server {
            let size = server_size(env, &partial).unwrap_or(0);
            env.node.rename(Path::new(&partial), Path::new(&path))?;
            size
        } else {
            std::fs::rename(&partial, &path).map_err(|e| CommandError::other(tr!("无法保存 {path}：{e}", path, e)))?;
            bytes
        };
        let warnings = out.stderr.lines().filter(|l| l.starts_with("WARNING")).take(20).map(str::to_string).collect();
        Ok(DumpResult { path: path.clone(), target: place.into(), bytes, revision_from: from, revision_to: to, warnings })
    });
    if outcome.is_err() {
        if server {
            let _ = env.node.remove_file(Path::new(&partial));
        } else {
            let _ = std::fs::remove_file(&partial);
        }
    }
    job.finish(outcome, progress)
}

fn dump_into(
    env: &Env,
    job: &mut Running,
    args: Vec<String>,
    server: bool,
    partial: &str,
    progress: &mut dyn FnMut(DumpProgress),
) -> NodeResult<(RunOutput, u64)> {
    let cancel = job.cancel.clone();
    // svnadmin warns in the middle of its progress lines; the end of stderr may not keep them.
    let mut warnings = Vec::new();
    let revision = std::cell::Cell::new(0);
    let mut bytes = 0;
    let mut out = if server {
        let mut full = vec![partial.to_string()];
        full.extend(args);
        let shared = std::cell::RefCell::new((job, progress));
        // The data stays on the server, so its size is asked for now and then, from a thread of its
        // own: the reading of svnadmin's lines must never wait for it.
        let size = AtomicU64::new(0);
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut looked = Instant::now();
                while !done.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(100));
                    if looked.elapsed() >= Duration::from_secs(3) {
                        looked = Instant::now();
                        size.store(server_size(env, partial).unwrap_or(0), Ordering::SeqCst);
                    }
                }
            });
            let out = sh_stream(
                env,
                "out=$1; shift; exec \"$@\" > \"$out\"",
                full,
                Streams::default(),
                &cancel,
                &mut |line| match dumped_revision(line) {
                    Some(n) => {
                        let (job, progress) = &mut *shared.borrow_mut();
                        job.report("run", Some(n), None, *progress);
                    }
                    None if line.starts_with("WARNING") => warnings.push(line.to_string()),
                    None => {}
                },
                &mut |_| {
                    let (job, progress) = &mut *shared.borrow_mut();
                    job.report("run", None, Some(size.load(Ordering::SeqCst)), *progress);
                },
            );
            done.store(true, Ordering::SeqCst);
            out
        })?
    } else {
        let mut file = File::options().write(true).open(partial).map_err(|e| CommandError::other(tr!("无法写入 {partial}：{e}", partial, e)))?;
        let io = Streams { input: None, output: Some(&mut file) };
        let program = args[0].clone();
        let shared = std::cell::RefCell::new((job, progress));
        let out = env.node.run_stream(
            Path::new(&program),
            &args[1..],
            io,
            &cancel,
            &mut |line| match dumped_revision(line) {
                Some(n) => revision.set(n),
                None if line.starts_with("WARNING") => warnings.push(line.to_string()),
                None => {}
            },
            &mut |n| {
                bytes = n;
                let (job, progress) = &mut *shared.borrow_mut();
                job.report("run", Some(revision.get()), Some(n), *progress);
            },
        )?;
        file.sync_all().map_err(|e| CommandError::other(tr!("无法写入 {partial}：{e}", partial, e)))?;
        let (job, progress) = shared.into_inner();
        job.report("run", Some(revision.get()), Some(bytes), progress);
        out
    };
    if out.success() {
        out.stderr = warnings.join("\n");
    }
    Ok((out, bytes))
}

// ------------------------------------------------------------------ load

/// The headers of one record of a dump file and where the next one starts.
fn record(data: &[u8], mut at: usize) -> Option<(Vec<(String, String)>, usize)> {
    while data.get(at) == Some(&b'\n') {
        at += 1;
    }
    let mut headers = Vec::new();
    loop {
        let end = at + data.get(at..)?.iter().position(|b| *b == b'\n')?;
        let line = &data[at..end];
        at = end + 1;
        if line.is_empty() {
            break;
        }
        let line = String::from_utf8_lossy(line);
        let (k, v) = line.split_once(':')?;
        headers.push((k.to_string(), v.trim_start().to_string()));
    }
    let length: usize = headers.iter().find(|(k, _)| k == "Content-length").and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    Some((headers, at.saturating_add(length)))
}

/// Why a file cannot be imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    NotDump,
    Compressed,
    Incremental,
}

/// What the beginning of a file says.
#[derive(Debug, Default)]
struct Head {
    format: Option<u32>,
    uuid: Option<String>,
    first_revision: Option<u64>,
    problem: Option<(Problem, String)>,
}

fn compression(head: &[u8]) -> Option<&'static str> {
    let magics: [(&[u8], &str); 7] = [
        (&[0x1f, 0x8b], "gzip"),
        (b"PK\x03\x04", "zip"),
        (b"PK\x05\x06", "zip"),
        (b"PK\x07\x08", "zip"),
        (b"BZh", "bzip2"),
        (&[0xfd, b'7', b'z', b'X', b'Z', 0], "xz"),
        (&[0x28, 0xb5, 0x2f, 0xfd], "zstd"),
    ];
    magics.iter().find(|(m, _)| head.starts_with(m)).map(|(_, name)| *name)
}

/// Whether the file can be loaded into an empty repository, judged from its beginning.
fn read_head(head: &[u8]) -> Head {
    let mut found = Head::default();
    if let Some(kind) = compression(head) {
        found.problem = Some((Problem::Compressed, tr!("这是 {kind} 压缩过的文件，请先解压再导入", kind)));
        return found;
    }
    if !head.starts_with(b"SVN-fs-dump-format-version:") {
        found.problem = Some((Problem::NotDump, tr!("这不是 svnadmin 的导出（dump）文件")));
        return found;
    }
    let field = |headers: &[(String, String)], name: &str| headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
    let mut at = 0;
    let mut added: Vec<String> = Vec::new();
    while let Some((headers, next)) = record(head, at) {
        at = next;
        found.format = found.format.or_else(|| field(&headers, "SVN-fs-dump-format-version").and_then(|v| v.parse().ok()));
        found.uuid = found.uuid.take().or_else(|| field(&headers, "UUID"));
        if let Some(rev) = field(&headers, "Revision-number").and_then(|v| v.parse::<u64>().ok()) {
            if found.first_revision.is_some() {
                break;
            }
            found.first_revision = Some(rev);
            if rev == 0 {
                break;
            }
            continue;
        }
        let (Some(rev), Some(path)) = (found.first_revision, field(&headers, "Node-path")) else { continue };
        // A full export of r N only adds: every parent comes first, nothing older is referred to.
        let action = field(&headers, "Node-action").unwrap_or_default();
        let parent_known = path.rsplit_once('/').is_none_or(|(p, _)| added.iter().any(|a| a == p));
        let older = field(&headers, "Node-copyfrom-rev").and_then(|v| v.parse::<u64>().ok()).is_some_and(|c| c < rev);
        let root_props = path.is_empty() && action == "change";
        if !root_props && (action != "add" || !parent_known || older) {
            found.problem = Some((
                Problem::Incremental,
                tr!("这是增量导出：第一个版本是 r{rev}，内容依赖更早的版本，不能单独导入。请用完整的导出文件。", rev),
            ));
            break;
        }
        added.push(path);
    }
    found
}

#[derive(Debug, Clone, Serialize)]
pub struct LoadCheck {
    /// The size of the file.
    pub bytes: u64,
    pub first_revision: Option<u64>,
    pub uuid: Option<String>,
    /// The dump format version.
    pub format: Option<u32>,
    pub problem: Option<Problem>,
    pub message: Option<String>,
}

/// Look at a file before importing it. Only a file that cannot be read is an error.
pub fn load_check(env: &Env, source: &str, path: &str) -> NodeResult<LoadCheck> {
    let server = on_server(env, source)?;
    let path = file_path(server, path)?;
    let (head, bytes) = inspect_source(env, server, &path)?;
    let found = read_head(&head);
    let (problem, message) = found.problem.unzip();
    Ok(LoadCheck { bytes, first_revision: found.first_revision, uuid: found.uuid, format: found.format, problem, message })
}

/// The original version a load line speaks of.
fn loaded_revision(line: &str) -> Option<u64> {
    let rest = line.strip_prefix("<<< Started new transaction, based on original revision ")?;
    rest.trim().parse().ok()
}

fn load_error(stderr: &str, bypassed: bool) -> CommandError {
    let text = short(stderr);
    if bypassed && text.contains("bypass-prop-validation") && (text.contains("accept option") || text.contains("invalid option")) {
        return CommandError::other(tr!("服务器上的 svnadmin 版本太旧，没有“跳过属性检查”这个参数（--bypass-prop-validation）"));
    }
    if !bypassed && (text.contains("E125005") || text.contains("bypass-prop-validation")) {
        return CommandError::with_kind(
            ErrorKind::LoadPropInvalid,
            tr!("导出文件里有不规范的属性（换行符或编码），导入没有完成。可以跳过属性检查后重试。\n{text}", text),
        );
    }
    CommandError::other(tr!("导入没有完成：{text}", text))
}

/// Read the beginning of the source and its size.
fn inspect_source(env: &Env, server: bool, path: &str) -> NodeResult<(Vec<u8>, u64)> {
    let unreadable = |why: String| CommandError::with_kind(ErrorKind::NotFound, tr!("读不到文件 {path}：{why}", path, why));
    let mut head = Vec::new();
    if server {
        let io = Streams { input: None, output: Some(&mut head) };
        let out = sh_stream(
            env,
            "[ -f \"$1\" ] || { exit 3; }; exec head -c \"$2\" \"$1\"",
            vec![path.to_string(), HEAD_BYTES.to_string()],
            io,
            &AtomicBool::new(false),
            &mut |_| {},
            &mut |_| {},
        )?;
        if !out.success() {
            return Err(unreadable(if out.status == 3 { tr!("不是文件") } else { out.failure_text() }));
        }
        let size = server_size(env, path).unwrap_or(0);
        Ok((head, size))
    } else {
        let meta = std::fs::metadata(path).map_err(|e| unreadable(e.to_string()))?;
        if !meta.is_file() {
            return Err(unreadable(tr!("不是文件")));
        }
        File::open(path)
            .and_then(|f| f.take(HEAD_BYTES as u64).read_to_end(&mut head))
            .map_err(|e| unreadable(e.to_string()))?;
        Ok((head, meta.len()))
    }
}

pub fn load(env: &Env, p: &LoadParams, progress: ProgressFn) -> NodeResult<LoadResult> {
    let server = on_server(env, &p.source)?;
    let path = file_path(server, &p.path)?;
    let (head, size) = inspect_source(env, server, &path)?;
    if let Some((_, why)) = read_head(&head).problem {
        return Err(CommandError::with_kind(ErrorKind::InvalidValue, why));
    }
    let svnadmin = tools::require(env.node.as_ref(), "svnadmin")?.path;
    let place = if server { "server" } else { "local" };
    let mut job = Running::start(env, &p.repo, "load", &path, place, (0, 0), size)?;
    // Refuses a name that is taken, and sets up conf like any new repository.
    if let Err(e) = repos::create(env, &p.repo, false) {
        return job.finish(Err(e), progress);
    }
    let target = env.repo_path(&p.repo);
    let token = random_hex(8);
    let outcome = (|| {
        env.node.write_atomic(&target.join(MARKER), token.as_bytes())?;
        // The server's scheduled backup must not copy a half loaded repository.
        let _hold = super::cron::hold(env, &p.repo, &tr!("导入"))?;
        job.report("start", None, None, progress);
        let mut args: Vec<String> = vec!["load".into(), target.to_string_lossy().into_owned()];
        args.push(if p.new_uuid { "--ignore-uuid".into() } else { "--force-uuid".into() });
        if p.bypass_prop_validation {
            args.push("--bypass-prop-validation".into());
        }
        let cancel = job.cancel.clone();
        let shared = std::cell::RefCell::new((&mut job, &mut *progress));
        let out = if server {
            let mut full = vec![path.clone(), svnadmin.clone()];
            full.extend(args);
            sh_stream(
                env,
                "in=$1; shift; exec \"$@\" < \"$in\"",
                full,
                Streams::default(),
                &cancel,
                &mut |line| {
                    if let Some(n) = loaded_revision(line) {
                        let (job, progress) = &mut *shared.borrow_mut();
                        job.report("run", Some(n), None, *progress);
                    }
                },
                &mut |_| {},
            )?
        } else {
            let mut file = File::open(&path).map_err(|e| CommandError::other(tr!("读不到 {path}：{e}", path, e)))?;
            let io = Streams { input: Some(&mut file), output: None };
            env.node.run_stream(
                Path::new(&svnadmin),
                &args,
                io,
                &cancel,
                &mut |line| {
                    if let Some(n) = loaded_revision(line) {
                        let (job, progress) = &mut *shared.borrow_mut();
                        job.report("run", Some(n), None, *progress);
                    }
                },
                &mut |n| {
                    let (job, progress) = &mut *shared.borrow_mut();
                    job.report("run", None, Some(n), *progress);
                },
            )?
        };
        if !out.success() {
            return Err(load_error(&out.stderr, p.bypass_prop_validation));
        }
        env.node.remove_file(&target.join(MARKER))?;
        Ok(())
    })();
    let outcome = match outcome {
        Ok(()) => repos::info(env, &p.repo).map(|i| LoadResult { repo: i.summary }),
        Err(e) => Err(remove_half_made(env, &target, &token, e)),
    };
    job.finish(outcome, progress)
}

/// Remove the repository this import made, and only that one.
fn remove_half_made(env: &Env, target: &Path, token: &str, mut error: CommandError) -> CommandError {
    let marker = env.read_text(&target.join(MARKER)).ok();
    let ours = marker.as_deref() == Some(token);
    let removed = ours && env.node.remove_dir_all(target).is_ok();
    if !removed {
        let shown = env.shown(target);
        // Not "cancelled" any more: the page would report success and drop the sentence.
        if error.kind == ErrorKind::Cancelled {
            error = CommandError::other(tr!("导入已取消，但没能删除这次新建的半成品仓库，请手动检查：{shown}", shown));
        } else {
            error.message = tr!("{message}\n没能删除这次新建的半成品仓库，请手动检查：{shown}", message = error.message, shown);
        }
    }
    error
}
