// Writing snapshots back: restore files, and undo an update.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::Path;

use serde::Serialize;

use super::capture::{self, norm, proplist};
use super::query::{changed_later, newest_update_id};
use super::{load, write_manifest, Env, FileEntry, Manifest};
use crate::svn::executor::{execute_svn, CancelHandle, SvnError};
use crate::svn::net::NetSession;
use crate::svn::operations::{self as ops, check_targets, normalize_diff_target};
use crate::svn::parser::parse_status_xml;
use crate::svn::types::SvnStatus;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RestoreFileResult {
    pub path: String,
    /// `restored`, `kept` (changed later, the caller chose to keep it), `failed` or `cancelled`.
    pub status: &'static str,
    /// The original failure text for `failed`.
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RestoreResult {
    pub files: Vec<RestoreFileResult>,
    pub restored: u32,
    pub kept: u32,
    pub failed: u32,
    pub cancelled: bool,
    /// The snapshot of the current content saved before overwriting changed-later files.
    pub new_snapshot_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct UndoResult {
    /// Working copy revision after the undo.
    pub revision: u64,
    pub files: Vec<RestoreFileResult>,
    pub restored: u32,
    pub failed: u32,
    pub cancelled: bool,
    pub new_snapshot_id: Option<String>,
}

pub(crate) fn summarize(files: Vec<RestoreFileResult>, new_snapshot_id: Option<String>) -> RestoreResult {
    let count = |s: &str| files.iter().filter(|f| f.status == s).count() as u32;
    RestoreResult {
        restored: count("restored"),
        kept: count("kept"),
        failed: count("failed"),
        cancelled: files.iter().any(|f| f.status == "cancelled"),
        files,
        new_snapshot_id,
    }
}

pub(crate) async fn status_of(wc: &str, path: &str) -> Option<SvnStatus> {
    let target = normalize_diff_target(path);
    let xml = execute_svn(&["status", "--xml", "--depth", "empty", "--", target.as_str()], Some(wc)).await.ok()?;
    parse_status_xml(&xml).ok()?.into_iter().next()
}

pub(crate) async fn run(wc: &str, args: &[&str], path: &str) -> Result<(), String> {
    let target = normalize_diff_target(path);
    let mut all: Vec<&str> = args.to_vec();
    all.push("--");
    all.push(target.as_str());
    execute_svn(&all, Some(wc)).await.map(|_| ()).map_err(|e| e.to_string())
}

/// Make the item's properties equal to `wanted`.
pub(crate) async fn sync_props(wc: &str, path: &str, wanted: &BTreeMap<String, String>) -> Result<(), String> {
    let current = proplist(wc, path, None).await;
    for (name, value) in wanted {
        if current.get(name) == Some(value) {
            continue;
        }
        if name.is_empty() || name.starts_with('-') || name.contains(char::is_whitespace) {
            return Err(format!("无效的属性名：{name}"));
        }
        let mut temp = tempfile::NamedTempFile::new().map_err(|e| format!("无法创建临时文件：{e}"))?;
        temp.write_all(value.as_bytes()).and_then(|_| temp.flush()).map_err(|e| format!("无法写入临时文件：{e}"))?;
        let tmp = temp.path().to_string_lossy().into_owned();
        let target = normalize_diff_target(path);
        execute_svn(&["propset", name, "-F", tmp.as_str(), "--", target.as_str()], Some(wc))
            .await
            .map_err(|e| e.to_string())?;
    }
    for name in current.keys() {
        if !wanted.contains_key(name) {
            run(wc, &["propdel", name], path).await?;
        }
    }
    Ok(())
}

fn write_content(wc: &str, snapshot_dir: &Path, entry: &FileEntry) -> Result<(), String> {
    let Some(index) = entry.index else {
        return Err(if entry.stored { "快照里没有这个文件的内容".into() } else { "这个文件没有存快照".into() });
    };
    let full = Path::new(wc).join(&entry.path);
    if let Some(parent) = full.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    // Read and write instead of copying: a copy can keep the stored file's modification time,
    // and svn trusts an unchanged time and size without comparing content.
    let data = std::fs::read(snapshot_dir.join("files").join(index.to_string())).map_err(|e| e.to_string())?;
    std::fs::write(&full, data).map_err(|e| e.to_string())
}

pub(crate) async fn restore_one(wc: &str, snapshot_dir: &Path, entry: &FileEntry) -> Result<(), String> {
    let full = Path::new(wc).join(&entry.path);
    match (entry.node.as_str(), entry.status_before.as_str()) {
        (_, "deleted") => {
            if !full.exists() && status_of(wc, &entry.path).await.is_none() {
                return Ok(());
            }
            match status_of(wc, &entry.path).await.map(|s| s.status_code) {
                Some(code) if code == "deleted" => {}
                Some(code) if code == "unversioned" => {}
                _ => run(wc, &["delete"], &entry.path).await?,
            }
        }
        ("dir", status) => {
            if matches!(status, "added" | "replaced") {
                std::fs::create_dir_all(&full).map_err(|e| e.to_string())?;
                run(wc, &["add", "--force", "--depth", "empty", "-q", "--parents"], &entry.path).await?;
            }
        }
        // A property-only snapshot (kinds `prop` and `ignore`): no content was stored, the
        // properties are written back below.
        (_, "normal") if entry.index.is_none() && entry.props.is_some() => {}
        (_, status) => {
            if status == "replaced" {
                run(wc, &["delete", "--keep-local", "-q"], &entry.path).await.ok();
            }
            write_content(wc, snapshot_dir, entry)?;
            match status {
                "added" | "replaced" => run(wc, &["add", "--force", "-q", "--parents"], &entry.path).await?,
                "conflicted" => {
                    let conflicted = status_of(wc, &entry.path)
                        .await
                        .is_some_and(|s| s.status_code == "conflicted" || s.conflict_kind.is_some());
                    if conflicted {
                        run(wc, &["resolve", "--accept", "working", "-q"], &entry.path).await?;
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(props) = &entry.props {
        sync_props(wc, &entry.path, props).await?;
    }
    Ok(())
}

fn depth(path: &str) -> usize {
    path.matches('/').count()
}

/// Added directories first, then files, then deletions (shallow before deep).
pub(crate) fn order(entries: &mut [FileEntry]) {
    let class = |e: &FileEntry| match (e.node.as_str(), e.status_before.as_str()) {
        (_, "deleted") => 2,
        ("dir", "added" | "replaced") => 0,
        _ => 1,
    };
    entries.sort_by(|a, b| (class(a), depth(&a.path), &a.path).cmp(&(class(b), depth(&b.path), &b.path)));
}

/// Write the entries back, one by one; a failure of one does not stop the rest.
pub(crate) async fn apply(
    wc: &str,
    snapshot_dir: &Path,
    mut entries: Vec<FileEntry>,
    refuse: &HashMap<String, String>,
    cancel: Option<&CancelHandle>,
) -> Vec<RestoreFileResult> {
    order(&mut entries);
    let mut results = Vec::new();
    let mut stopped = false;
    for entry in &entries {
        if !stopped {
            if let Some(c) = cancel {
                stopped = c.take_cancelled().await;
            }
        }
        let (status, message) = if stopped {
            ("cancelled", None)
        } else if let Some(why) = refuse.get(&entry.path) {
            ("failed", Some(why.clone()))
        } else if check_targets(std::slice::from_ref(&entry.path)).is_err() {
            ("failed", Some(format!("无效的文件路径：{}", entry.path)))
        } else {
            match restore_one(wc, snapshot_dir, entry).await {
                Ok(()) => ("restored", None),
                Err(e) => ("failed", Some(e)),
            }
        };
        results.push(RestoreFileResult { path: entry.path.clone(), status, message });
    }
    results
}

pub(crate) fn select(manifest: &Manifest, files: &[String]) -> Result<Vec<FileEntry>, SvnError> {
    if files.is_empty() {
        return Ok(manifest.files.clone());
    }
    let mut out = Vec::new();
    for file in files {
        let wanted = norm(file);
        match manifest.files.iter().find(|e| e.path == wanted) {
            Some(e) => out.push(e.clone()),
            None => return Err(SvnError::Refused(format!("快照里没有 {file}"))),
        }
    }
    Ok(out)
}

/// Save the current content of `paths` as a `restore` snapshot (before they are overwritten).
pub(crate) async fn save_current(env: &Env, wc: &str, paths: &[String]) -> Result<Option<String>, SvnError> {
    if paths.is_empty() {
        return Ok(None);
    }
    let planned = capture::plan_current(wc, paths).await?;
    let cap = capture::begin(env, wc, "restore", "恢复前的当前内容".to_string(), planned).await?;
    Ok(capture::finish(env, wc, cap, |_| true))
}

/// Write `files` of the snapshot back. A file whose content changed after the operation is kept
/// unless `choices[file]` is `overwrite`; overwriting first saves the current content as a new
/// `restore` snapshot.
pub async fn restore(
    env: &Env,
    wc: &str,
    id: &str,
    files: &[String],
    choices: &HashMap<String, String>,
    cancel: Option<&CancelHandle>,
) -> Result<RestoreResult, SvnError> {
    let (dir, manifest) = load(&env.config_dir, wc, id)?;
    let selected = select(&manifest, files)?;
    let mut overwrite: Vec<String> = Vec::new();
    let mut kept: Vec<RestoreFileResult> = Vec::new();
    let mut todo: Vec<FileEntry> = Vec::new();
    for entry in selected {
        if changed_later(env, wc, &entry) {
            let chosen = choices.get(&entry.path).or_else(|| choices.get(&format!("./{}", entry.path)));
            if chosen.map(String::as_str) == Some("overwrite") {
                overwrite.push(entry.path.clone());
            } else {
                kept.push(RestoreFileResult { path: entry.path.clone(), status: "kept", message: None });
                continue;
            }
        }
        todo.push(entry);
    }
    let new_snapshot_id = save_current(env, wc, &overwrite).await?;
    let mut results = apply(wc, &dir, todo, &HashMap::new(), cancel).await;
    results.extend(kept);
    Ok(summarize(results, new_snapshot_id))
}

/// Undo the newest update of the working copy: `svn update -r <revision before>` for the same
/// targets, then write the local changes of that time back. Refused while conflicts are open.
pub async fn undo_update(
    env: &Env,
    wc: &str,
    id: &str,
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    on_line: impl FnMut(&str),
) -> Result<UndoResult, SvnError> {
    let (dir, mut manifest) = load(&env.config_dir, wc, id)?;
    let Some(update) = manifest.update.clone().filter(|_| manifest.kind == "update") else {
        return Err(SvnError::Refused("这不是一条更新快照".into()));
    };
    if manifest.undone {
        return Err(SvnError::Refused("这次更新已经撤销过了".into()));
    }
    if newest_update_id(env, wc).as_deref() != Some(id) {
        return Err(SvnError::Refused("只能撤销最近一次更新".into()));
    }
    // Conflicts this update left are part of what is undone (their local content is in the snapshot);
    // a conflict from before the update is not, and blocks the undo.
    let entries = ops::status(wc).await?;
    let (ours, older): (Vec<String>, Vec<String>) = entries
        .iter()
        .filter(|e| e.status_code == "conflicted" || e.conflict_kind.is_some())
        .map(|e| norm(&e.path))
        .partition(|p| manifest.files.iter().any(|f| f.path == *p) || update.conflicts.contains(p));
    if !older.is_empty() {
        return Err(SvnError::HasConflicts(format!(
            "工作副本里有 {} 个更早的冲突还没解决，解决后才能撤销更新",
            older.len()
        )));
    }
    // What was changed after the update is saved first; the snapshot's local changes win below.
    let mut later: Vec<String> =
        manifest.files.iter().filter(|e| changed_later(env, wc, e)).map(|e| e.path.clone()).collect();
    // A conflicted item the snapshot has no copy of (a file the server added over the user's own) is kept too.
    later.extend(ours.iter().filter(|p| !manifest.files.iter().any(|f| f.path == **p)).cloned());
    let new_snapshot_id = save_current(env, wc, &later).await?;
    // The conflicted items go back to a plain state (markers, .mine and .rN files go with it); the
    // snapshot writes the pre-update content back below.
    // Files of the user's own that the server added a file over: put back as they were once the update is undone.
    // The same goes for a file of the user's own that "keep mine" left as a replacement of the server's.
    let replaced_own: Vec<String> = entries
        .iter()
        .filter(|e| e.status_code == "replaced")
        .map(|e| norm(&e.path))
        .filter(|p| !manifest.files.iter().any(|f| f.path == *p))
        .collect();
    let own_files: Vec<(String, Vec<u8>)> = ours
        .iter()
        .chain(replaced_own.iter())
        .filter(|p| !manifest.files.iter().any(|f| f.path == **p))
        .filter_map(|p| std::fs::read(std::path::Path::new(wc).join(p)).ok().map(|b| (p.clone(), b)))
        .collect();
    // A file whose own edits the update left in place (chosen "keep mine") would clash with the reverse
    // update; the snapshot holds its content, so it goes back to the pristine copy first.
    let mut reset: Vec<String> = ours.clone();
    reset.extend(replaced_own.iter().cloned());
    for e in &entries {
        let p = norm(&e.path);
        let kept = manifest.files.iter().any(|f| f.path == p && f.node == "file" && f.stored);
        if kept && !matches!(e.status_code.as_str(), "unversioned" | "ignored" | "external") && !reset.contains(&p) {
            reset.push(p);
        }
    }
    if !reset.is_empty() {
        ops::revert(wc, &reset).await?;
    }

    let rev = update.from_rev.to_string();
    let targets: Vec<&str> = update.targets.iter().map(String::as_str).collect();
    let args = net.build(&["update", "-r", rev.as_str()], &targets);
    let output = net.stream(&args, Some(wc), cancel, on_line).await?;
    let parsed = ops::parse_update_output(&output);
    let revision = if parsed.revision == 0 { ops::info(wc).await?.revision } else { parsed.revision };

    let refuse: HashMap<String, String> = parsed
        .conflicts
        .iter()
        .map(|c| (norm(c), "撤销更新时这个文件出现冲突，没有写回".to_string()))
        .collect();
    let results = apply(wc, &dir, manifest.files.clone(), &refuse, cancel).await;
    for (p, bytes) in &own_files {
        let full = std::path::Path::new(wc).join(p);
        if !full.exists() {
            let _ = std::fs::write(&full, bytes);
            if replaced_own.contains(p) {
                let _ = ops::add(wc, std::slice::from_ref(p)).await;
            }
        }
    }
    let cancelled = results.iter().any(|r| r.status == "cancelled");
    if !cancelled {
        manifest.undone = true;
        let _ = write_manifest(&dir, &manifest);
    }
    let failed = results.iter().filter(|r| r.status == "failed").count() as u32;
    let restored = results.iter().filter(|r| r.status == "restored").count() as u32;
    Ok(UndoResult { revision, files: results, restored, failed, cancelled, new_snapshot_id })
}
