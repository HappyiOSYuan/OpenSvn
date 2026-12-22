// Rename, move and delete with a snapshot and an undo, and the repair of renames done in the
// file manager (a missing file and an untracked file with the same content).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;

use super::list::parse_info_kinds;
use super::{clean_item, clean_rel, join_rel, name_of, parent_of};
use crate::snapshot::capture::{self, planned_from_status, Planned};
use crate::snapshot::protect::run_protected;
use crate::snapshot::restore::{apply, sync_props};
use crate::snapshot::{load, write_manifest, Env, FileEntry, FileOpInfo, Manifest, MoveRecord};
use crate::svn::conflict::sha256_hex;
use crate::svn::error::{CommandError, ErrorKind, ForceItem};
use crate::svn::executor::{execute_svn, execute_svn_bytes, SvnError};
use crate::svn::operations::{self as ops, normalize_diff_target};
use crate::svn::parser::parse_status_xml;

static SEQ: AtomicU64 = AtomicU64::new(0);

fn unique(tag: &str) -> String {
    format!(".opensvn-{tag}-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::SeqCst))
}

// ---- names and state -----------------------------------------------------------

/// A name that is valid on macOS, Windows and Linux alike.
pub fn check_new_name(name: &str) -> Result<(), SvnError> {
    let bad = |why: &str| Err(SvnError::InvalidName(tr!("“{name}” 不能用作名字：{why}", name, why)));
    if name.is_empty() || name.trim().is_empty() {
        return bad(&tr!("名字不能为空"));
    }
    if name == "." || name == ".." || name.eq_ignore_ascii_case(".svn") {
        return bad(&tr!("这是保留的名字"));
    }
    if let Some(c) = name.chars().find(|c| matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()) {
        return bad(&tr!("不能含有 {c}", c));
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return bad(&tr!("不能以点或空格结尾"));
    }
    if name.len() > 255 {
        return bad(&tr!("名字太长"));
    }
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit() && stem != "COM0" && stem != "LPT0");
    if reserved {
        return bad(&tr!("Windows 不允许这个名字"));
    }
    Ok(())
}

fn target_exists(to: &str) -> SvnError {
    SvnError::Structured(Box::new(
        CommandError::with_kind(ErrorKind::TargetExists, tr!("{to} 已经存在", to)).with_file(|f| f.target = Some(to.to_string())),
    ))
}

/// Both paths are the same file on disk (a case-only rename on a case-insensitive volume).
fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (std::fs::symlink_metadata(a), std::fs::symlink_metadata(b)) {
            (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() && a.exists() && b.exists()
    }
}

fn case_only(from: &str, to: &str) -> bool {
    from != to && from.to_lowercase() == to.to_lowercase()
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    /// svn knows it (the code is svn's item status).
    Tracked(String),
    /// On disk, not versioned (also ignored).
    Untracked,
    /// svn knows it, the disk does not have it.
    Missing,
    /// Neither.
    Absent,
}

async fn state_of(wc: &str, rel: &str) -> State {
    let t = normalize_diff_target(rel);
    let on_disk = Path::new(wc).join(rel).symlink_metadata().is_ok();
    match execute_svn(&["status", "--xml", "--depth", "empty", "--no-ignore", "--", t.as_str()], Some(wc)).await {
        Ok(xml) => match parse_status_xml(&xml).ok().and_then(|l| l.into_iter().next()) {
            Some(e) if matches!(e.status_code.as_str(), "unversioned" | "ignored") => State::Untracked,
            Some(e) if e.status_code == "missing" => State::Missing,
            Some(e) => State::Tracked(e.status_code),
            // Nothing to report: clean, or below a directory svn does not know.
            None if on_disk => match execute_svn(&["info", "--xml", "--", t.as_str()], Some(wc)).await {
                Ok(_) => State::Tracked("normal".into()),
                Err(_) => State::Untracked,
            },
            None => State::Absent,
        },
        Err(_) if on_disk => State::Untracked,
        Err(_) => State::Absent,
    }
}

// ---- snapshot planning --------------------------------------------------------

/// What would be lost around `rel`: locally changed items and untracked files below it.
async fn plan_under(wc: &str, rel: &str) -> Result<Vec<Planned>, SvnError> {
    let t = normalize_diff_target(rel);
    let xml = execute_svn(&["status", "--xml", "--", t.as_str()], Some(wc)).await?;
    let root = Path::new(wc);
    let mut out: Vec<Planned> = Vec::new();
    for entry in parse_status_xml(&xml)? {
        let planned = match entry.status_code.as_str() {
            "unversioned" => capture::plan_unversioned(wc, std::slice::from_ref(&entry.path)),
            "missing" | "obstructed" | "incomplete" | "external" | "ignored" => Vec::new(),
            "normal" | "none" => {
                if matches!(entry.prop_status.as_str(), "modified" | "conflicted") {
                    vec![planned_from_status(root, &entry)]
                } else {
                    Vec::new()
                }
            }
            _ => vec![planned_from_status(root, &entry)],
        };
        for p in planned {
            if !out.iter().any(|x| x.path == p.path) {
                out.push(p);
            }
        }
    }
    Ok(out)
}

fn merge_plans(all: Vec<Vec<Planned>>) -> Vec<Planned> {
    let mut out: Vec<Planned> = Vec::new();
    for p in all.into_iter().flatten() {
        if !out.iter().any(|x| x.path == p.path) {
            out.push(p);
        }
    }
    out
}

// ---- moving ------------------------------------------------------------------

/// Parent directories a move made known to svn, shallow first.
#[derive(Debug, Clone, Default)]
struct Parents {
    /// Did not exist: `--parents` creates them.
    created: Vec<String>,
    /// Existed untracked: added to svn here.
    added: Vec<String>,
}

impl Parents {
    fn merge(&mut self, other: Parents) {
        for dir in other.created {
            if !self.created.contains(&dir) {
                self.created.push(dir);
            }
        }
        for dir in other.added {
            if !self.added.contains(&dir) {
                self.added.push(dir);
            }
        }
    }
}

/// Make the parent directories of `to` ready for `svn move`: an existing untracked directory is
/// added to svn, a missing one is created by `--parents`.
async fn prepare_parents(wc: &str, to: &str) -> Result<Parents, SvnError> {
    let parent = parent_of(to);
    let mut made = Parents::default();
    if parent == "." {
        return Ok(made);
    }
    let mut path = String::new();
    for part in parent.split('/') {
        path = join_rel(if path.is_empty() { "." } else { &path }, part);
        let full = Path::new(wc).join(&path);
        if full.is_dir() {
            if state_of(wc, &path).await == State::Untracked {
                let t = normalize_diff_target(&path);
                execute_svn(&["add", "--depth", "empty", "-q", "--", t.as_str()], Some(wc)).await?;
                made.added.push(path.clone());
            }
        } else if full.symlink_metadata().is_ok() {
            return Err(SvnError::Refused(tr!("{path} 是文件，不能当作目标文件夹", path)));
        } else {
            made.created.push(path.clone());
        }
    }
    Ok(made)
}

async fn svn_move(wc: &str, from: &str, to: &str) -> Result<(), SvnError> {
    let (f, t) = (normalize_diff_target(from), normalize_diff_target(to));
    execute_svn(&["move", "--parents", "--", f.as_str(), t.as_str()], Some(wc)).await.map(|_| ())
}

/// Move one tracked item. A rename that only changes the case goes through a temporary name
/// (`svn move` refuses it on a case-insensitive volume).
async fn move_tracked(wc: &str, from: &str, to: &str) -> Result<(), SvnError> {
    if !case_only(from, to) {
        return svn_move(wc, from, to).await;
    }
    let temp = join_rel(&parent_of(from), &unique("rename"));
    svn_move(wc, from, &temp).await?;
    match svn_move(wc, &temp, to).await {
        Ok(()) => Ok(()),
        Err(e) => match svn_move(wc, &temp, from).await {
            Ok(()) => Err(e),
            Err(back) => {
                // Last resort: the file system, so the item does not stay under the temporary name.
                let (t, f) = (Path::new(wc).join(&temp), Path::new(wc).join(from));
                match std::fs::rename(&t, &f) {
                    Ok(()) => Err(e),
                    Err(_) => Err(SvnError::CommandFailed(tr!("{e}；改回原名也失败了（{back}），文件现在叫 {temp}", e, back, temp))),
                }
            }
        },
    }
}

fn move_untracked(wc: &str, from: &str, to: &str) -> Result<(), SvnError> {
    let (f, t) = (Path::new(wc).join(from), Path::new(wc).join(to));
    if let Some(parent) = t.parent() {
        std::fs::create_dir_all(parent).map_err(|e| SvnError::CommandFailed(tr!("无法创建文件夹：{e}", e)))?;
    }
    std::fs::rename(&f, &t).map_err(|e| SvnError::CommandFailed(tr!("无法移动 {from}：{e}", from, e)))
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MoveResult {
    pub snapshot_id: Option<String>,
    /// What was moved, in order.
    pub moved: Vec<MoveRecord>,
}

struct Pair {
    from: String,
    to: String,
    state: State,
}

/// Check one move and say which kind it is.
async fn check_pair(wc: &str, from: &str, to: &str) -> Result<Pair, SvnError> {
    if from == to {
        return Err(SvnError::Refused(tr!("名字没有变化")));
    }
    if to.starts_with(&format!("{from}/")) {
        return Err(SvnError::Refused(tr!("不能把 {from} 移到它自己的里面", from)));
    }
    let (full_from, full_to) = (Path::new(wc).join(from), Path::new(wc).join(to));
    if full_to.symlink_metadata().is_ok() && !same_file(&full_from, &full_to) {
        return Err(target_exists(to));
    }
    let state = state_of(wc, from).await;
    match &state {
        State::Absent => return Err(SvnError::PathNotFound(tr!("找不到 {from}", from))),
        State::Missing => {
            return Err(SvnError::Refused(tr!("{from} 已经不在磁盘上，先恢复它，或者用「修复访达里的改名」", from)))
        }
        State::Tracked(code) if code == "deleted" => {
            return Err(SvnError::Refused(tr!("{from} 已经标记为删除，不能再移动", from)))
        }
        _ => {}
    }
    Ok(Pair { from: from.to_string(), to: to.to_string(), state })
}

/// Do the moves one after another; if one fails the ones before it are taken back.
async fn run_moves(wc: &str, pairs: &[Pair]) -> Result<(Vec<MoveRecord>, Parents), SvnError> {
    let mut done: Vec<MoveRecord> = Vec::new();
    let mut made = Parents::default();
    for pair in pairs {
        let tracked = matches!(pair.state, State::Tracked(_));
        let step = async {
            if tracked {
                made.merge(prepare_parents(wc, &pair.to).await?);
                move_tracked(wc, &pair.from, &pair.to).await
            } else {
                move_untracked(wc, &pair.from, &pair.to)
            }
        };
        match step.await {
            Ok(()) => done.push(MoveRecord { from: pair.from.clone(), to: pair.to.clone(), tracked, fix: false }),
            Err(e) => {
                let _ = undo_records(wc, &done, &made.created, &made.added, &[]).await;
                return Err(e);
            }
        }
    }
    Ok((done, made))
}

async fn protected_moves(env: &Env, wc: &str, pairs: Vec<Pair>, title: String) -> Result<MoveResult, SvnError> {
    let mut plans = Vec::new();
    for pair in &pairs {
        plans.push(match pair.state {
            State::Tracked(_) => plan_under(wc, &pair.from).await?,
            _ => capture::plan_unversioned(wc, std::slice::from_ref(&pair.from)),
        });
    }
    let planned = merge_plans(plans);
    let (value, snapshot_id) = run_protected(env, wc, "move", title, planned, true, run_moves(wc, &pairs), |(moved, made), m| {
        m.file_op = Some(FileOpInfo {
            op: "move".into(),
            moves: moved.clone(),
            targets: Vec::new(),
            created_dirs: made.created.clone(),
            added_dirs: made.added.clone(),
        });
        true
    })
    .await?;
    Ok(MoveResult { snapshot_id, moved: value.0 })
}

/// Rename or move one item to `to` (a path relative to the working copy).
pub async fn move_one(env: &Env, wc: &str, from: &str, to: &str) -> Result<MoveResult, SvnError> {
    let (from, to) = (clean_item(from)?, clean_item(to)?);
    check_new_name(name_of(&to))?;
    let pair = check_pair(wc, &from, &to).await?;
    let title = if parent_of(&from) == parent_of(&to) {
        tr!("重命名 {name} 为 {name2}", name = name_of(&from), name2 = name_of(&to))
    } else {
        tr!("移动 {name}", name = name_of(&from))
    };
    protected_moves(env, wc, vec![pair], title).await
}

/// Move items into the directory `dest_dir`, each keeping its name.
pub async fn move_many(env: &Env, wc: &str, sources: &[String], dest_dir: &str) -> Result<MoveResult, SvnError> {
    if sources.is_empty() {
        return Err(SvnError::InvalidArguments(tr!("没有选中任何文件")));
    }
    let dest = clean_rel(dest_dir)?;
    if dest != "." && !Path::new(wc).join(&dest).is_dir() {
        return Err(SvnError::PathNotFound(tr!("目标文件夹不存在：{dest}", dest)));
    }
    let mut pairs: Vec<Pair> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for source in sources {
        let from = clean_item(source)?;
        let to = join_rel(&dest, name_of(&from));
        if parent_of(&from) == dest {
            continue; // already there
        }
        if !seen.insert(to.clone()) {
            return Err(target_exists(&to));
        }
        pairs.push(check_pair(wc, &from, &to).await?);
    }
    if pairs.is_empty() {
        return Err(SvnError::Refused(tr!("这些项目已经在目标文件夹里了")));
    }
    let title = tr!("移动 {n} 项到 {name}", n = pairs.len(), name = if dest == "." { tr!("根目录") } else { name_of(&dest).to_string() });
    protected_moves(env, wc, pairs, title).await
}

// ---- undo --------------------------------------------------------------------

/// Put `holding` (a file or a directory) where `dest` is, replacing what is there file by file.
fn overlay(holding: &Path, dest: &Path) -> std::io::Result<()> {
    if holding.is_dir() && !holding.is_symlink() {
        if dest.symlink_metadata().is_ok() && !dest.is_dir() {
            std::fs::remove_file(dest)?;
        }
        std::fs::create_dir_all(dest)?;
        for entry in std::fs::read_dir(holding)? {
            let entry = entry?;
            overlay(&entry.path(), &dest.join(entry.file_name()))?;
        }
        std::fs::remove_dir(holding)
    } else {
        if let Ok(meta) = dest.symlink_metadata() {
            if meta.is_dir() {
                std::fs::remove_dir_all(dest)?;
            } else {
                std::fs::remove_file(dest)?;
            }
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::rename(holding, dest)
    }
}

/// Take one move back. The moved item keeps its content: it is set aside, svn's own states of
/// both paths are reverted, and the item is put back at the old path (so local changes made
/// before or after the move are not lost).
async fn undo_record(wc: &str, rec: &MoveRecord) -> Result<(), String> {
    let root = Path::new(wc);
    let (full_from, full_to) = (root.join(&rec.from), root.join(&rec.to));
    if full_to.symlink_metadata().is_err() {
        return Err(tr!("{to} 已经不在原来移到的位置，没法撤销", to = rec.to));
    }
    if full_from.symlink_metadata().is_ok() && !same_file(&full_from, &full_to) {
        return Err(tr!("{from} 现在又有了新的文件，没法撤销", from = rec.from));
    }
    if !rec.tracked {
        if let Some(parent) = full_from.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        return std::fs::rename(&full_to, &full_from).map_err(|e| e.to_string());
    }
    let mut holding = Holding::take(&full_to, &rec.to)?;
    for path in [&rec.to, &rec.from] {
        let t = normalize_diff_target(path);
        // An item svn does not know (any more) is fine: there is nothing to revert.
        let _ = execute_svn(&["revert", "-R", "-q", "--", t.as_str()], Some(wc)).await;
    }
    if rec.fix {
        // Back to what the file manager left: the file at the new path, the old path missing.
        if let Ok(meta) = full_from.symlink_metadata() {
            let _ = if meta.is_dir() { std::fs::remove_dir_all(&full_from) } else { std::fs::remove_file(&full_from) };
        }
        return holding.put_back().map_err(|e| tr!("无法放回 {to}：{e}", to = rec.to, e));
    }
    match overlay(&holding.path, &full_from) {
        Ok(()) => {
            holding.done();
            Ok(())
        }
        Err(e) => Err(holding.fail(tr!("无法放回 {from}：{e}", from = rec.from, e))),
    }
}

/// An item set aside under an OpenSvn temporary name while an undo works on its path. Whatever
/// way the undo ends, the item must not stay in the working copy under that name: it goes back
/// to `home` (also when the future is dropped half way), and when even that fails the error says
/// where it is.
struct Holding {
    path: PathBuf,
    home: PathBuf,
    armed: bool,
}

impl Holding {
    fn take(home: &Path, label: &str) -> Result<Holding, String> {
        let path = home.with_file_name(unique("undo"));
        std::fs::rename(home, &path).map_err(|e| tr!("无法移动 {label}：{e}", label, e))?;
        Ok(Holding { path, home: home.to_path_buf(), armed: true })
    }

    /// Everything was taken out of the holding place.
    fn done(&mut self) {
        self.armed = false;
    }

    fn put_back(&mut self) -> Result<(), String> {
        if !self.armed {
            return Ok(());
        }
        match std::fs::rename(&self.path, &self.home) {
            Ok(()) => {
                self.armed = false;
                Ok(())
            }
            Err(e) => {
                self.armed = false;
                Err(tr!("{e}（内容还在 {path}）", e, path = self.path.display()))
            }
        }
    }

    /// The undo failed with `message`: put the item back and say what could not be done.
    fn fail(&mut self, message: String) -> String {
        match self.put_back() {
            Ok(()) => message,
            Err(e) => tr!("{message}；放回原处也失败了：{e}", message, e),
        }
    }
}

impl Drop for Holding {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::rename(&self.path, &self.home);
        }
    }
}

/// Undo the records (last first) and clean up the parent directories the move created.
async fn undo_records(
    wc: &str,
    records: &[MoveRecord],
    created: &[String],
    added: &[String],
    entries: &[FileEntry],
) -> Vec<(String, String)> {
    let mut failed = Vec::new();
    for rec in records.iter().rev() {
        if let Err(message) = undo_record(wc, rec).await {
            failed.push((rec.from.clone(), message));
        }
    }
    // Local states svn lost on the revert: an add or delete that was pending, the properties.
    for entry in entries {
        let t = normalize_diff_target(&entry.path);
        let full = Path::new(wc).join(&entry.path);
        match entry.status_before.as_str() {
            "added" if full.exists() => {
                let _ = execute_svn(&["add", "--force", "-q", "--parents", "--", t.as_str()], Some(wc)).await;
            }
            "deleted" => {
                let _ = execute_svn(&["delete", "--force", "-q", "--", t.as_str()], Some(wc)).await;
            }
            _ => {}
        }
        if let Some(props) = &entry.props {
            if full.exists() {
                let _ = sync_props(wc, &entry.path, props).await;
            }
        }
    }
    for dir in created.iter().chain(added.iter()).rev() {
        let t = normalize_diff_target(dir);
        let _ = execute_svn(&["revert", "--depth", "empty", "-q", "--", t.as_str()], Some(wc)).await;
    }
    // Only the directories the move made are removed again (when nothing else is in them).
    for dir in created.iter().rev() {
        let _ = std::fs::remove_dir(Path::new(wc).join(dir));
    }
    failed
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct UndoFailure {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FileOpUndo {
    /// Items put back.
    pub restored: u32,
    pub failed: Vec<UndoFailure>,
}

fn load_file_op(env: &Env, wc: &str, id: &str, kind: &str) -> Result<(PathBuf, Manifest, FileOpInfo), SvnError> {
    let (dir, manifest) = load(&env.config_dir, wc, id)?;
    let Some(info) = manifest.file_op.clone().filter(|i| i.op == kind && manifest.kind == kind) else {
        return Err(SvnError::Refused(if kind == "move" { tr!("这不是一条可撤销的移动快照") } else { tr!("这不是一条可撤销的删除快照") }));
    };
    if manifest.undone {
        return Err(SvnError::Refused(tr!("这次操作已经撤销过了")));
    }
    Ok((dir, manifest, info))
}

fn mark_undone(dir: &Path, manifest: &mut Manifest) {
    manifest.undone = true;
    let _ = write_manifest(dir, manifest);
}

/// Undo a move or rename snapshot: the items go back to where they were, with their content.
pub async fn undo_move(env: &Env, wc: &str, id: &str) -> Result<FileOpUndo, SvnError> {
    let (dir, mut manifest, info) = load_file_op(env, wc, id, "move")?;
    let failed = undo_records(wc, &info.moves, &info.created_dirs, &info.added_dirs, &manifest.files).await;
    let restored = (info.moves.len() - failed.len().min(info.moves.len())) as u32;
    if failed.is_empty() {
        mark_undone(&dir, &mut manifest);
    }
    Ok(FileOpUndo { restored, failed: failed.into_iter().map(|(path, message)| UndoFailure { path, message }).collect() })
}

/// Undo a delete snapshot: svn's own delete is reverted, then the local changes and untracked
/// files that were lost are written back.
pub async fn undo_delete(env: &Env, wc: &str, id: &str) -> Result<FileOpUndo, SvnError> {
    let (dir, mut manifest, info) = load_file_op(env, wc, id, "delete")?;
    for target in &info.targets {
        let t = normalize_diff_target(target);
        let _ = execute_svn(&["revert", "-R", "-q", "--", t.as_str()], Some(wc)).await;
    }
    let results = apply(wc, &dir, manifest.files.clone(), &HashMap::new(), None).await;
    let failed: Vec<UndoFailure> = results
        .iter()
        .filter(|r| r.status == "failed")
        .map(|r| UndoFailure { path: r.path.clone(), message: r.message.clone().unwrap_or_default() })
        .collect();
    if failed.is_empty() {
        mark_undone(&dir, &mut manifest);
    }
    Ok(FileOpUndo { restored: info.targets.len() as u32 - failed.len().min(info.targets.len()) as u32, failed })
}

// ---- delete -------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DeleteResult {
    pub snapshot_id: Option<String>,
    pub deleted: Vec<String>,
}

fn needs_force_error(items: Vec<ForceItem>, message: String) -> SvnError {
    SvnError::Structured(Box::new(CommandError::with_kind(ErrorKind::NeedsForce, message).with_file(|f| f.items = items)))
}

/// What a delete of `rel` would throw away: local changes and untracked files below it.
async fn force_items(wc: &str, rel: &str) -> Result<Vec<ForceItem>, SvnError> {
    let t = normalize_diff_target(rel);
    let xml = execute_svn(&["status", "--xml", "--", t.as_str()], Some(wc)).await?;
    let mut out = Vec::new();
    for e in parse_status_xml(&xml)? {
        let status = match e.status_code.as_str() {
            "modified" | "added" | "replaced" | "unversioned" => e.status_code.clone(),
            "conflicted" => "conflicted".into(),
            _ if e.conflict_kind.is_some() => "conflicted".into(),
            _ if matches!(e.prop_status.as_str(), "modified" | "conflicted") => "props".into(),
            _ => continue,
        };
        out.push(ForceItem { path: e.path, status });
    }
    Ok(out)
}

/// Delete items. svn's own items go through `svn delete`, untracked ones to `remove` (the
/// system trash). Local changes or untracked files in the way fail with `needs_force` unless
/// `force` (or `keep_local`, which leaves the files on disk).
pub async fn delete_with(
    env: &Env,
    wc: &str,
    targets: &[String],
    keep_local: bool,
    force: bool,
    remove: impl Fn(&Path) -> Result<(), String>,
) -> Result<DeleteResult, SvnError> {
    if targets.is_empty() {
        return Err(SvnError::InvalidArguments(tr!("没有选中任何文件")));
    }
    let mut tracked: Vec<String> = Vec::new();
    let mut untracked: Vec<String> = Vec::new();
    for target in targets {
        let rel = clean_item(target)?;
        if tracked.contains(&rel) || untracked.contains(&rel) {
            continue;
        }
        match state_of(wc, &rel).await {
            State::Absent => return Err(SvnError::PathNotFound(tr!("找不到 {rel}", rel))),
            State::Untracked => untracked.push(rel),
            State::Tracked(code) if code == "deleted" => return Err(SvnError::Refused(tr!("{rel} 已经标记为删除", rel))),
            _ => tracked.push(rel),
        }
    }
    if !force && !keep_local {
        let mut items = Vec::new();
        for rel in &tracked {
            items.extend(force_items(wc, rel).await?);
        }
        if !items.is_empty() {
            return Err(needs_force_error(items, tr!("删除会丢掉还没有提交的改动或没有纳入版本管理的文件")));
        }
    }
    let mut plans = Vec::new();
    for rel in &tracked {
        plans.push(plan_under(wc, rel).await?);
    }
    plans.push(capture::plan_unversioned(wc, &untracked));
    let planned = merge_plans(plans);

    let all: Vec<String> = tracked.iter().chain(untracked.iter()).cloned().collect();
    let op = async {
        if !tracked.is_empty() {
            let mut args: Vec<&str> = vec!["delete"];
            if force || keep_local {
                args.push("--force");
            }
            if keep_local {
                args.push("--keep-local");
            }
            args.push("--");
            let normalized: Vec<String> = tracked.iter().map(|t| normalize_diff_target(t)).collect();
            args.extend(normalized.iter().map(String::as_str));
            if let Err(e) = execute_svn(&args, Some(wc)).await {
                return Err(match e {
                    // Something svn counts as a local change that the pre-check did not list.
                    SvnError::CommandFailed(text) if !force && (text.contains("E200005") || text.contains("E200012")) => {
                        needs_force_error(Vec::new(), text.trim().to_string())
                    }
                    other => other,
                });
            }
        }
        if !keep_local {
            for rel in &untracked {
                remove(&Path::new(wc).join(rel)).map_err(SvnError::CommandFailed)?;
            }
        }
        Ok(())
    };
    let title = tr!("删除 {n} 项", n = all.len());
    let targets_for_info = all.clone();
    let (_, snapshot_id) = run_protected(env, wc, "delete", title, planned, true, op, |_, m| {
        m.file_op = Some(FileOpInfo {
            op: "delete".into(),
            moves: Vec::new(),
            targets: targets_for_info.clone(),
            created_dirs: Vec::new(),
            added_dirs: Vec::new(),
        });
        true
    })
    .await?;
    Ok(DeleteResult { snapshot_id, deleted: all })
}

pub async fn delete(env: &Env, wc: &str, targets: &[String], keep_local: bool, force: bool) -> Result<DeleteResult, SvnError> {
    delete_with(env, wc, targets, keep_local, force, |p| trash::delete(p).map_err(|e| e.to_string())).await
}

// ---- renames done in the file manager ---------------------------------------------

/// A missing file and an untracked file that look like the same file renamed.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RenameCandidate {
    pub missing: String,
    pub untracked: String,
    /// `same_content` (equal size and content) or `similar_name`.
    pub confidence: &'static str,
}

/// At most this many pairs come back.
pub const MAX_CANDIDATES: usize = 200;
/// At most this many missing files are compared (each one costs an `svn cat`).
const MAX_MISSING_CHECKED: usize = 300;
/// At most this many untracked files are looked at.
const MAX_UNTRACKED_WALKED: usize = 20_000;

fn walk_files(root: &Path, rel: &str, out: &mut Vec<String>) {
    if out.len() >= MAX_UNTRACKED_WALKED {
        return;
    }
    let Ok(read) = std::fs::read_dir(root.join(rel)) else { return };
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".svn" {
            continue;
        }
        let path = join_rel(rel, &name);
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            walk_files(root, &path, out);
        } else if meta.is_file() {
            out.push(path);
        }
    }
}

fn stem_of(name: &str) -> String {
    Path::new(name).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn ext_of(name: &str) -> String {
    Path::new(name).extension().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn levenshtein(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur.push((prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// 0..1: how alike two file names (without the extension) are.
fn name_similarity(a: &str, b: &str) -> f64 {
    let (a, b): (Vec<char>, Vec<char>) = (stem_of(a).chars().collect(), stem_of(b).chars().collect());
    let longest = a.len().max(b.len());
    if longest == 0 {
        return 0.0;
    }
    let score = 1.0 - levenshtein(&a, &b) as f64 / longest as f64;
    let (small, big) = if a.len() <= b.len() { (&a, &b) } else { (&b, &a) };
    let contained = small.len() >= 3 && big.windows(small.len()).any(|w| w == small.as_slice());
    if contained {
        score.max(0.7)
    } else {
        score
    }
}

/// Pairs of a missing and an untracked file that are probably one file renamed in the file
/// manager: same size and content first, then alike names (same extension).
pub async fn rename_candidates(wc: &str) -> Result<Vec<RenameCandidate>, SvnError> {
    let entries = ops::status(wc).await?;
    let root = Path::new(wc);
    let mut untracked: Vec<String> = Vec::new();
    for e in entries.iter().filter(|e| e.status_code == "unversioned") {
        if root.join(&e.path).is_dir() {
            walk_files(root, &e.path, &mut untracked);
        } else {
            untracked.push(e.path.clone());
        }
    }
    let mut missing: Vec<String> =
        entries.iter().filter(|e| e.status_code == "missing").map(|e| e.path.clone()).collect();
    if untracked.is_empty() || missing.is_empty() {
        return Ok(Vec::new());
    }
    // A missing directory is listed beside its files; only files can be paired.
    let mut dirs: HashSet<String> = HashSet::new();
    for chunk in missing.chunks(100) {
        let normalized: Vec<String> = chunk.iter().map(|p| normalize_diff_target(p)).collect();
        let mut args: Vec<&str> = vec!["info", "--xml", "--"];
        args.extend(normalized.iter().map(String::as_str));
        if let Ok(xml) = execute_svn(&args, Some(wc)).await {
            for (path, kind) in parse_info_kinds(&xml).unwrap_or_default() {
                if kind == "dir" {
                    dirs.insert(path);
                }
            }
        }
    }
    missing.retain(|p| !dirs.contains(p));
    missing.truncate(MAX_MISSING_CHECKED);

    let mut by_size: HashMap<u64, Vec<String>> = HashMap::new();
    for path in &untracked {
        if let Ok(meta) = std::fs::metadata(root.join(path)) {
            by_size.entry(meta.len()).or_default().push(path.clone());
        }
    }
    let mut hashes: HashMap<String, String> = HashMap::new();
    let mut used_untracked: HashSet<String> = HashSet::new();
    let mut paired_missing: HashSet<String> = HashSet::new();
    let mut out: Vec<RenameCandidate> = Vec::new();

    for m in &missing {
        let t = normalize_diff_target(m);
        let Ok(base) = execute_svn_bytes(&["cat", "-r", "BASE", "--", t.as_str()], Some(wc)).await else { continue };
        let Some(same_size) = by_size.get(&(base.len() as u64)) else { continue };
        let base_hash = sha256_hex(&base);
        let mut best: Option<(&String, f64)> = None;
        for u in same_size.iter().filter(|u| !used_untracked.contains(*u)) {
            let hash = match hashes.get(u) {
                Some(h) => h.clone(),
                None => {
                    let Ok(data) = std::fs::read(root.join(u)) else { continue };
                    let h = sha256_hex(&data);
                    hashes.insert(u.clone(), h.clone());
                    h
                }
            };
            if hash == base_hash {
                let score = name_similarity(name_of(m), name_of(u)) + if parent_of(m) == parent_of(u) { 0.1 } else { 0.0 };
                if best.is_none_or(|(_, s)| score > s) {
                    best = Some((u, score));
                }
            }
        }
        if let Some((u, _)) = best {
            used_untracked.insert(u.clone());
            paired_missing.insert(m.clone());
            out.push(RenameCandidate { missing: m.clone(), untracked: u.clone(), confidence: "same_content" });
            if out.len() >= MAX_CANDIDATES {
                return Ok(out);
            }
        }
    }

    // Alike names for what is left.
    let mut scored: Vec<(f64, String, String)> = Vec::new();
    for m in missing.iter().filter(|m| !paired_missing.contains(*m)) {
        for u in untracked.iter().filter(|u| !used_untracked.contains(*u)) {
            if ext_of(name_of(m)) != ext_of(name_of(u)) {
                continue;
            }
            let score = name_similarity(name_of(m), name_of(u));
            if score >= 0.5 {
                scored.push((score, m.clone(), u.clone()));
            }
        }
    }
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.1.cmp(&b.1)));
    for (_, m, u) in scored {
        if paired_missing.contains(&m) || used_untracked.contains(&u) {
            continue;
        }
        paired_missing.insert(m.clone());
        used_untracked.insert(u.clone());
        out.push(RenameCandidate { missing: m, untracked: u, confidence: "similar_name" });
        if out.len() >= MAX_CANDIDATES {
            break;
        }
    }
    Ok(out)
}

/// Make the old path look as it did (restore it from BASE), put the file the user has in its
/// place, and `svn move` it to the new path. Edits made after the rename in the file manager
/// stay: the moved file carries the untracked file's content.
async fn do_fix(wc: &str, missing: &str, untracked: &str) -> Result<Parents, SvnError> {
    let root = Path::new(wc);
    let (full_old, full_new) = (root.join(missing), root.join(untracked));
    let aside = full_new.with_file_name(unique("fix"));
    std::fs::rename(&full_new, &aside).map_err(|e| SvnError::CommandFailed(tr!("无法移动 {untracked}：{e}", untracked, e)))?;
    let attempt = async {
        let t = normalize_diff_target(missing);
        execute_svn(&["revert", "-q", "--", t.as_str()], Some(wc)).await?;
        let data = std::fs::read(&aside).map_err(|e| SvnError::CommandFailed(tr!("无法读取 {untracked}：{e}", untracked, e)))?;
        std::fs::write(&full_old, data).map_err(|e| SvnError::CommandFailed(tr!("无法写入 {missing}：{e}", missing, e)))?;
        if let Ok(meta) = std::fs::metadata(&aside) {
            let _ = std::fs::set_permissions(&full_old, meta.permissions());
        }
        let created = prepare_parents(wc, untracked).await?;
        match svn_move(wc, missing, untracked).await {
            Ok(()) => Ok(created),
            Err(e) => {
                for dir in created.created.iter().chain(created.added.iter()).rev() {
                    let t = normalize_diff_target(dir);
                    let _ = execute_svn(&["revert", "--depth", "empty", "-q", "--", t.as_str()], Some(wc)).await;
                }
                Err(e)
            }
        }
    };
    match attempt.await {
        Ok(created) => {
            // The repair is done; a leftover temporary name is hidden from every list.
            let _ = std::fs::remove_file(&aside);
            Ok(created)
        }
        Err(e) => {
            // Back to what the file manager left.
            let _ = std::fs::remove_file(&full_old);
            if let Some(parent) = full_new.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            match std::fs::rename(&aside, &full_new) {
                Ok(()) => Err(e),
                Err(back) => Err(SvnError::CommandFailed(tr!("{e}；放回 {untracked} 也失败了：{back}（内容还在 {path}）", e, untracked, back, path = aside.display()))),
            }
        }
    }
}

/// Tell svn that the untracked file is the missing one, renamed.
pub async fn fix_rename(env: &Env, wc: &str, missing: &str, untracked: &str) -> Result<MoveResult, SvnError> {
    let (missing, untracked) = (clean_item(missing)?, clean_item(untracked)?);
    match state_of(wc, &missing).await {
        State::Missing => {}
        _ => return Err(SvnError::Refused(tr!("{missing} 不是缺失的文件", missing))),
    }
    if state_of(wc, &untracked).await != State::Untracked || !Path::new(wc).join(&untracked).is_file() {
        return Err(SvnError::Refused(tr!("{untracked} 不是未跟踪的文件", untracked)));
    }
    let planned = capture::plan_unversioned(wc, std::slice::from_ref(&untracked));
    let record = MoveRecord { from: missing.clone(), to: untracked.clone(), tracked: true, fix: true };
    let title = tr!("修复改名 {name} 为 {name2}", name = name_of(&missing), name2 = name_of(&untracked));
    let (created, snapshot_id) =
        run_protected(env, wc, "move", title, planned, true, do_fix(wc, &missing, &untracked), |created, m| {
            m.file_op = Some(FileOpInfo {
                op: "move".into(),
                moves: vec![record.clone()],
                targets: Vec::new(),
                created_dirs: created.created.clone(),
                added_dirs: created.added.clone(),
            });
            true
        })
        .await?;
    let _ = created;
    Ok(MoveResult { snapshot_id, moved: vec![MoveRecord { from: missing, to: untracked, tracked: true, fix: true }] })
}
