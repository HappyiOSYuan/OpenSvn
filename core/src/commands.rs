// Command implementations: argument validation and forwarding only.
// `rpc.rs` decodes the request parameters and calls these.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::files::ignore::{self, IgnoreChange, IgnoreResult};
use crate::files::list::{self as dirlist, DirItem, ItemDetail};
use crate::files::locks::{self, LockInfo, LockOutcome};
use crate::files::moves::{self, FileOpUndo, MoveResult, RenameCandidate};
use crate::files::props::{self, PropResult};
use crate::changelist::{self, AddResult, ChangelistInfo, DeleteResult, RemoveResult, RenameResult};
use crate::rpc::Ctx;
use crate::status_cache;
use crate::wcdb;
use crate::svn::auth_cache::{self, SavedAccount};
use crate::svn::conflict::{self, ConflictDetail, ResolveChoice, ResolveResult, TreeResolveResult};
use crate::svn::branches::{self, ListEntry, MergeFile, MergePrecheck, RepoBranches, RepoLayout};
use crate::svn::diff::{DiffFile, DiffStat};
use crate::svn::diffplus::{self, DiffOptions};
use crate::svn::error::CommandError;
use crate::svn::executor::{cancel_op, configure_svn_executable, register_cancel};
use crate::svn::locate::{self, SvnDetection};
use crate::svn::net::{self, Credentials, NetCall};
use crate::svn::pins;
use crate::svn::transfer;
use crate::svn::relocate::{self, RelocateCheck, RelocateResult};
use crate::snapshot::rev_ops::{self as rev_snapshots, RestoreUndoResult};
use crate::svn::rev_ops::{self as rev_ops, CompareResult, RestoreOptions, RevertPrecheck, Side};
use crate::svn::operations::{
    BlameLine, CheckoutResult, CommitResult, IncomingCount, LogQuery, RevisionFile, UpdateResult,
};
use crate::snapshot::query::{SnapshotDetail, SnapshotSummary};
use crate::snapshot::restore::{RestoreResult, UndoResult};
use crate::snapshot::stash::{self, ApplyResult, SaveResult, StashDetail, StashSummary};
use crate::snapshot::{self, ClearReport, Env as SnapshotEnv, Usage};
use crate::svn::precommit::PrecommitReport;
use crate::svn::store::{self, Settings, WorkspaceEntry};
use crate::svn::types::{SvnInfo, SvnLogEntry, SvnStatus};
use crate::snapshot::branch_ops::{self, Failed, MergeUndoResult, SwitchUndoResult};
use crate::svn::{operations, SvnError};

const INSTALL_TIMEOUT: Duration = Duration::from_secs(30 * 60);
static INSTALLING: AtomicBool = AtomicBool::new(false);

pub(crate) fn config_dir_opt(ctx: &Ctx) -> Option<PathBuf> {
    Some(ctx.config_dir.clone())
}

fn read_custom_path(ctx: &Ctx) -> Option<String> {
    store::load_settings(&config_dir_opt(ctx)?).svn_path
}

/// Detect svn and, when usable, make it the executable for all later calls.
async fn detect_and_apply(ctx: &Ctx) -> Result<SvnDetection, CommandError> {
    let custom = read_custom_path(ctx);
    let detection = locate::detect(custom.as_deref()).await;
    if let SvnDetection::Found { path, .. } = &detection {
        configure_svn_executable(Some(path))
            .await
            .map_err(|e: SvnError| CommandError::from(e))?;
    }
    Ok(detection)
}

/// Check that `path` is a usable svn (1.8 or newer).
async fn validate_svn_path(path: &str) -> Result<(), CommandError> {
    let version = crate::svn::executor::probe_version(std::path::Path::new(path))
        .await
        .map_err(|e| CommandError::other(tr!("该文件不是可用的 svn：{e}", e)))?;
    match locate::parse_version(&version) {
        Some(v) if locate::version_is_supported(v) => Ok(()),
        Some(_) => Err(tr!("svn 版本 {version} 过旧，需要 1.8 或更高", version).into()),
        None => Err(tr!("无法识别 svn 版本：{version}", version).into()),
    }
}

pub async fn svn_detect(ctx: &Ctx) -> Result<SvnDetection, CommandError> {
    detect_and_apply(ctx).await
}

pub async fn svn_set_custom_path(
    ctx: &Ctx,
    path: String,
) -> Result<SvnDetection, CommandError> {
    let path = path.trim().to_string();
    if path.is_empty() {
        return Err(tr!("路径不能为空").into());
    }
    validate_svn_path(&path).await?;
    let dir = config_dir(ctx)?;
    let mut settings = store::load_settings(&dir);
    settings.svn_path = Some(path);
    store::save_settings(&dir, &settings)?;
    detect_and_apply(ctx).await
}

/// Saved `svn.simple` logins from svn's authentication cache.
pub async fn svn_auth_list() -> Result<Vec<SavedAccount>, CommandError> {
    Ok(auth_cache::list().await?)
}

/// Forget one saved login (cache file, plus the macOS keychain item).
pub async fn svn_auth_remove(realm: String, username: String) -> Result<(), CommandError> {
    Ok(auth_cache::remove(&realm, &username).await?)
}

pub fn settings_get(ctx: &Ctx) -> Result<Settings, CommandError> {
    Ok(store::load_settings(&config_dir(ctx)?))
}

/// `patch` may hold `theme` ("system" | "light" | "dark") and `svn_path` (string,
/// or null to clear). A new `svn_path` is checked and applied at once.
pub async fn settings_set(
    ctx: &Ctx,
    patch: serde_json::Value,
) -> Result<Settings, CommandError> {
    let dir = config_dir(ctx)?;
    let current = store::load_settings(&dir);
    let next = store::apply_settings_patch(&current, &patch)?;
    let path_changed = next.svn_path != current.svn_path;
    if path_changed {
        if let Some(path) = next.svn_path.as_deref() {
            validate_svn_path(path).await?;
        }
    }
    store::save_settings(&dir, &next)?;
    if path_changed {
        detect_and_apply(ctx).await?;
    }
    Ok(next)
}

#[derive(Serialize)]
pub struct AppInfo {
    pub version: String,
    pub svn: SvnDetection,
    /// `macos`, `windows` or `linux`.
    pub platform: String,
    /// Whether the window has a system material (macOS vibrancy, Windows 11 Mica).
    /// When false the frontend paints solid sidebar and window colors.
    pub vibrancy: bool,
}

fn platform_name(os: &str) -> &'static str {
    match os {
        "macos" => "macos",
        "windows" => "windows",
        _ => "linux",
    }
}

/// Windows 11 starts at build 22000; Mica needs it.
const WINDOWS_MICA_MIN_BUILD: u32 = 22000;

/// Build number out of `cmd /c ver` output, e.g. `Microsoft Windows [Version 10.0.22631.4037]`.
fn parse_windows_build(ver: &str) -> Option<u32> {
    let start = ver.find("Version")? + "Version".len();
    let version = ver[start..].trim_start().split(|c: char| c == ']' || c.is_whitespace()).next()?;
    version.split('.').nth(2)?.parse().ok()
}

fn has_vibrancy(os: &str, windows_build: Option<u32>) -> bool {
    match os {
        "macos" => true,
        "windows" => windows_build.is_some_and(|b| b >= WINDOWS_MICA_MIN_BUILD),
        _ => false,
    }
}

async fn windows_build() -> Option<u32> {
    let output = Command::new("cmd")
        .args(["/C", "ver"])
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .ok()?;
    parse_windows_build(&String::from_utf8_lossy(&output.stdout))
}

pub async fn app_info(ctx: &Ctx) -> Result<AppInfo, CommandError> {
    let os = std::env::consts::OS;
    let build = if os == "windows" { windows_build().await } else { None };
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        svn: detect_and_apply(ctx).await?,
        platform: platform_name(os).to_string(),
        vibrancy: has_vibrancy(os, build),
    })
}

#[derive(Serialize, Clone)]
struct InstallLog {
    stream: &'static str,
    line: String,
}

#[derive(Serialize, Clone)]
struct InstallFinished {
    code: Option<i32>,
}

struct InstallGuard;
impl Drop for InstallGuard {
    fn drop(&mut self) {
        INSTALLING.store(false, Ordering::SeqCst);
    }
}

/// macOS only, and only when Homebrew exists: `brew install subversion`.
/// Streams "svn-install-log" events, then emits "svn-install-finished".
/// Never elevates privileges.
pub async fn svn_install_brew(ctx: &Ctx) -> Result<Option<i32>, CommandError> {
    if !cfg!(target_os = "macos") {
        return Err(tr!("一键安装仅支持 macOS 上的 Homebrew").into());
    }
    let brew = locate::brew_path().ok_or(tr!("未检测到 Homebrew"))?;
    if INSTALLING.swap(true, Ordering::SeqCst) {
        return Err(tr!("安装正在进行中").into());
    }
    let _guard = InstallGuard;

    let brew_dir = brew.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut cmd = Command::new(&brew);
    cmd.args(["install", "subversion"]);
    cmd.env("PATH", format!("{brew_dir}:/usr/bin:/bin:/usr/sbin:/sbin"));
    cmd.env("HOMEBREW_NO_ENV_HINTS", "1");
    cmd.env("HOMEBREW_NO_COLOR", "1");
    cmd.env("NONINTERACTIVE", "1");
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.kill_on_drop(true);

    let mut child = cmd.spawn().map_err(|e| CommandError::other(tr!("无法启动 brew：{e}", e)))?;
    let stdout = child.stdout.take().ok_or(tr!("无法读取 brew 输出"))?;
    let stderr = child.stderr.take().ok_or(tr!("无法读取 brew 输出"))?;

    let pump = |ctx: Ctx, stream: &'static str, reader: Box<dyn tokio::io::AsyncRead + Unpin + Send>| {
        tokio::spawn(async move {
            let mut lines = BufReader::new(reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = ctx.emit("svn-install-log", InstallLog { stream, line });
            }
        })
    };
    let out_task = pump(ctx.clone(), "stdout", Box::new(stdout));
    let err_task = pump(ctx.clone(), "stderr", Box::new(stderr));

    let code = match tokio::time::timeout(INSTALL_TIMEOUT, child.wait()).await {
        Ok(Ok(status)) => status.code(),
        Ok(Err(e)) => return Err(tr!("等待 brew 失败：{e}", e).into()),
        Err(_) => {
            let _ = child.kill().await;
            let _ = ctx.emit("svn-install-finished", InstallFinished { code: None });
            return Err(tr!("安装超时（30 分钟）").into());
        }
    };
    let _ = out_task.await;
    let _ = err_task.await;
    let _ = ctx.emit("svn-install-finished", InstallFinished { code });
    Ok(code)
}

pub(crate) fn validate_wc_path(path: &str) -> Result<(), CommandError> {
    if path.trim().is_empty() {
        return Err(tr!("工作副本路径不能为空").into());
    }
    if !std::path::Path::new(path).is_dir() {
        return Err(tr!("目录不存在：{path}", path).into());
    }
    Ok(())
}

fn config_dir(ctx: &Ctx) -> Result<PathBuf, CommandError> {
    Ok(ctx.config_dir.clone())
}

/// A full status. Its result is also kept as the base of the live-refresh deltas and written to
/// the disk cache `svn_status_cached` reads.
pub async fn svn_status(ctx: &Ctx, path: String) -> Result<Vec<SvnStatus>, CommandError> {
    validate_wc_path(&path)?;
    let items = operations::status(&path).await?;
    ctx.watch.set_table(&path, &items);
    status_cache::save(&ctx.config_dir, &path, &items);
    Ok(items)
}

/// The last full status when it is at most 24 hours old, else null.
pub fn svn_status_cached(ctx: &Ctx, path: String) -> Result<Option<status_cache::CachedStatus>, CommandError> {
    Ok(status_cache::load(&ctx.config_dir, &path))
}

/// The tracked items wc.db marks as possibly changed, asked of svn with a targeted status.
/// `queried`: the paths asked about (one not in `items` is clean). Null when wc.db cannot be used
/// (unknown format, unreadable, more than 2000 candidates): the full status then does everything.
/// It leaves the live-refresh table alone: the list is partial, untracked files are missing.
pub async fn svn_status_fast(path: String) -> Result<Option<FastStatus>, CommandError> {
    validate_wc_path(&path)?;
    let root = PathBuf::from(&path);
    let found = tokio::task::spawn_blocking(move || wcdb::candidates(&root)).await.map_err(|e| CommandError::other(e.to_string()))?;
    let Ok(queried) = found else { return Ok(None) };
    let items = if queried.is_empty() { Vec::new() } else { operations::status_targets(&path, &queried).await? };
    Ok(Some(FastStatus { items, queried }))
}

#[derive(serde::Serialize)]
pub struct FastStatus {
    pub items: Vec<SvnStatus>,
    pub queried: Vec<String>,
}

/// Start pushing `wc-status-delta` events for this working copy.
pub fn wc_watch(ctx: &Ctx, path: String) -> Result<(), CommandError> {
    validate_wc_path(&path)?;
    ctx.watch.start(ctx, &path).map_err(CommandError::other)
}

pub fn wc_unwatch(ctx: &Ctx, path: String) -> Result<(), CommandError> {
    ctx.watch.stop(&path);
    Ok(())
}

pub async fn svn_info(ctx: &Ctx, path: String) -> Result<SvnInfo, CommandError> {
    validate_wc_path(&path)?;
    let mut info = operations::info(&path).await?;
    if let Ok(newest) = operations::working_revision(&path).await {
        info.revision = info.revision.max(newest);
    }
    // The "stay at rN" note only holds while the working copy still is at rN.
    info.pinned_revision = match pins::get(&ctx.config_dir, &path) {
        Some(pinned) if pinned == info.revision => Some(pinned),
        Some(_) => {
            pins::clear(&ctx.config_dir, &path);
            None
        }
        None => None,
    };
    Ok(info)
}

/// With `base_url` (another branch or tag of the repository) and a revision, `file` is relative
/// to that URL and the change is read from the server. `options` (ignore whitespace / line ends)
/// adds the hidden line count and the other view facts to the result; a working-copy diff also
/// carries the `fingerprint` and the `changes` that `svn_revert_hunk` asks for.
#[allow(clippy::too_many_arguments)]
pub async fn svn_diff(
    ctx: &Ctx,
    path: String,
    file: String,
    revision: Option<u64>,
    force: bool,
    base_url: Option<String>,
    credentials: Option<Credentials>,
    options: Option<DiffOptions>,
) -> Result<DiffFile, CommandError> {
    validate_wc_path(&path)?;
    let options = options.unwrap_or_default();
    let fingerprint = if revision.is_none() { diffplus::fingerprint_of(&std::path::Path::new(&path).join(&file)) } else { None };
    let (p, f) = (&path, &file);
    let (result, call) = if let (Some(base), Some(rev)) = (base_url.as_deref(), revision) {
        let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
        let session = &call.session;
        let run = |ext: Option<String>| async move { operations::diff_at_url_ext(p, base, f, rev, session, ext.as_deref()).await };
        (call.finish(diffplus::with_options(options, run).await).await?, Some(call))
    } else {
        let run = |ext: Option<String>| async move { operations::diff_ext(p, f, revision, force, ext.as_deref()).await };
        (diffplus::with_options(options, run).await?, None)
    };
    let mut result = result;
    if !result.binary && result.too_large.is_none() {
        result.fingerprint = fingerprint;
    }
    // A binary file in a revision's diff: say how big it was before and after.
    if let (true, Some(rev)) = (result.binary, revision) {
        let call = match call {
            Some(call) => call,
            None => NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await,
        };
        let (after, before) = operations::binary_sizes_at(&path, &file, rev, base_url.as_deref(), &call.session).await;
        result.size = after;
        result.base_size = before;
    }
    Ok(result)
}

pub async fn svn_diff_stats(path: String) -> Result<Vec<DiffStat>, CommandError> {
    validate_wc_path(&path)?;
    Ok(operations::diff_stats(&path).await?)
}

/// Local rule check of the files about to be committed; `svn_cancel("precommit")` stops it.
pub async fn svn_precommit_check(
    path: String,
    files: Vec<String>,
) -> Result<PrecommitReport, CommandError> {
    validate_wc_path(&path)?;
    operations::check_targets(&files)?;
    let cancel = register_cancel("precommit");
    Ok(operations::precommit_check(&path, &files, Some(&cancel)).await?)
}

pub(crate) fn snapshot_env(ctx: &Ctx) -> SnapshotEnv {
    SnapshotEnv::new(ctx.config_dir.clone())
}

/// The id of the snapshot an operation saved first (None: nothing to save, or `skip_snapshot`).
#[derive(Serialize)]
pub struct SnapshotRef {
    pub snapshot_id: Option<String>,
}

/// An operation's own result plus the id of the snapshot saved before it.
#[derive(Serialize)]
pub struct WithSnapshot<T: Serialize> {
    #[serde(flatten)]
    pub value: T,
    pub snapshot_id: Option<String>,
}

fn with_snapshot<T: Serialize>((value, snapshot_id): (T, Option<String>)) -> WithSnapshot<T> {
    WithSnapshot { value, snapshot_id }
}

/// Stores the content that would be lost first. A snapshot that cannot be written fails the
/// call with kind `snapshot_failed` and nothing is reverted; `skip_snapshot` reverts anyway.
pub async fn svn_revert(
    ctx: &Ctx,
    path: String,
    files: Vec<String>,
    skip_snapshot: bool,
) -> Result<SnapshotRef, CommandError> {
    validate_wc_path(&path)?;
    let snapshot_id = snapshot::protect::revert(&snapshot_env(ctx), &path, &files, skip_snapshot).await?;
    Ok(SnapshotRef { snapshot_id })
}

pub async fn svn_add(path: String, files: Vec<String>) -> Result<(), CommandError> {
    validate_wc_path(&path)?;
    Ok(operations::add(&path, &files).await?)
}

pub async fn svn_cleanup(path: String) -> Result<(), CommandError> {
    validate_wc_path(&path)?;
    Ok(operations::cleanup(&path).await?)
}

/// Moves untracked files to the system trash; refuses anything svn tracks.
pub async fn svn_delete_unversioned(
    ctx: &Ctx,
    path: String,
    files: Vec<String>,
    skip_snapshot: bool,
) -> Result<SnapshotRef, CommandError> {
    validate_wc_path(&path)?;
    let snapshot_id = snapshot::protect::delete_unversioned(&snapshot_env(ctx), &path, &files, skip_snapshot).await?;
    Ok(SnapshotRef { snapshot_id })
}

/// What svn left for a conflicted item: kind, revisions, and the blocks / properties /
/// tree conflict to show.
pub async fn svn_conflict_detail(path: String, file: String) -> Result<ConflictDetail, CommandError> {
    validate_wc_path(&path)?;
    Ok(conflict::conflict_detail(&path, &file).await?)
}

/// Resolve every block of a text conflict with `choices`, write the file, then
/// `svn resolve --accept working`. `fingerprint` comes from `svn_conflict_detail`.
pub async fn svn_resolve_blocks(
    ctx: &Ctx,
    path: String,
    file: String,
    fingerprint: String,
    choices: Vec<ResolveChoice>,
    skip_snapshot: bool,
) -> Result<SnapshotRef, CommandError> {
    validate_wc_path(&path)?;
    let snapshot_id =
        snapshot::protect::resolve_blocks(&snapshot_env(ctx), &path, &file, &fingerprint, &choices, skip_snapshot)
            .await?;
    Ok(SnapshotRef { snapshot_id })
}

/// `svn resolve --accept <accept>` for text and property conflicts. `theirs-full` and
/// `base` first move a copy of the local version to the system trash.
pub async fn svn_resolve(
    ctx: &Ctx,
    path: String,
    files: Vec<String>,
    accept: String,
    skip_snapshot: bool,
) -> Result<WithSnapshot<ResolveResult>, CommandError> {
    validate_wc_path(&path)?;
    Ok(with_snapshot(snapshot::protect::resolve(&snapshot_env(ctx), &path, &files, &accept, skip_snapshot).await?))
}

/// Set a property to `value` (multi-line kept) and mark its conflict resolved.
pub async fn svn_resolve_prop(path: String, target: String, name: String, value: String) -> Result<(), CommandError> {
    validate_wc_path(&path)?;
    Ok(conflict::resolve_prop(&path, &target, &name, &value).await?)
}

/// `choice` is `keep` or `accept_delete`; accepting the delete first moves a copy
/// of the local item to the system trash.
pub async fn svn_resolve_tree(
    ctx: &Ctx,
    path: String,
    file: String,
    choice: String,
    skip_snapshot: bool,
) -> Result<WithSnapshot<TreeResolveResult>, CommandError> {
    validate_wc_path(&path)?;
    Ok(with_snapshot(
        snapshot::protect::resolve_tree(&snapshot_env(ctx), &path, &file, &choice, skip_snapshot).await?,
    ))
}

#[derive(Serialize, Clone)]
pub(crate) struct SvnProgress {
    pub(crate) op: &'static str,
    pub(crate) line: String,
    pub(crate) files_done: u32,
    /// Commit only: "prepare" / "transmit" / "finalize".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) phase: Option<&'static str>,
    /// Commit only: how many steps the current phase has.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) files_total: Option<u32>,
}

/// Sends the `svn-transfer` plan of an update (when one can be had in time) and returns the
/// sink and tracker for its progress events.
async fn start_update_transfer(
    ctx: &Ctx,
    path: &str,
    revision: Option<u64>,
    session: &crate::svn::net::NetSession,
) -> (transfer::Sink, transfer::UpdateTransfer) {
    let plan = transfer::update_plan(path, revision, session).await;
    if let Some(plan) = &plan {
        ctx.emit(transfer::EVENT, transfer::update_plan_event(plan));
    }
    (transfer::Sink::new(ctx), transfer::UpdateTransfer::new("update", plan))
}

/// Ends the transfer events: the `done` event on success, otherwise just what was held back.
fn finish_transfer(sink: transfer::Sink, tracker: &transfer::UpdateTransfer, done: Option<(u64, &[String])>) {
    sink.finish(done.map(|(revision, conflicts)| tracker.done(revision, conflicts)));
}

/// Streams each output line as an `svn-progress` event
/// `{ op: "update", line, files_done }`; `svn_cancel("update")` stops it.
///
/// Every file with local changes is stored as a snapshot first (kind `update`), so the update can
/// be undone with `snapshot_undo_update`; a snapshot that cannot be written fails the call with
/// kind `snapshot_failed` and nothing is updated, `skip_snapshot` updates anyway.
pub async fn svn_update(
    ctx: &Ctx,
    path: String,
    credentials: Option<Credentials>,
    skip_snapshot: bool,
    revision: Option<u64>,
) -> Result<WithSnapshot<UpdateOutcome>, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    let cancel = register_cancel("update");
    let (sink, mut tracker) = start_update_transfer(ctx, &path, revision, &call.session).await;
    let mut files_done = 0u32;
    let result = snapshot::protect::update(
        &snapshot_env(ctx),
        &path,
        revision,
        &call.session,
        Some(&cancel),
        |line| {
            if operations::is_status_line(line) {
                files_done += 1;
            }
            if let Some(event) = tracker.on_line(line) {
                sink.send(event);
            }
            let _ = ctx.emit(
                "svn-progress",
                SvnProgress { op: "update", line: line.to_string(), files_done, phase: None, files_total: None },
            );
        },
        skip_snapshot,
    )
    .await;
    let result = call.finish(result).await;
    finish_transfer(sink, &tracker, result.as_ref().ok().map(|(r, _)| (r.revision, r.conflicts.as_slice())));
    let (result, snapshot_id) = result?;
    // An update to an older revision is remembered as "stay at rN"; any update to the latest
    // (no revision, or one that is the newest) forgets it.
    let pinned_revision = match revision {
        Some(n) => {
            let newest = operations::head_revision(&path, &call.session).await.unwrap_or(u64::MAX);
            if n < newest && pins::set(&ctx.config_dir, &path, result.revision).is_ok() {
                Some(result.revision)
            } else {
                pins::clear(&ctx.config_dir, &path);
                None
            }
        }
        None => {
            pins::clear(&ctx.config_dir, &path);
            None
        }
    };
    Ok(WithSnapshot { value: UpdateOutcome { result, pinned_revision }, snapshot_id })
}

/// What `svn_update` returns: the update result and the revision the working copy is told to
/// stay at (None: no such note).
#[derive(Serialize)]
pub struct UpdateOutcome {
    #[serde(flatten)]
    pub result: UpdateResult,
    pub pinned_revision: Option<u64>,
}

pub async fn svn_incoming_count(
    ctx: &Ctx,
    path: String,
    credentials: Option<Credentials>,
) -> Result<IncomingCount, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    let count = call.finish(operations::incoming_count(&path, &call.session).await).await?;
    // The working copy is at the newest revision: a "stay at rN" note has no meaning any more.
    if count.base >= count.head {
        pins::clear(&ctx.config_dir, &path);
    }
    Ok(count)
}

pub async fn svn_commit(
    ctx: &Ctx,
    path: String,
    files: Vec<String>,
    message: String,
    changelist: Option<String>,
    credentials: Option<Credentials>,
) -> Result<CommitResult, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    let group = changelist.map(|c| c.trim().to_string()).filter(|c| !c.is_empty());
    let plan = transfer::commit_plan(&path, &files, group.as_deref()).await;
    if let Some(plan) = &plan {
        ctx.emit(transfer::EVENT, transfer::commit_plan_event(plan));
    }
    let sink = transfer::Sink::new(ctx);
    let cancel = register_cancel("commit");
    let root = std::path::PathBuf::from(&path);
    let mut tracker = transfer::CommitTransfer::new(plan, move |p: &str| root.join(p).is_file());
    let result = call
        .finish(
            operations::commit_cancellable(&path, &files, &message, group.as_deref(), &call.session, Some(&cancel), |p| {
                sink.send(tracker.on_progress(&p));
                ctx.emit(
                    "svn-progress",
                    SvnProgress {
                        op: "commit",
                        line: p.line,
                        files_done: p.done,
                        phase: Some(p.phase),
                        files_total: Some(p.total),
                    },
                );
            })
            .await,
        )
        .await;
    match &result {
        Ok(done) => sink.finish(Some(tracker.done(done.revision))),
        Err(_) => sink.finish(None),
    }
    let result = result?;
    // The commit succeeded; failing to remember the message must not fail it.
    if let Ok(dir) = config_dir(ctx) {
        let _ = store::push_message(&dir, &message, Some(result.revision));
    }
    let mut result = result;
    if let Some(name) = &group {
        result.changelist_remaining = changelist::remaining(&path, name).await.ok();
    }
    Ok(result)
}

/// One page of history, newest first. `before` is the last revision of the
/// previous page.
#[allow(clippy::too_many_arguments)]
pub async fn svn_log(
    ctx: &Ctx,
    path: String,
    limit: u32,
    before: Option<u64>,
    search: Option<String>,
    author: Option<String>,
    since_days: Option<u32>,
    target: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    credentials: Option<Credentials>,
) -> Result<Vec<SvnLogEntry>, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    let query = LogQuery { limit, before, search, author, since_days, target, start_date, end_date };
    call.finish(operations::log(&path, &query, &call.session).await).await
}

/// Server revisions newer than the working copy; empty when up to date.
pub async fn svn_incoming_log(
    ctx: &Ctx,
    path: String,
    target: Option<String>,
    credentials: Option<Credentials>,
) -> Result<Vec<SvnLogEntry>, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    call.finish(operations::incoming_log(&path, target.as_deref(), &call.session).await).await
}

pub async fn svn_revision_files(
    ctx: &Ctx,
    path: String,
    revision: u64,
    base_url: Option<String>,
    credentials: Option<Credentials>,
) -> Result<Vec<RevisionFile>, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    call.finish(operations::revision_files_in(&path, revision, base_url.as_deref(), &call.session).await).await
}

pub async fn svn_blame(
    ctx: &Ctx,
    path: String,
    file: String,
    revision: Option<u64>,
    base_url: Option<String>,
    credentials: Option<Credentials>,
) -> Result<Vec<BlameLine>, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    call.finish(operations::blame_in(&path, base_url.as_deref(), &file, revision, &call.session).await).await
}

/// Checks out `url` into `dest` (absent or empty), streams `svn-progress` events
/// `{ op: "checkout", line, files_done }` and adds the new working copy to the
/// workspace list. `svn_cancel("checkout")` stops it.
pub async fn svn_checkout(
    ctx: &Ctx,
    url: String,
    dest: String,
    revision: Option<u64>,
    credentials: Option<Credentials>,
    depth: Option<String>,
) -> Result<CheckoutResult, CommandError> {
    // Fail on a non-empty destination before any network work.
    operations::check_checkout_dest(&dest)?;
    let dir = config_dir_opt(ctx);
    let call = NetCall::for_url(dir.as_deref(), &url, credentials.as_ref()).await;
    let cancel = register_cancel("checkout");
    let sink = transfer::Sink::new(ctx);
    let mut tracker = transfer::UpdateTransfer::new("checkout", None);
    let result = operations::checkout_with_depth(&url, &dest, revision, depth.as_deref(), &call.session, Some(&cancel), |line, files_done| {
        if let Some(event) = tracker.on_line(line) {
            sink.send(event);
        }
        let _ = ctx.emit(
            "svn-progress",
            SvnProgress { op: "checkout", line: line.to_string(), files_done, phase: None, files_total: None },
        );
    })
    .await;
    let result = call.finish(result).await;
    finish_transfer(sink, &tracker, result.as_ref().ok().map(|r| (r.revision, &[][..])));
    let result = result?;
    if let Some(dir) = dir {
        // The checkout succeeded; failing to remember it must not fail it.
        let _ = store::add_workspace(&dir, &dest).await;
    }
    Ok(result)
}

/// Stops the running `"checkout"`, `"commit"`, `"update"`, `"precommit"`, `"restore"`, `"undo_update"`, `"stash"`,
/// `"switch"`, `"undo_switch"`, `"merge"`, `"revert_commits"`, `"restore_rev"`, `"set_depth"`, `"import"` or `"export"`.
/// Returns whether one was running.
pub fn svn_cancel(op: String) -> Result<bool, CommandError> {
    if !matches!(
        op.as_str(),
        "checkout"
            | "commit"
            | "update"
            | "precommit"
            | "restore"
            | "undo_update"
            | "stash"
            | "switch"
            | "undo_switch"
            | "merge"
            | "revert_commits"
            | "restore_rev"
            | "set_depth"
            | "import"
            | "export"
            | "history_cache"
            | "history_search"
    ) {
        return Err(tr!("未知的操作：{op}", op).into());
    }
    Ok(cancel_op(&op) > 0)
}

/// Trust the certificate `fingerprint` of `host` (the `cert.host` of a
/// `cert_untrusted` error): for this run only, or for good (`trusted_certs.json`).
/// A changed fingerprint is not trusted.
pub fn svn_trust_cert(
    ctx: &Ctx,
    host: String,
    fingerprint: String,
    permanent: bool,
) -> Result<(), CommandError> {
    Ok(net::trust_cert(config_dir_opt(ctx).as_deref(), &host, &fingerprint, permanent)?)
}

// ---- snapshots (time machine) --------------------------------------------------

pub fn snapshot_list(ctx: &Ctx, path: String) -> Result<Vec<SnapshotSummary>, CommandError> {
    validate_wc_path(&path)?;
    Ok(snapshot::query::list(&snapshot_env(ctx), &path))
}

pub async fn snapshot_detail(ctx: &Ctx, path: String, id: String) -> Result<SnapshotDetail, CommandError> {
    validate_wc_path(&path)?;
    Ok(snapshot::query::detail(&snapshot_env(ctx), &path, &id).await?)
}

/// `mode`: `then` (the snapshot against the base revision of that time) or `current` (the current
/// file against the snapshot). Same structure as `svn_diff`.
pub async fn snapshot_preview(
    ctx: &Ctx,
    path: String,
    id: String,
    file: String,
    mode: String,
) -> Result<DiffFile, CommandError> {
    validate_wc_path(&path)?;
    Ok(snapshot::query::preview(&snapshot_env(ctx), &path, &id, &file, &mode).await?)
}

/// `choices[file]` is `keep` (default) or `overwrite` for files changed after the operation;
/// overwriting saves the current content as a new snapshot first. `svn_cancel("restore")` stops it.
pub async fn snapshot_restore(
    ctx: &Ctx,
    path: String,
    id: String,
    files: Vec<String>,
    choices: std::collections::HashMap<String, String>,
) -> Result<RestoreResult, CommandError> {
    validate_wc_path(&path)?;
    let cancel = register_cancel("restore");
    Ok(snapshot::restore::restore(&snapshot_env(ctx), &path, &id, &files, &choices, Some(&cancel)).await?)
}

/// Undo the newest update of the working copy. Fails with kind `has_conflicts` while conflicts
/// are open. Streams `svn-progress` events with `op: "undo_update"`;
/// `svn_cancel("undo_update")` stops it.
pub async fn snapshot_undo_update(
    ctx: &Ctx,
    path: String,
    id: String,
    credentials: Option<Credentials>,
) -> Result<UndoResult, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    let cancel = register_cancel("undo_update");
    let mut files_done = 0u32;
    let result = snapshot::restore::undo_update(&snapshot_env(ctx), &path, &id, &call.session, Some(&cancel), |line| {
        if operations::is_status_line(line) {
            files_done += 1;
        }
        let _ = ctx.emit(
            "svn-progress",
            SvnProgress { op: "undo_update", line: line.to_string(), files_done, phase: None, files_total: None },
        );
    })
    .await;
    let result = call.finish(result).await;
    if result.is_ok() {
        pins::clear(&ctx.config_dir, &path);
    }
    result
}

pub fn snapshot_delete(ctx: &Ctx, path: String, id: String) -> Result<(), CommandError> {
    validate_wc_path(&path)?;
    Ok(snapshot::delete_snapshot(&ctx.config_dir, &path, &id)?)
}

pub fn snapshot_clear_all(ctx: &Ctx) -> Result<ClearReport, CommandError> {
    Ok(snapshot::clear_all(&ctx.config_dir)?)
}

pub fn snapshot_usage(ctx: &Ctx) -> Result<Usage, CommandError> {
    Ok(snapshot::usage(&ctx.config_dir))
}

// ---- stash --------------------------------------------------------------------

/// Store the changes of `files` in a stash and bring those files back to their base state.
/// Untracked files only with `include_untracked`. An empty `name` becomes `贮藏 MM-DD HH:mm`.
/// Nothing stashable fails with kind `other`; a stash that cannot be written fails with kind
/// `snapshot_failed` and the working copy is unchanged. `svn_cancel("stash")` stops it.
pub async fn stash_save(
    ctx: &Ctx,
    path: String,
    name: String,
    files: Vec<String>,
    include_untracked: bool,
) -> Result<SaveResult, CommandError> {
    validate_wc_path(&path)?;
    let cancel = register_cancel("stash");
    Ok(stash::save(&snapshot_env(ctx), &path, &name, &files, include_untracked, Some(&cancel)).await?)
}

pub fn stash_list(ctx: &Ctx, path: String) -> Result<Vec<StashSummary>, CommandError> {
    validate_wc_path(&path)?;
    Ok(stash::list(&snapshot_env(ctx), &path))
}

/// Each file carries `collides` and `collide_reason` (`changed_now` or `base_changed`).
pub async fn stash_detail(ctx: &Ctx, path: String, id: String) -> Result<StashDetail, CommandError> {
    validate_wc_path(&path)?;
    Ok(stash::detail(&snapshot_env(ctx), &path, &id).await?)
}

/// `mode`: `then` (default) or `current`. Same structure as `svn_diff`.
pub async fn stash_preview(
    ctx: &Ctx,
    path: String,
    id: String,
    file: String,
    mode: Option<String>,
) -> Result<DiffFile, CommandError> {
    validate_wc_path(&path)?;
    Ok(stash::preview(&snapshot_env(ctx), &path, &id, &file, mode.as_deref().unwrap_or("then")).await?)
}

/// `choices[file]` is `keep` (default) or `overwrite` for files that collide. `files` empty
/// means all. `svn_cancel("stash")` stops it.
pub async fn stash_apply(
    ctx: &Ctx,
    path: String,
    id: String,
    files: Vec<String>,
    choices: std::collections::HashMap<String, String>,
    drop: bool,
) -> Result<ApplyResult, CommandError> {
    validate_wc_path(&path)?;
    let cancel = register_cancel("stash");
    Ok(stash::apply(&snapshot_env(ctx), &path, &id, &files, &choices, drop, Some(&cancel)).await?)
}

pub fn stash_delete(ctx: &Ctx, path: String, id: String) -> Result<(), CommandError> {
    validate_wc_path(&path)?;
    Ok(stash::delete(&snapshot_env(ctx), &path, &id)?)
}

// ---- change groups (changelists) -------------------------------------------------

pub async fn changelist_list(ctx: &Ctx, path: String) -> Result<Vec<ChangelistInfo>, CommandError> {
    validate_wc_path(&path)?;
    Ok(changelist::list(&ctx.config_dir, &path).await?)
}

/// An empty group, kept in OpenSvn only. Fails with kind `duplicate_name` when it exists.
pub async fn changelist_create(ctx: &Ctx, path: String, name: String) -> Result<String, CommandError> {
    validate_wc_path(&path)?;
    Ok(changelist::create(&ctx.config_dir, &path, &name).await?)
}

pub async fn changelist_add(
    ctx: &Ctx,
    path: String,
    name: String,
    files: Vec<String>,
) -> Result<AddResult, CommandError> {
    validate_wc_path(&path)?;
    Ok(changelist::add(&ctx.config_dir, &path, &name, &files).await?)
}

pub async fn changelist_remove(ctx: &Ctx, path: String, files: Vec<String>) -> Result<RemoveResult, CommandError> {
    validate_wc_path(&path)?;
    Ok(changelist::remove(&ctx.config_dir, &path, &files).await?)
}

pub async fn changelist_rename(
    ctx: &Ctx,
    path: String,
    old: String,
    new: String,
) -> Result<RenameResult, CommandError> {
    validate_wc_path(&path)?;
    Ok(changelist::rename(&ctx.config_dir, &path, &old, &new).await?)
}

pub async fn changelist_delete(ctx: &Ctx, path: String, name: String) -> Result<DeleteResult, CommandError> {
    validate_wc_path(&path)?;
    Ok(changelist::delete(&ctx.config_dir, &path, &name).await?)
}

pub fn svn_message_history(ctx: &Ctx) -> Result<Vec<store::MessageEntry>, CommandError> {
    Ok(store::message_history(&config_dir(ctx)?))
}

pub async fn workspace_list(ctx: &Ctx) -> Result<Vec<WorkspaceEntry>, CommandError> {
    Ok(store::list_workspaces(&config_dir(ctx)?).await)
}

pub async fn workspace_add(ctx: &Ctx, path: String) -> Result<WorkspaceEntry, CommandError> {
    let dir = config_dir(ctx)?;
    let workspace = store::add_workspace(&dir, &path).await?;
    Ok(store::describe(workspace).await)
}

pub fn workspace_remove(ctx: &Ctx, path: String) -> Result<(), CommandError> {
    ctx.watch.stop(&path);
    status_cache::remove(&ctx.config_dir, &path);
    Ok(store::remove_workspace(&config_dir(ctx)?, &path)?)
}

/// Move a listed working copy to the system trash, then take it off the list. Refuses anything
/// that is not listed, and a working copy with another listed one inside it. Never deletes.
pub async fn workspace_trash(ctx: &Ctx, path: String) -> Result<(), CommandError> {
    trash_workspace_with(ctx, path, |p| trash::delete(p).map_err(|e| e.to_string())).await
}

/// The real path in the form paths are compared in (the usual file systems of macOS and Windows
/// ignore case; treating two spellings as one only ever refuses more).
fn comparable(path: &str) -> PathBuf {
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
    if cfg!(any(target_os = "macos", windows)) {
        PathBuf::from(real.to_string_lossy().to_lowercase())
    } else {
        real
    }
}

pub(crate) async fn trash_workspace_with(
    ctx: &Ctx,
    path: String,
    trash: impl FnOnce(&std::path::Path) -> Result<(), String> + Send + 'static,
) -> Result<(), CommandError> {
    let dir = config_dir(ctx)?;
    let list = store::workspaces(&dir);
    if !list.iter().any(|w| w.path == path) {
        return Err(tr!("这个文件夹不在工作副本列表里，没有移动任何东西：{path}", path).into());
    }
    validate_wc_path(&path)?;
    let folder = PathBuf::from(&path);
    if std::fs::symlink_metadata(&folder).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(tr!("这个路径是一个链接，没有移动任何东西：{path}", path).into());
    }
    let target = comparable(&path);
    let home = comparable(&crate::server::config::home_dir().to_string_lossy());
    if home.starts_with(&target) || comparable(&ctx.config_dir.to_string_lossy()).starts_with(&target) {
        return Err(tr!("这个文件夹里有你的个人目录或 OpenSvn 的数据，不能整个移走：{path}", path).into());
    }
    // A listed folder that has become something else since is left alone.
    if !folder.ancestors().any(|a| a.join(".svn").is_dir()) {
        return Err(tr!("这个文件夹已经不是工作副本，没有移动它：{path}", path).into());
    }
    if let Some(inner) = list.iter().find(|w| w.path != path && comparable(&w.path).starts_with(&target)) {
        return Err(tr!("里面还有列表中的另一个工作副本：{inner}。请先处理它。", inner = inner.path).into());
    }
    if crate::watch::is_writing(&path) {
        return Err(tr!("这个工作副本上有操作正在进行，等它结束再试。").into());
    }
    let watching = ctx.watch.is_watching(&path);
    ctx.watch.stop(&path);
    let moved = tokio::task::spawn_blocking(move || trash(&folder)).await.unwrap_or_else(|e| Err(e.to_string()));
    if let Err(e) = moved {
        if watching {
            let _ = ctx.watch.start(ctx, &path);
        }
        return Err(tr!("没有移走：{e}", e).into());
    }
    status_cache::remove(&ctx.config_dir, &path);
    Ok(store::remove_workspace(&dir, &path)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A config directory listing `names` (folders with `.svn`, under one temp directory).
    fn listed(names: &[&str]) -> (tempfile::TempDir, Ctx, Vec<String>) {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("config");
        std::fs::create_dir_all(&config).unwrap();
        let paths: Vec<String> = names
            .iter()
            .map(|n| {
                let p = tmp.path().join(n);
                std::fs::create_dir_all(p.join(".svn")).unwrap();
                p.to_string_lossy().into_owned()
            })
            .collect();
        let entries: Vec<_> = paths.iter().map(|p| serde_json::json!({ "path": p, "name": "w", "added_at": 1 })).collect();
        std::fs::write(config.join(store::WORKSPACES_FILE), serde_json::to_string(&entries).unwrap()).unwrap();
        let (ctx, _rx) = Ctx::for_test(config);
        (tmp, ctx, paths)
    }

    fn never(_: &std::path::Path) -> Result<(), String> {
        panic!("must not be moved")
    }

    #[tokio::test]
    async fn trash_takes_only_a_listed_working_copy_and_a_failure_keeps_the_list() {
        let (tmp, ctx, paths) = listed(&["one", "two"]);
        let other = tmp.path().join("unlisted");
        std::fs::create_dir_all(other.join(".svn")).unwrap();
        assert!(trash_workspace_with(&ctx, other.to_string_lossy().into_owned(), never).await.is_err());
        assert!(other.is_dir());

        let err = trash_workspace_with(&ctx, paths[0].clone(), |_| Err("no permission".into())).await.unwrap_err();
        assert!(err.message.contains("no permission"), "{err}");
        assert_eq!(store::workspaces(&ctx.config_dir).len(), 2);
        assert!(std::path::Path::new(&paths[0]).is_dir());

        let away = tmp.path().join("bin");
        let to = away.clone();
        trash_workspace_with(&ctx, paths[0].clone(), move |p| std::fs::rename(p, to).map_err(|e| e.to_string())).await.unwrap();
        assert!(away.is_dir());
        let left: Vec<String> = store::workspaces(&ctx.config_dir).into_iter().map(|w| w.path).collect();
        assert_eq!(left, vec![paths[1].clone()]);
    }

    #[tokio::test]
    async fn trash_refuses_a_working_copy_that_holds_another_listed_one() {
        let (_tmp, ctx, paths) = listed(&["outer", "outer/vendor/inner", "outer-2"]);
        let err = trash_workspace_with(&ctx, paths[0].clone(), never).await.unwrap_err();
        assert!(err.message.contains(&paths[1]), "{err}");
        assert_eq!(store::workspaces(&ctx.config_dir).len(), 3);
    }

    #[test]
    fn windows_build_is_read_from_ver_output() {
        assert_eq!(parse_windows_build("\r\nMicrosoft Windows [Version 10.0.22631.4037]\r\n"), Some(22631));
        assert_eq!(parse_windows_build("Microsoft Windows [Version 10.0.19045.3803]"), Some(19045));
        assert_eq!(parse_windows_build("something else"), None);
    }

    #[test]
    fn vibrancy_follows_platform_and_windows_build() {
        assert!(has_vibrancy("macos", None));
        assert!(has_vibrancy("windows", Some(22000)));
        assert!(has_vibrancy("windows", Some(26100)));
        assert!(!has_vibrancy("windows", Some(19045)));
        assert!(!has_vibrancy("windows", None));
        assert!(!has_vibrancy("linux", None));
        assert_eq!(platform_name("freebsd"), "linux");
    }
}

// ---- branches, tags, switch, merge ----------------------------------------------------

async fn failed_error(call: &NetCall, failed: Failed) -> CommandError {
    net::to_command_error(failed.error, call.url.as_deref()).await.with_snapshot(failed.snapshot_id)
}

/// Where the working copy sits in the repository: project root, trunk / branch / tag / other.
pub async fn repo_layout(path: String) -> Result<RepoLayout, CommandError> {
    validate_wc_path(&path)?;
    Ok(branches::repo_layout(&path).await?)
}

/// trunk, branches/* and tags/* of the working copy's project, with each one's last change.
/// Kept until a call with `refresh: true`.
pub async fn repo_branches(
    ctx: &Ctx,
    path: String,
    refresh: bool,
    credentials: Option<Credentials>,
) -> Result<RepoBranches, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    call.finish(branches::branches(&path, refresh, &call.session).await).await
}

/// One level of a repository URL (the repository browser).
pub async fn repo_list(
    ctx: &Ctx,
    url: String,
    revision: Option<u64>,
    credentials: Option<Credentials>,
) -> Result<Vec<ListEntry>, CommandError> {
    if url.trim().is_empty() {
        return Err(tr!("地址不能为空").into());
    }
    let call = NetCall::for_url(config_dir_opt(ctx).as_deref(), &url, credentials.as_ref()).await;
    call.finish(branches::list_at(&url, revision, &call.session).await).await
}

/// Does `url` exist at `revision` on the server (checked before switching or copying "at a revision")?
pub async fn repo_rev_exists(ctx: &Ctx, url: String, revision: u64, credentials: Option<Credentials>) -> Result<bool, CommandError> {
    if url.trim().is_empty() {
        return Err(tr!("地址不能为空").into());
    }
    let call = NetCall::for_url(config_dir_opt(ctx).as_deref(), &url, credentials.as_ref()).await;
    call.finish(branches::rev_exists(&url, revision, &call.session).await).await
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchCreateParams {
    pub path: String,
    /// `branch` or `tag`.
    pub kind: String,
    pub from_url: String,
    /// `"HEAD"` or a revision number.
    pub from_rev: serde_json::Value,
    pub to_url: String,
    /// The name to check (may contain `/`); the last segment of `to_url` when absent.
    #[serde(default)]
    pub name: Option<String>,
    pub message: String,
    /// Create missing parent directories too (`svn copy --parents`).
    #[serde(default)]
    pub parents: Option<bool>,
    #[serde(default)]
    pub switch_after: Option<bool>,
    #[serde(default)]
    pub credentials: Option<Credentials>,
}

#[derive(Serialize)]
pub struct BranchCreated {
    pub revision: u64,
    pub url: String,
    /// The switch after creating (branches only, when asked for).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub switched: Option<WithSnapshot<branches::SwitchResult>>,
    /// The copy worked but the switch after it did not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub switch_error: Option<CommandError>,
}

/// `svn copy` on the server. Errors: `invalid_name`, `duplicate_name`, `not_found` (the parent
/// directory or the source is missing; pass `parents: true` to create parents), plus the usual
/// network / authorization ones. With `switch_after` the working copy is switched to the new
/// branch (not for tags; refused while conflicts are open, before anything is created).
pub async fn branch_create(ctx: &Ctx, p: BranchCreateParams) -> Result<BranchCreated, CommandError> {
    validate_wc_path(&p.path)?;
    let switch_after = p.switch_after.unwrap_or(false);
    match p.kind.as_str() {
        "branch" => {}
        "tag" if switch_after => return Err(tr!("标签不能在创建后切换").into()),
        "tag" => {}
        other => return Err(tr!("未知的类型：{other}", other).into()),
    }
    if switch_after {
        let conflicts = branches::conflict_count(&operations::status(&p.path).await?);
        if conflicts > 0 {
            return Err(SvnError::HasConflicts(tr!("工作副本里有 {conflicts} 个冲突还没解决，解决后才能切换", conflicts)).into());
        }
    }
    let rev = match &p.from_rev {
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(text) => text.clone(),
        _ => "HEAD".to_string(),
    };
    let call = NetCall::for_url(config_dir_opt(ctx).as_deref(), &p.from_url, p.credentials.as_ref()).await;
    let created = call
        .finish(
            branches::create(
                &call.session,
                p.name.as_deref(),
                &p.from_url,
                &rev,
                &p.to_url,
                &p.message,
                p.parents.unwrap_or(false),
            )
            .await,
        )
        .await?;
    let (mut switched, mut switch_error) = (None, None);
    if switch_after {
        match svn_switch(ctx, p.path.clone(), created.url.clone(), None, false, p.credentials).await {
            Ok(done) => switched = Some(done),
            Err(e) => switch_error = Some(e),
        }
    }
    Ok(BranchCreated { revision: created.revision, url: created.url, switched, switch_error })
}

/// `svn switch`. Local changes are stored first (snapshot kind `switch`, id in `snapshot_id`);
/// open conflicts fail with `has_conflicts`; `svn_cancel("switch")` stops it. Streams
/// `svn-progress` events with `op: "switch"`. A switch that stopped half way fails with the
/// snapshot id in the error's `snapshot_id`.
pub async fn svn_switch(
    ctx: &Ctx,
    path: String,
    url: String,
    rev: Option<u64>,
    skip_snapshot: bool,
    credentials: Option<Credentials>,
) -> Result<WithSnapshot<branches::SwitchResult>, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    let cancel = register_cancel("switch");
    let mut files_done = 0u32;
    let result = branch_ops::switch(
        &snapshot_env(ctx),
        &path,
        &url,
        rev,
        &call.session,
        Some(&cancel),
        |line| {
            if operations::is_status_line(line) {
                files_done += 1;
            }
            let _ = ctx.emit(
                "svn-progress",
                SvnProgress { op: "switch", line: line.to_string(), files_done, phase: None, files_total: None },
            );
        },
        skip_snapshot,
    )
    .await;
    match result {
        Ok(done) => Ok(with_snapshot(done)),
        Err(failed) => Err(failed_error(&call, failed).await),
    }
}

/// Switch back to the original URL and revision and write the local changes of that time back.
/// `choices[file]` is `keep` (default) or `overwrite` for files changed after the switch.
/// `svn_cancel("undo_switch")` stops it.
pub async fn switch_undo(
    ctx: &Ctx,
    path: String,
    snapshot_id: String,
    choices: std::collections::HashMap<String, String>,
    credentials: Option<Credentials>,
) -> Result<SwitchUndoResult, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    let cancel = register_cancel("undo_switch");
    let mut files_done = 0u32;
    let result = branch_ops::switch_undo(&snapshot_env(ctx), &path, &snapshot_id, &choices, &call.session, Some(&cancel), |line| {
        if operations::is_status_line(line) {
            files_done += 1;
        }
        let _ = ctx.emit(
            "svn-progress",
            SvnProgress { op: "undo_switch", line: line.to_string(), files_done, phase: None, files_total: None },
        );
    })
    .await;
    match result {
        Ok(done) => Ok(done),
        Err(failed) => Err(failed_error(&call, failed).await),
    }
}

/// The revisions of `source_url` not merged into the working copy yet, oldest first.
pub async fn merge_eligible(
    ctx: &Ctx,
    path: String,
    source_url: String,
    credentials: Option<Credentials>,
) -> Result<Vec<SvnLogEntry>, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    call.finish(branches::merge_eligible(&path, &source_url, &call.session).await).await
}

/// Local changes, conflicts and mixed revisions: what stands in the way of a merge.
pub async fn merge_precheck(path: String) -> Result<MergePrecheck, CommandError> {
    validate_wc_path(&path)?;
    Ok(branches::merge_precheck(&path).await?)
}

#[derive(Serialize)]
pub struct MergePreview {
    pub files: Vec<MergeFile>,
    pub skipped: Vec<String>,
}

/// `svn merge --dry-run`: what a merge would change. The working copy is not touched.
pub async fn merge_preview(
    ctx: &Ctx,
    path: String,
    source_url: String,
    revs: Vec<u64>,
    credentials: Option<Credentials>,
) -> Result<MergePreview, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    let parsed = call.finish(branches::merge_preview(&path, &source_url, &revs, &call.session).await).await?;
    Ok(MergePreview { files: parsed.files, skipped: parsed.skipped })
}

#[derive(Serialize)]
pub struct MergeResult {
    pub changed: u32,
    pub conflicts: Vec<String>,
    /// `svn:mergeinfo` changed (svn records which revisions were merged).
    pub mergeinfo_changed: bool,
    pub snapshot_id: Option<String>,
    /// The commit message to offer: `合并 branches/x 的 r…`, then one line per revision.
    pub suggested_message: String,
}

/// `svn merge` of all eligible revisions, or of `revs` (`-c`). Fails with `not_clean` (local
/// changes) or `mixed_revisions` first. A snapshot (kind `merge`) is always stored. Streams
/// `svn-progress` events with `op: "merge"`; `svn_cancel("merge")` stops it and the call fails
/// with kind `cancelled`, the merge left in the working copy and the snapshot id in the error's
/// `snapshot_id` (undo it with `merge_undo`).
pub async fn svn_merge(
    ctx: &Ctx,
    path: String,
    source_url: String,
    revs: Vec<u64>,
    credentials: Option<Credentials>,
) -> Result<MergeResult, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    let cancel = register_cancel("merge");
    let mut files_done = 0u32;
    let result = branch_ops::merge(&snapshot_env(ctx), &path, &source_url, &revs, &call.session, Some(&cancel), |line| {
        if operations::is_status_line(line) {
            files_done += 1;
        }
        let _ = ctx.emit(
            "svn-progress",
            SvnProgress { op: "merge", line: line.to_string(), files_done, phase: None, files_total: None },
        );
    })
    .await;
    match result {
        Ok(done) => Ok(MergeResult {
            changed: done.parsed.files.len() as u32,
            conflicts: done.parsed.files.iter().filter(|f| f.conflict).map(|f| f.path.clone()).collect(),
            mergeinfo_changed: done.parsed.files.iter().any(|f| f.mergeinfo),
            snapshot_id: done.snapshot_id,
            suggested_message: done.suggested_message,
        }),
        Err(failed) => Err(failed_error(&call, failed).await),
    }
}

/// `svn revert -R .` and delete the files the merge added. What is in the working copy is stored
/// as a snapshot first.
pub async fn merge_undo(ctx: &Ctx, path: String, snapshot_id: String) -> Result<MergeUndoResult, CommandError> {
    validate_wc_path(&path)?;
    Ok(branch_ops::merge_undo(&snapshot_env(ctx), &path, &snapshot_id).await?)
}


// ---- after commit: revert commits, restore to a revision, compare, relocate ------------

/// What stands in the way of reverting `revisions`: local changes, conflicts, mixed revisions,
/// revisions newer than the working copy, commits that only created a branch or tag. Also the
/// details of each commit (author, message, file count). `can_revert` says whether it may run.
pub async fn svn_revert_commits_precheck(
    ctx: &Ctx,
    path: String,
    revisions: Vec<u64>,
    credentials: Option<Credentials>,
) -> Result<RevertPrecheck, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    call.finish(rev_ops::revert_precheck(&path, &revisions, &call.session).await).await
}

#[derive(Serialize)]
pub struct RevertPreview {
    pub files: Vec<MergeFile>,
    pub skipped: Vec<String>,
}

/// `svn merge --dry-run -c -rN,... <current URL> .` (newest first): what reverting would change
/// and what would conflict. The working copy is not touched.
pub async fn svn_revert_commits_preview(
    ctx: &Ctx,
    path: String,
    revisions: Vec<u64>,
    credentials: Option<Credentials>,
) -> Result<RevertPreview, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    let parsed = call.finish(rev_ops::revert_preview(&path, &revisions, &call.session).await).await?;
    Ok(RevertPreview { files: parsed.files, skipped: parsed.skipped })
}

#[derive(Serialize)]
pub struct RevertResult {
    pub changed: u32,
    pub conflicts: Vec<String>,
    pub files: Vec<MergeFile>,
    /// `svn:mergeinfo` changed (svn records which revisions were reverted).
    pub mergeinfo_changed: bool,
    /// The snapshot (kind `revert_commit`); `merge_undo` goes back to before the revert.
    pub snapshot_id: Option<String>,
    /// `撤销 r4821：<说明首行>`; several commits: `撤销 r4821、r4817`, a blank line, one line each.
    pub suggested_message: String,
}

/// Reverse-merge the commits into the working copy (newest first). Fails with
/// `not_in_working_copy`, `not_clean` or `mixed_revisions` first. A snapshot is always stored.
/// Streams `svn-progress` events with `op: "revert_commits"`; `svn_cancel("revert_commits")` stops
/// it (kind `cancelled`, the snapshot id in the error's `snapshot_id`).
pub async fn svn_revert_commits(
    ctx: &Ctx,
    path: String,
    revisions: Vec<u64>,
    credentials: Option<Credentials>,
) -> Result<RevertResult, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    let cancel = register_cancel("revert_commits");
    let mut files_done = 0u32;
    let result = rev_snapshots::revert_commits(&snapshot_env(ctx), &path, &revisions, &call.session, Some(&cancel), |line| {
        if operations::is_status_line(line) {
            files_done += 1;
        }
        let _ = ctx.emit(
            "svn-progress",
            SvnProgress { op: "revert_commits", line: line.to_string(), files_done, phase: None, files_total: None },
        );
    })
    .await;
    match result {
        Ok(done) => Ok(RevertResult {
            changed: done.parsed.files.iter().filter(|f| !f.mergeinfo || !f.status.is_empty()).count() as u32,
            conflicts: done.parsed.files.iter().filter(|f| f.conflict).map(|f| f.path.clone()).collect(),
            mergeinfo_changed: done.parsed.files.iter().any(|f| f.mergeinfo),
            files: done.parsed.files,
            snapshot_id: done.snapshot_id,
            suggested_message: done.suggested_message,
        }),
        Err(failed) => Err(failed_error(&call, failed).await),
    }
}

/// How `target` stands between revision `revision` and now: `normal`, `renamed` (where it is
/// now), `deleted` (when, by whom) or `absent`. The interface offers its choices from this.
pub async fn svn_restore_options(
    ctx: &Ctx,
    path: String,
    target: String,
    revision: u64,
    credentials: Option<Credentials>,
) -> Result<RestoreOptions, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    call.finish(rev_ops::restore_options(&path, &target, revision, &call.session).await).await
}

#[derive(Serialize)]
pub struct RestoreRevResult {
    /// `file` or `dir`.
    pub node_kind: String,
    /// `overwrite` (svn export over the file), `copy` (added back with history) or `merge` (directory).
    pub action: &'static str,
    /// Where the result is, relative to the working copy.
    pub path: String,
    /// The command that ran.
    pub command: String,
    pub changed: u32,
    pub files: Vec<MergeFile>,
    pub conflicts: Vec<String>,
    /// The snapshot (kind `restore_rev`); `svn_restore_undo` goes back to before the restore.
    pub snapshot_id: Option<String>,
}

/// Restore `target` to its state at `revision`. `mode` only matters for an item renamed since:
/// `current` (default) writes into the file under its new name, `original` adds the old name back
/// with history. A deleted item is added back with history. A directory goes back as a whole
/// (it must be clean and at one revision). A snapshot is always stored. `svn_cancel("restore_rev")`
/// stops it.
pub async fn svn_restore_to_revision(
    ctx: &Ctx,
    path: String,
    target: String,
    revision: u64,
    mode: Option<String>,
    credentials: Option<Credentials>,
) -> Result<RestoreRevResult, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    let cancel = register_cancel("restore_rev");
    let mut files_done = 0u32;
    let result = rev_snapshots::restore_to_revision(
        &snapshot_env(ctx),
        &path,
        &target,
        revision,
        mode.as_deref().unwrap_or(""),
        &call.session,
        Some(&cancel),
        |line| {
            files_done += 1;
            let _ = ctx.emit(
                "svn-progress",
                SvnProgress { op: "restore_rev", line: line.to_string(), files_done, phase: None, files_total: None },
            );
        },
    )
    .await;
    match result {
        Ok(done) => {
            let action = match done.action {
                rev_ops::RestoreAction::Export { .. } => "overwrite",
                rev_ops::RestoreAction::Copy { .. } => "copy",
                rev_ops::RestoreAction::MergeDir { .. } => "merge",
            };
            Ok(RestoreRevResult {
                node_kind: done.options.node_kind.clone(),
                action,
                path: done.action.dest().to_string(),
                command: done.action.command(revision),
                changed: done.run.files.iter().filter(|f| !f.mergeinfo).count() as u32,
                conflicts: done.run.conflicts,
                files: done.run.files,
                snapshot_id: done.snapshot_id,
            })
        }
        Err(failed) => Err(failed_error(&call, failed).await),
    }
}

/// Go back to before a `svn_restore_to_revision`: revert the restored path, delete what it left
/// and write the local content of that time back.
pub async fn svn_restore_undo(ctx: &Ctx, path: String, snapshot_id: String) -> Result<RestoreUndoResult, CommandError> {
    validate_wc_path(&path)?;
    Ok(rev_snapshots::restore_undo(&snapshot_env(ctx), &path, &snapshot_id).await?)
}

/// The files that differ between two revisions (`rev_b` a revision, or `"WORKING"` for the
/// working copy) below `target` (whole working copy when absent).
pub async fn svn_compare(
    ctx: &Ctx,
    path: String,
    target: Option<String>,
    rev_a: u64,
    rev_b: Side,
    credentials: Option<Credentials>,
) -> Result<CompareResult, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    call.finish(rev_ops::compare(&path, target.as_deref(), rev_a, rev_b, &call.session).await).await
}

/// The difference of one file between two revisions (or a revision and the working copy).
pub async fn svn_compare_file(
    ctx: &Ctx,
    path: String,
    target: String,
    rev_a: u64,
    rev_b: Side,
    credentials: Option<Credentials>,
    options: Option<DiffOptions>,
) -> Result<DiffFile, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    let (p, t, session) = (&path, &target, &call.session);
    let run = |ext: Option<String>| async move { rev_ops::compare_file_ext(p, t, rev_a, rev_b, session, ext.as_deref()).await };
    call.finish(diffplus::with_options(options.unwrap_or_default(), run).await).await
}

/// Is `new_url` the same repository (UUID), where would the working copy be, and which other
/// registered working copies of the old server could change with it.
pub async fn svn_relocate_check(
    ctx: &Ctx,
    path: String,
    new_url: String,
    credentials: Option<Credentials>,
) -> Result<RelocateCheck, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_url(config_dir_opt(ctx).as_deref(), &new_url, credentials.as_ref()).await;
    call.finish(relocate::check(&ctx.config_dir, &path, &new_url, &call.session).await).await
}

/// `svn relocate` for the working copy and the chosen `others` (paths from the check). Changes no
/// file, stores no snapshot. Fails with `uuid_mismatch` for another repository.
pub async fn svn_relocate(
    ctx: &Ctx,
    path: String,
    new_url: String,
    others: Vec<String>,
    credentials: Option<Credentials>,
) -> Result<RelocateResult, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_url(config_dir_opt(ctx).as_deref(), &new_url, credentials.as_ref()).await;
    call.finish(relocate::relocate(&ctx.config_dir, &path, &new_url, &others, &call.session).await).await
}


// ---- all files: listing, locks, ignore, rename / move / delete, properties ---------------

/// The direct children of a directory of the working copy (`dir` relative to the root, `""` for
/// the root), with svn's status and what is on disk. Not sorted. `child_changes` of a directory
/// comes from the live status table or the cached full status; null when neither exists.
pub async fn wc_list_dir(ctx: &Ctx, path: String, dir: String, show_ignored: bool) -> Result<Vec<DirItem>, CommandError> {
    validate_wc_path(&path)?;
    let rel = crate::files::clean_rel(&dir)?;
    let counts = ctx.watch.child_counts(&path, &rel).or_else(|| {
        status_cache::load(&ctx.config_dir, &path).map(|cached| dirlist::counts_from_status(&cached.items, &rel))
    });
    Ok(dirlist::list_dir(&path, &rel, show_ignored, counts.as_ref()).await?)
}

/// Info, all properties and the last commit message of one item.
pub async fn wc_item_detail(path: String, target: String) -> Result<ItemDetail, CommandError> {
    validate_wc_path(&path)?;
    Ok(dirlist::item_detail(&path, &target).await?)
}

/// Lock files in the repository. A lock somebody else holds fails with `locked_by_other`
/// (`owner`, `comment`) unless `force` steals it.
pub async fn svn_lock(
    ctx: &Ctx,
    path: String,
    targets: Vec<String>,
    comment: String,
    force: bool,
    credentials: Option<Credentials>,
) -> Result<LockOutcome, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    call.finish(locks::lock(&path, &targets, &comment, force, &call.session).await).await
}

/// Release locks. `force` breaks a lock of someone else and drops a token the server forgot.
pub async fn svn_unlock(
    ctx: &Ctx,
    path: String,
    targets: Vec<String>,
    force: bool,
    credentials: Option<Credentials>,
) -> Result<LockOutcome, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    call.finish(locks::unlock(&path, &targets, force, &call.session).await).await
}

/// Who holds the lock on one item (server and this working copy), and its state.
pub async fn svn_lock_info(
    ctx: &Ctx,
    path: String,
    target: String,
    credentials: Option<Credentials>,
) -> Result<LockInfo, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    call.finish(locks::lock_info(&path, &target, &call.session).await).await
}

/// `mode`: `file`, `pattern` or `dir`. Adds to the parent's svn:ignore; stores a snapshot (kind `ignore`).
pub async fn svn_ignore(ctx: &Ctx, path: String, targets: Vec<String>, mode: String) -> Result<IgnoreResult, CommandError> {
    validate_wc_path(&path)?;
    let mode = ignore::Mode::parse(&mode)?;
    Ok(ignore::ignore(&snapshot_env(ctx), &path, &targets, mode).await?)
}

/// Remove the exact line of `target` from its parent's svn:ignore; `pattern_match` when only a
/// wildcard line covers it.
pub async fn svn_unignore(ctx: &Ctx, path: String, target: String) -> Result<IgnoreResult, CommandError> {
    validate_wc_path(&path)?;
    Ok(ignore::unignore(&snapshot_env(ctx), &path, &target).await?)
}

/// The svn:ignore of each parent directory before and after, nothing written.
pub async fn svn_ignore_preview(path: String, targets: Vec<String>, mode: String) -> Result<Vec<IgnoreChange>, CommandError> {
    validate_wc_path(&path)?;
    let mode = ignore::Mode::parse(&mode)?;
    Ok(ignore::preview(&path, &targets, mode).await?)
}

/// Rename or move one item (`to` is the new path relative to the working copy).
pub async fn svn_move(ctx: &Ctx, path: String, from: String, to: String) -> Result<MoveResult, CommandError> {
    validate_wc_path(&path)?;
    Ok(moves::move_one(&snapshot_env(ctx), &path, &from, &to).await?)
}

/// Move items into a directory.
pub async fn svn_move_many(
    ctx: &Ctx,
    path: String,
    sources: Vec<String>,
    dest_dir: String,
) -> Result<MoveResult, CommandError> {
    validate_wc_path(&path)?;
    Ok(moves::move_many(&snapshot_env(ctx), &path, &sources, &dest_dir).await?)
}

/// Delete items. Local changes or untracked files in the way fail with `needs_force` (the list is
/// in `items`); repeat with `force` after the user agreed. `keep_local` leaves the files on disk.
pub async fn svn_delete(
    ctx: &Ctx,
    path: String,
    targets: Vec<String>,
    keep_local: bool,
    force: bool,
) -> Result<moves::DeleteResult, CommandError> {
    validate_wc_path(&path)?;
    Ok(moves::delete(&snapshot_env(ctx), &path, &targets, keep_local, force).await?)
}

/// Undo a `move` or `delete` snapshot.
pub async fn svn_file_op_undo(ctx: &Ctx, path: String, snapshot_id: String) -> Result<FileOpUndo, CommandError> {
    validate_wc_path(&path)?;
    let env = snapshot_env(ctx);
    let (_, manifest) = snapshot::load(&env.config_dir, &path, &snapshot_id)?;
    Ok(match manifest.kind.as_str() {
        "delete" => moves::undo_delete(&env, &path, &snapshot_id).await?,
        "copy" => crate::repo::wccopy::undo_copy(&env, &path, &snapshot_id).await?,
        _ => moves::undo_move(&env, &path, &snapshot_id).await?,
    })
}

/// Missing / untracked pairs that look like one file renamed in the file manager.
pub async fn svn_rename_candidates(path: String) -> Result<Vec<RenameCandidate>, CommandError> {
    validate_wc_path(&path)?;
    Ok(moves::rename_candidates(&path).await?)
}

/// Tell svn that `untracked` is `missing` renamed (its new content is kept).
pub async fn svn_fix_rename(ctx: &Ctx, path: String, missing: String, untracked: String) -> Result<MoveResult, CommandError> {
    validate_wc_path(&path)?;
    Ok(moves::fix_rename(&snapshot_env(ctx), &path, &missing, &untracked).await?)
}

pub async fn svn_prop_set(
    ctx: &Ctx,
    path: String,
    target: String,
    name: String,
    value: String,
) -> Result<PropResult, CommandError> {
    validate_wc_path(&path)?;
    Ok(props::set(&snapshot_env(ctx), &path, &target, &name, &value).await?)
}

pub async fn svn_prop_delete(ctx: &Ctx, path: String, target: String, name: String) -> Result<PropResult, CommandError> {
    validate_wc_path(&path)?;
    Ok(props::delete(&snapshot_env(ctx), &path, &target, &name).await?)
}

// ---- update preflight ---------------------------------------------------------

/// Files with local changes that the server changed as well, with the server commits behind them
/// and what each can be given.
pub async fn update_preflight(
    ctx: &Ctx,
    path: String,
    credentials: Option<Credentials>,
) -> Result<crate::svn::preflight::Preflight, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    call.finish(crate::svn::preflight::preflight(&path, &call.session).await).await
}

/// `side` is `local` (the user's change) or `server` (the server's change up to `revision`, the newest when None).
pub async fn update_preflight_diff(
    ctx: &Ctx,
    path: String,
    target: String,
    side: String,
    revision: Option<u64>,
    credentials: Option<Credentials>,
) -> Result<DiffFile, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    call.finish(crate::svn::preflight::preflight_diff(&path, &target, &side, revision, &call.session).await).await
}

/// `svn_update` with a choice per file (`local` / `server` / `later`); every file goes to
/// `revision`. Streams `svn-progress` events (op "update"); `svn_cancel("update")` stops it.
pub async fn svn_update_with_choices(
    ctx: &Ctx,
    path: String,
    revision: u64,
    choices: std::collections::BTreeMap<String, String>,
    credentials: Option<Credentials>,
    skip_snapshot: bool,
) -> Result<WithSnapshot<ChoicesOutcome>, CommandError> {
    validate_wc_path(&path)?;
    if revision == 0 {
        return Err(CommandError::from(SvnError::InvalidArguments(tr!("版本号必须大于 0"))));
    }
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    let cancel = register_cancel("update");
    let (sink, mut tracker) = start_update_transfer(ctx, &path, Some(revision), &call.session).await;
    let mut files_done = 0u32;
    let result = snapshot::protect::update_with_choices(
        &snapshot_env(ctx),
        &path,
        revision,
        &choices,
        &call.session,
        Some(&cancel),
        |line| {
            if operations::is_status_line(line) {
                files_done += 1;
            }
            if let Some(event) = tracker.on_line(line) {
                sink.send(event);
            }
            let _ = ctx.emit(
                "svn-progress",
                SvnProgress { op: "update", line: line.to_string(), files_done, phase: None, files_total: None },
            );
        },
        skip_snapshot,
    )
    .await;
    let result = call.finish(result).await;
    finish_transfer(sink, &tracker, result.as_ref().ok().map(|(r, _)| (r.revision, r.still_conflicted.as_slice())));
    let (result, snapshot_id) = result?;
    let newest = operations::head_revision(&path, &call.session).await.unwrap_or(u64::MAX);
    let pinned_revision = if revision < newest && pins::set(&ctx.config_dir, &path, result.revision).is_ok() {
        Some(result.revision)
    } else {
        pins::clear(&ctx.config_dir, &path);
        None
    };
    // Remembered so the commit page can remind; failing to write the note must not fail the update.
    let _ = crate::svn::keptlocal::add(&ctx.config_dir, &path, &result.kept_local);
    Ok(WithSnapshot { value: ChoicesOutcome { result, pinned_revision }, snapshot_id })
}

/// What `svn_update_with_choices` returns.
#[derive(Serialize)]
pub struct ChoicesOutcome {
    #[serde(flatten)]
    pub result: crate::svn::preflight::UpdateChoicesResult,
    pub pinned_revision: Option<u64>,
}

/// Files the user kept their own version of in an update with choices and has not committed or
/// reverted yet (relative paths).
pub async fn kept_local_list(ctx: &Ctx, path: String) -> Result<Vec<String>, CommandError> {
    validate_wc_path(&path)?;
    Ok(crate::svn::keptlocal::list(&ctx.config_dir, &path).await)
}
