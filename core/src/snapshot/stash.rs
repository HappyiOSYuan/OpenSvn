// Stash: put local changes aside in the snapshot store (kind `stash`) and bring them back.
// Not `svn shelve`; svn only sees ordinary `revert`, `add`, `delete` and `changelist` calls.
// A stash is kept until the user deletes it: no retention, no space limit, no 50 MB limit
// per file (the files are reverted, so what is not stored is lost). OpenSvn original code.

use std::collections::HashMap;
use std::path::Path;

use serde::Serialize;

use super::capture::{self, info_revisions_of, norm, planned_from_status, plan_unversioned, Planned};
use super::query::{current_stats, modified_ms, restore_action, CurrentStats};
use super::restore::{order, restore_one, save_current, select, status_of, RestoreFileResult};
use super::{load, now_ms, snapshot_failed, write_manifest, Env, FileEntry, Manifest, STASH_KIND};
use crate::changelist;
use crate::svn::diff::DiffFile;
use crate::svn::executor::{CancelHandle, SvnError};
use crate::svn::operations::{self as ops, check_targets};
use crate::svn::types::SvnStatus;

// ---- naming ------------------------------------------------------------------

/// `MM-DD HH:mm` in local time (the system's own clock settings), UTC when that is unavailable.
fn stamp() -> String {
    let local = if cfg!(windows) {
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", "Get-Date -Format 'MM-dd HH:mm'"])
            .output()
    } else {
        std::process::Command::new("date").arg("+%m-%d %H:%M").output()
    };
    if let Ok(out) = local {
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if out.status.success() && text.len() == 11 {
            return text;
        }
    }
    utc_stamp(now_ms())
}

pub(crate) fn utc_stamp(ms: u64) -> String {
    let secs = ms / 1000;
    let (hour, minute) = ((secs / 3600) % 24, (secs / 60) % 60);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = (secs / 86400) as i64 + 719_468;
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{month:02}-{day:02} {hour:02}:{minute:02}")
}

fn unlimited(env: &Env) -> Env {
    Env { config_dir: env.config_dir.clone(), max_file_bytes: u64::MAX }
}

fn is_conflicted(e: &SvnStatus) -> bool {
    e.status_code == "conflicted" || e.conflict_kind.is_some() || e.prop_status == "conflicted"
}

fn props_changed(e: &SvnStatus) -> bool {
    !matches!(e.prop_status.as_str(), "" | "none" | "normal")
}

// ---- save --------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct StashSkipped {
    pub path: String,
    /// `conflicted`, `missing`, `directory`, `unversioned` (not asked for) or `unchanged`.
    pub reason: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SaveResult {
    pub id: String,
    pub name: String,
    pub stashed: u32,
    pub skipped: Vec<StashSkipped>,
}

fn skip(list: &mut Vec<StashSkipped>, path: &str, reason: &'static str) {
    if !list.iter().any(|s| s.path == path) {
        list.push(StashSkipped { path: path.to_string(), reason });
    }
}

/// Write everything of the stash back (a failed save): same rules as a restore.
async fn roll_back(env: &Env, wc: &str, dir: &Path, manifest: &Manifest) -> bool {
    let mut entries = manifest.files.clone();
    order(&mut entries);
    let mut ok = true;
    for entry in &entries {
        if restore_one(wc, dir, entry).await.is_err() {
            ok = false;
        }
    }
    regroup(env, wc, manifest.files.iter().collect()).await;
    ok
}

/// Put the files back into the groups they were in. Best effort.
async fn regroup(env: &Env, wc: &str, entries: Vec<&FileEntry>) {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for e in entries {
        let (Some(name), false) = (&e.changelist, e.status_before == "unversioned") else { continue };
        match groups.iter_mut().find(|(n, _)| n == name) {
            Some((_, files)) => files.push(e.path.clone()),
            None => groups.push((name.clone(), vec![e.path.clone()])),
        }
    }
    for (name, files) in groups {
        let _ = changelist::add(&env.config_dir, wc, &name, &files).await;
    }
}

async fn cancelled(cancel: Option<&CancelHandle>) -> bool {
    match cancel {
        Some(c) => c.take_cancelled().await,
        None => false,
    }
}

/// Store the changes of `files`, then bring those files back to their base state. Untracked
/// files are only taken when `include_untracked` (and are deleted from the disk: their content
/// is in the stash). Conflicted, missing and directory entries are left alone and reported.
/// Any failure writes everything back; the stash is then discarded.
pub async fn save(
    env: &Env,
    wc: &str,
    name: &str,
    files: &[String],
    include_untracked: bool,
    cancel: Option<&CancelHandle>,
) -> Result<SaveResult, SvnError> {
    check_targets(files)?;
    let name = match name.trim() {
        "" => tr!("贮藏 {value}", value = stamp()),
        n => n.to_string(),
    };
    let root = Path::new(wc);
    let entries = ops::status(wc).await?;

    let mut skipped: Vec<StashSkipped> = Vec::new();
    let mut tracked: Vec<Planned> = Vec::new();
    let mut untracked: Vec<String> = Vec::new();
    for file in files {
        let path = norm(file);
        if tracked.iter().any(|p| p.path == path) || untracked.contains(&path) {
            continue;
        }
        let is_dir = root.join(&path).is_dir();
        let Some(entry) = entries.iter().find(|e| norm(&e.path) == path) else {
            // Not listed: either inside an untracked directory, or nothing to stash.
            let inside_untracked = entries
                .iter()
                .any(|e| e.status_code == "unversioned" && path.starts_with(&format!("{}/", norm(&e.path))));
            if inside_untracked && include_untracked && root.join(&path).exists() {
                untracked.push(path);
            } else {
                skip(&mut skipped, &path, if inside_untracked { "unversioned" } else { "unchanged" });
            }
            continue;
        };
        match entry.status_code.as_str() {
            "unversioned" | "ignored" => {
                if include_untracked && entry.status_code == "unversioned" {
                    untracked.push(path);
                } else {
                    skip(&mut skipped, &path, "unversioned");
                }
            }
            _ if is_conflicted(entry) => skip(&mut skipped, &path, "conflicted"),
            "missing" => skip(&mut skipped, &path, "missing"),
            _ if is_dir => skip(&mut skipped, &path, "directory"),
            "modified" | "added" | "deleted" | "replaced" => tracked.push(planned_from_status(root, entry)),
            _ if props_changed(entry) => tracked.push(planned_from_status(root, entry)),
            _ => skip(&mut skipped, &path, "unchanged"),
        }
    }
    let mut planned = tracked.clone();
    planned.extend(plan_unversioned(wc, &untracked));
    if planned.is_empty() {
        return Err(SvnError::Refused(tr!("没有可以贮藏的改动")));
    }

    // 1. Store. Nothing has been touched yet, so a failure here changes nothing.
    let big = unlimited(env);
    let mut cap = capture::begin(&big, wc, STASH_KIND, name.clone(), planned).await?;
    cap.manifest.name = Some(name.clone());
    cap.manifest.include_untracked = include_untracked;
    if let Err(e) = write_manifest(&cap.dir, &cap.manifest) {
        capture::abandon(cap);
        return Err(e);
    }
    let (dir, manifest) = (cap.dir.clone(), cap.manifest.clone());
    if cancelled(cancel).await {
        capture::abandon(cap);
        return Err(SvnError::Cancelled);
    }

    // 2. Take the files out of their groups, revert, and remove what revert leaves behind.
    let tracked_paths: Vec<String> = tracked.iter().map(|p| p.path.clone()).collect();
    let step: Result<(), SvnError> = async {
        let grouped: Vec<String> =
            tracked.iter().filter(|p| p.changelist.is_some()).map(|p| p.path.clone()).collect();
        if !grouped.is_empty() {
            changelist::remove(&env.config_dir, wc, &grouped).await?;
        }
        if cancelled(cancel).await {
            return Err(SvnError::Cancelled);
        }
        if !tracked_paths.is_empty() {
            ops::revert(wc, &tracked_paths).await?;
        }
        for p in tracked.iter().filter(|p| p.status == "added") {
            let full = root.join(&p.path);
            if full.is_file() {
                std::fs::remove_file(&full)
                    .map_err(|e| SvnError::CommandFailed(tr!("无法移走新增文件 {path}：{e}", path = p.path, e)))?;
            }
        }
        for path in &untracked {
            let full = root.join(path);
            let removed = if full.is_dir() { std::fs::remove_dir_all(&full) } else { std::fs::remove_file(&full) };
            removed.map_err(|e| SvnError::CommandFailed(tr!("无法移走未跟踪文件 {path}：{e}", path, e)))?;
        }
        Ok(())
    }
    .await;

    if let Err(error) = step {
        let ok = roll_back(env, wc, &dir, &manifest).await;
        if ok {
            capture::abandon(cap);
            return Err(error);
        }
        return Err(match error {
            SvnError::Cancelled => SvnError::Cancelled,
            other => SvnError::SnapshotFailed(tr!("贮藏没有完成：{other}。部分文件没能写回，它们的内容都在贮藏「{name}」里，可以取回", other, name)),
        });
    }
    Ok(SaveResult { id: manifest.id, name, stashed: manifest.files.len() as u32, skipped })
}

// ---- reading -------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct StashSummary {
    pub id: String,
    pub name: String,
    pub created_at: u64,
    pub base_rev: u64,
    pub files_count: u32,
    pub bytes: u64,
    pub include_untracked: bool,
    /// The groups the files came from.
    pub groups: Vec<String>,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct StashFileDetail {
    pub path: String,
    pub node: String,
    pub status_before: String,
    pub history: bool,
    /// `write`, `write_add`, `write_untracked`, `write_replace`, `delete` or `props`.
    pub restore_action: String,
    pub size: u64,
    pub changelist: Option<String>,
    pub base_rev: Option<u64>,
    /// Taking it back would meet a different current state.
    pub collides: bool,
    /// `changed_now` (the file has local changes now) or `base_changed` (it is at another
    /// revision than when it was stashed).
    pub collide_reason: Option<&'static str>,
    /// Modification time of the current file (ms since epoch) for `changed_now`.
    pub changed_at: Option<i64>,
    pub exists_now: bool,
    /// Current change against the base (for `changed_now`).
    pub current_stats: Option<CurrentStats>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct StashDetail {
    #[serde(flatten)]
    pub summary: StashSummary,
    pub files: Vec<StashFileDetail>,
}

fn summarize(m: &Manifest) -> StashSummary {
    let mut groups: Vec<String> = Vec::new();
    for g in m.files.iter().filter_map(|e| e.changelist.clone()) {
        if !groups.contains(&g) {
            groups.push(g);
        }
    }
    StashSummary {
        id: m.id.clone(),
        name: m.name.clone().unwrap_or_else(|| m.title.clone()),
        created_at: m.created_at,
        base_rev: m.base_rev,
        files_count: m.files.len() as u32,
        bytes: m.bytes,
        include_untracked: m.include_untracked,
        groups,
        paths: m.files.iter().map(|e| e.path.clone()).collect(),
    }
}

/// The working copy's stashes, newest first.
pub fn list(env: &Env, wc: &str) -> Vec<StashSummary> {
    super::list_manifests(&env.config_dir, wc)
        .into_iter()
        .filter(|(_, m)| m.kind == STASH_KIND)
        .map(|(_, m)| summarize(&m))
        .collect()
}

fn load_stash(env: &Env, wc: &str, id: &str) -> Result<(std::path::PathBuf, Manifest), SvnError> {
    let (dir, manifest) = load(&env.config_dir, wc, id)?;
    if manifest.kind != STASH_KIND {
        return Err(SvnError::Refused(tr!("这不是一条贮藏")));
    }
    Ok((dir, manifest))
}

/// For each entry that would meet something different now, why.
async fn collisions(wc: &str, entries: &[FileEntry]) -> Result<HashMap<String, &'static str>, SvnError> {
    let current = ops::status(wc).await?;
    let tracked: Vec<String> =
        entries.iter().filter(|e| e.status_before != "unversioned").map(|e| e.path.clone()).collect();
    let revisions = info_revisions_of(wc, &tracked).await;
    let mut out = HashMap::new();
    for e in entries {
        let full = Path::new(wc).join(&e.path);
        let now = current.iter().find(|c| norm(&c.path) == e.path);
        let changed_now = match e.status_before.as_str() {
            "unversioned" => {
                full.is_file()
                    && e.sha_before.as_deref()
                        != capture::file_state(&full, u64::MAX).and_then(|(_, sha)| sha).as_deref()
            }
            "deleted" => now.is_some_and(|c| c.status_code != "deleted"),
            _ => now.is_some(),
        };
        if changed_now {
            out.insert(e.path.clone(), "changed_now");
        } else if let Some(now) = revisions.get(&e.path) {
            // The last changed revision only moves when someone changed this file; the base
            // revision moves with every update. Old stashes only have the base revision.
            let differs = match (e.last_changed_rev, now.1) {
                (Some(then), Some(now_changed)) => then != now_changed,
                _ => e.base_rev.is_some_and(|then| then != now.0),
            };
            if differs {
                out.insert(e.path.clone(), "base_changed");
            }
        }
    }
    Ok(out)
}

pub async fn detail(env: &Env, wc: &str, id: &str) -> Result<StashDetail, SvnError> {
    let (_, manifest) = load_stash(env, wc, id)?;
    let reasons = collisions(wc, &manifest.files).await?;
    let mut files = Vec::new();
    for e in &manifest.files {
        let full = Path::new(wc).join(&e.path);
        let reason = reasons.get(&e.path).copied();
        let changed_now = reason == Some("changed_now");
        files.push(StashFileDetail {
            path: e.path.clone(),
            node: e.node.clone(),
            status_before: e.status_before.clone(),
            history: e.history,
            restore_action: restore_action(e).to_string(),
            size: e.size,
            changelist: e.changelist.clone(),
            base_rev: e.base_rev,
            collides: reason.is_some(),
            collide_reason: reason,
            changed_at: if changed_now { modified_ms(&full) } else { None },
            exists_now: full.exists(),
            current_stats: if changed_now { current_stats(wc, e).await } else { None },
        });
    }
    Ok(StashDetail { summary: summarize(&manifest), files })
}

/// `mode`: `then` (the stashed change against the base revision of that time) or `current`
/// (the current file against the stashed content). Same structure as `svn_diff`.
pub async fn preview(env: &Env, wc: &str, id: &str, file: &str, mode: &str) -> Result<DiffFile, SvnError> {
    load_stash(env, wc, id)?;
    super::query::preview(env, wc, id, file, mode).await
}

pub fn delete(env: &Env, wc: &str, id: &str) -> Result<(), SvnError> {
    let (dir, _) = load_stash(env, wc, id)?;
    std::fs::remove_dir_all(&dir).map_err(|e| SvnError::CommandFailed(tr!("无法删除贮藏：{e}", e)))
}

// ---- apply -------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ApplyResult {
    pub files: Vec<RestoreFileResult>,
    pub restored: u32,
    pub kept: u32,
    pub failed: u32,
    pub cancelled: bool,
    /// The snapshot of the current content saved before overwriting.
    pub new_snapshot_id: Option<String>,
    /// The stash is gone (`drop` and nothing was left in it).
    pub dropped: bool,
    /// Files still in the stash.
    pub remaining: u32,
}

async fn apply_one(wc: &str, dir: &Path, entry: &FileEntry, overwrite: bool) -> Result<(), String> {
    if overwrite && entry.status_before != "unversioned" {
        // Clear whatever the file is now (it was saved first), then write the stash.
        let now = status_of(wc, &entry.path).await;
        if now.is_some_and(|s| !matches!(s.status_code.as_str(), "unversioned" | "normal" | "none")) {
            ops::revert(wc, std::slice::from_ref(&entry.path)).await.map_err(|e| e.to_string())?;
        }
    }
    if overwrite && entry.status_before == "deleted" {
        let now = status_of(wc, &entry.path).await;
        if now.is_some_and(|s| s.status_code != "deleted") {
            return crate::snapshot::restore::run(wc, &["delete", "--force", "-q"], &entry.path).await;
        }
    }
    restore_one(wc, dir, entry).await
}

/// Write `files` of the stash back (all when empty) and put them into their groups again.
/// A file that collides (`collide_reason`) is kept as it is unless `choices[file]` is
/// `overwrite`; overwriting first saves the current content as a `restore` snapshot. With `drop`
/// the restored files leave the stash, and the stash is deleted when none are left.
pub async fn apply(
    env: &Env,
    wc: &str,
    id: &str,
    files: &[String],
    choices: &HashMap<String, String>,
    drop: bool,
    cancel: Option<&CancelHandle>,
) -> Result<ApplyResult, SvnError> {
    let (dir, mut manifest) = load_stash(env, wc, id)?;
    let selected = select(&manifest, files)?;
    let reasons = collisions(wc, &selected).await?;
    let mut overwrite: Vec<String> = Vec::new();
    let mut results: Vec<RestoreFileResult> = Vec::new();
    let mut todo: Vec<FileEntry> = Vec::new();
    for entry in selected {
        if reasons.contains_key(&entry.path) {
            let chosen = choices.get(&entry.path).or_else(|| choices.get(&format!("./{}", entry.path)));
            if chosen.map(String::as_str) == Some("overwrite") {
                overwrite.push(entry.path.clone());
            } else {
                results.push(RestoreFileResult { path: entry.path.clone(), status: "kept", message: None });
                continue;
            }
        }
        todo.push(entry);
    }
    // Content that would be lost goes into an ordinary snapshot, whatever its size.
    let new_snapshot_id = if overwrite.is_empty() {
        None
    } else {
        save_current(&unlimited(env), wc, &overwrite).await?
    };

    order(&mut todo);
    let mut stopped = false;
    let mut done: Vec<FileEntry> = Vec::new();
    for entry in &todo {
        if !stopped {
            stopped = cancelled(cancel).await;
        }
        let (status, message) = if stopped {
            ("cancelled", None)
        } else if check_targets(std::slice::from_ref(&entry.path)).is_err() {
            ("failed", Some(tr!("无效的文件路径：{path}", path = entry.path)))
        } else {
            match apply_one(wc, &dir, entry, overwrite.contains(&entry.path)).await {
                Ok(()) => {
                    done.push(entry.clone());
                    ("restored", None)
                }
                Err(e) => ("failed", Some(e)),
            }
        };
        results.push(RestoreFileResult { path: entry.path.clone(), status, message });
    }
    regroup(env, wc, done.iter().collect()).await;

    let count = |s: &str| results.iter().filter(|r| r.status == s).count() as u32;
    let (restored, kept, failed) = (count("restored"), count("kept"), count("failed"));
    let was_cancelled = results.iter().any(|r| r.status == "cancelled");
    let mut dropped = false;
    let mut remaining = manifest.files.len() as u32;
    if drop && restored > 0 {
        let gone: Vec<&str> = done.iter().map(|e| e.path.as_str()).collect();
        for e in manifest.files.iter().filter(|e| gone.contains(&e.path.as_str())) {
            if let Some(i) = e.index {
                let _ = std::fs::remove_file(dir.join("files").join(i.to_string()));
            }
        }
        manifest.files.retain(|e| !gone.contains(&e.path.as_str()));
        remaining = manifest.files.len() as u32;
        if manifest.files.is_empty() {
            std::fs::remove_dir_all(&dir).map_err(|e| snapshot_failed(&tr!("无法删除贮藏"), &e))?;
            dropped = true;
        } else {
            manifest.bytes = manifest.files.iter().filter(|e| e.index.is_some()).map(|e| e.size).sum();
            write_manifest(&dir, &manifest)?;
        }
    }
    Ok(ApplyResult { files: results, restored, kept, failed, cancelled: was_cancelled, new_snapshot_id, dropped, remaining })
}
