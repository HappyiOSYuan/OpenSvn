// Local snapshots ("time machine"): before an operation that throws local content away
// (revert, delete untracked, whole-file conflict replacement, accepting a tree-conflict
// delete, update) the content that would be lost is stored under
//   <config_dir>/snapshots/<first 16 hex of sha256(working copy path)>/<id>/
//     manifest.json
//     files/<n>
// so that it can be written back later. OpenSvn original code.
//
// svn stays the authority: restoring only writes files and runs ordinary svn commands
// (`add`, `delete`, `propset`, `propdel`, `update -r`); nothing here touches wc.db.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::svn::conflict::sha256_hex;
use crate::svn::executor::SvnError;

pub mod branch_ops;
pub mod capture;
pub mod hunk;
pub mod patch_ops;
pub mod protect;
pub mod rev_ops;
pub mod query;
pub mod restore;
pub mod stash;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod stash_tests;

/// A single file larger than this is not stored, only its name and size are recorded.
pub const DEFAULT_MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;
/// `sha_after` of a file that was not on disk after the operation.
pub const ABSENT: &str = "absent";

/// What snapshot code needs from its host. The size limit is a field so tests can use a small one.
#[derive(Debug, Clone)]
pub struct Env {
    pub config_dir: PathBuf,
    pub max_file_bytes: u64,
}

impl Env {
    pub fn new(config_dir: PathBuf) -> Self {
        Env { config_dir, max_file_bytes: DEFAULT_MAX_FILE_BYTES }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileEntry {
    /// Relative to the working copy, `/` separated.
    pub path: String,
    /// `file` or `dir`.
    pub node: String,
    /// `modified`, `added`, `deleted`, `replaced`, `unversioned`, `conflicted` or `normal`
    /// (only properties changed, or a file captured as it was).
    pub status_before: String,
    /// `A+` (added with history); restored as a plain add.
    #[serde(default)]
    pub history: bool,
    pub size: u64,
    /// False when the content was too big to store. Entries without content (deleted items,
    /// directories) count as stored.
    pub stored: bool,
    /// Number of the file under `files/`; None when there is no content.
    #[serde(default)]
    pub index: Option<u32>,
    #[serde(default)]
    pub sha_before: Option<String>,
    /// Content digest after the operation (hex, or `absent`); None when not recorded.
    #[serde(default)]
    pub sha_after: Option<String>,
    #[serde(default)]
    pub size_after: Option<u64>,
    /// All properties of the item when they were part of the change.
    #[serde(default)]
    pub props: Option<BTreeMap<String, String>>,
    /// The stored content is svn's `.mine` file (the local version of a conflict).
    #[serde(default)]
    pub mine: bool,
    #[serde(default)]
    pub conflict_kind: Option<String>,
    /// The revision this file was at (its base); None for new files.
    #[serde(default)]
    pub base_rev: Option<u64>,
    /// The revision the file was last changed in (svn info's commit revision); absent in
    /// stashes made before this was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_changed_rev: Option<u64>,
    /// The changelist the file belonged to when the snapshot was taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changelist: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateInfo {
    pub from_rev: u64,
    pub to_rev: u64,
    pub targets: Vec<String>,
    /// How many files had local changes before the update.
    pub local_changed: u32,
    /// Items this update left in conflict (so an undo knows they are its own, not older ones).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<String>,
}

/// Where a switch came from and went to (kind `switch`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SwitchInfo {
    pub from_url: String,
    pub from_rev: u64,
    pub to_url: String,
    /// The revision it was switched to; 0 until the switch finished.
    pub to_rev: u64,
    /// How many files had local changes before the switch.
    pub local_changed: u32,
    /// The switch stopped before it finished.
    #[serde(default)]
    pub incomplete: bool,
}

/// What a merge started from (kind `merge`; kinds `revert_commit` and `restore_rev` use the same record). The working copy was clean, so no file content is
/// stored; `status_before` lists every path `svn status` reported then (untracked ones too), which
/// tells later what the merge left behind.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MergeInfo {
    pub source_url: String,
    /// The revisions merged (`-c`); empty for a merge of everything eligible.
    pub revs: Vec<u64>,
    /// The working copy URL and revision before the merge.
    pub base_url: String,
    pub base_rev: u64,
    pub status_before: Vec<String>,
    /// The merge stopped before it finished.
    #[serde(default)]
    pub incomplete: bool,
    /// Kind `restore_rev`: the paths (relative to the working copy) the restore wrote to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<String>,
}

/// One rename or move (kind `move`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MoveRecord {
    pub from: String,
    pub to: String,
    /// svn knew the item (`svn move`); false for an untracked item moved on the file system.
    pub tracked: bool,
    /// The move repaired a rename done outside OpenSvn: an undo leaves the file at `to`,
    /// untracked, and the old path missing again.
    #[serde(default)]
    pub fix: bool,
}

/// What a file operation did, so that it can be undone (kinds `move` and `delete`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileOpInfo {
    /// `move` or `delete`.
    pub op: String,
    #[serde(default)]
    pub moves: Vec<MoveRecord>,
    /// `delete`: the targets that were deleted.
    #[serde(default)]
    pub targets: Vec<String>,
    /// `move`: parent directories the move created (scheduled for add), shallow first.
    #[serde(default)]
    pub created_dirs: Vec<String>,
    /// `move`: directories that were already on disk, untracked, and that the move added to svn.
    #[serde(default)]
    pub added_dirs: Vec<String>,
}

/// What an applied patch did, so that it can be undone (kind `patch`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PatchInfo {
    /// The patch file's name.
    pub patch_name: String,
    pub strip: u32,
    pub reverse: bool,
    /// Every path the patch touched (files and directories), relative to the working copy.
    pub touched: Vec<String>,
    /// Files the patch created (undo deletes them).
    pub added: Vec<String>,
    /// Directories the patch created (undo deletes them, deepest first).
    pub added_dirs: Vec<String>,
    /// The `.svnpatch.rej` files the patch left (undo deletes them).
    pub rejects: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub id: String,
    /// `revert`, `delete_unversioned`, `conflict`, `tree_conflict`, `update`, `switch`, `merge`,
    /// `revert_commit`, `restore_rev`, `move`, `delete`, `ignore`, `prop`, `restore`, `hunk` (one change reverted), `patch`, `extmerge` (a conflict opened in an external tool) or `stash` (kept until deleted, outside the retention and space limits).
    pub kind: String,
    pub title: String,
    /// Unix time in milliseconds.
    pub created_at: u64,
    pub wc_path: String,
    pub base_rev: u64,
    pub files: Vec<FileEntry>,
    #[serde(default)]
    pub update: Option<UpdateInfo>,
    /// Bytes of stored content.
    pub bytes: u64,
    /// The update of this snapshot was undone.
    #[serde(default)]
    pub undone: bool,
    /// Stash only: the name the user gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Stash only: untracked files were included.
    #[serde(default)]
    pub include_untracked: bool,
    /// Switch snapshots only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub switch: Option<SwitchInfo>,
    /// Merge snapshots only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge: Option<MergeInfo>,
    /// Move and delete snapshots only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_op: Option<FileOpInfo>,
    /// Patch snapshots only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<PatchInfo>,
}

/// Stashes are kept until the user deletes them: no retention, no space limit.
pub const STASH_KIND: &str = "stash";

static SEQ: AtomicU64 = AtomicU64::new(0);

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) fn new_id() -> String {
    format!("{:013}-{:06}", now_ms(), SEQ.fetch_add(1, Ordering::SeqCst) % 1_000_000)
}

pub(crate) fn snapshot_failed(what: &str, error: &dyn std::fmt::Display) -> SvnError {
    SvnError::SnapshotFailed(tr!("{what}：{error}", what, error))
}

// ---- layout ------------------------------------------------------------------

pub fn root_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("snapshots")
}

fn clean_wc(wc: &str) -> &str {
    let trimmed = wc.trim();
    if trimmed.len() > 1 {
        trimmed.trim_end_matches(['/', '\\'])
    } else {
        trimmed
    }
}

pub fn wc_key(wc: &str) -> String {
    sha256_hex(clean_wc(wc).as_bytes())[..16].to_string()
}

pub fn wc_dir(config_dir: &Path, wc: &str) -> PathBuf {
    root_dir(config_dir).join(wc_key(wc))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

pub fn snapshot_dir(config_dir: &Path, wc: &str, id: &str) -> Result<PathBuf, SvnError> {
    if !valid_id(id) {
        return Err(SvnError::InvalidArguments(tr!("无效的快照编号：{id}", id)));
    }
    Ok(wc_dir(config_dir, wc).join(id))
}

pub fn read_manifest(dir: &Path) -> Option<Manifest> {
    let text = std::fs::read_to_string(dir.join("manifest.json")).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn write_manifest(dir: &Path, manifest: &Manifest) -> Result<(), SvnError> {
    let text = serde_json::to_string_pretty(manifest).map_err(|e| snapshot_failed(&tr!("无法写入快照清单"), &e))?;
    let tmp = dir.join("manifest.json.tmp");
    std::fs::write(&tmp, text).map_err(|e| snapshot_failed(&tr!("无法写入快照清单"), &e))?;
    std::fs::rename(&tmp, dir.join("manifest.json")).map_err(|e| snapshot_failed(&tr!("无法写入快照清单"), &e))
}

/// Load one snapshot of the working copy `wc`.
pub fn load(config_dir: &Path, wc: &str, id: &str) -> Result<(PathBuf, Manifest), SvnError> {
    let dir = snapshot_dir(config_dir, wc, id)?;
    match read_manifest(&dir) {
        Some(m) => Ok((dir, m)),
        None => Err(SvnError::Refused(tr!("找不到这条快照，可能已经被清理"))),
    }
}

/// Every snapshot below `wc_dir` as (directory, manifest), newest first.
pub fn manifests_in(wc_dir: &Path) -> Vec<(PathBuf, Manifest)> {
    let mut list: Vec<(PathBuf, Manifest)> = std::fs::read_dir(wc_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let dir = entry.path();
            read_manifest(&dir).map(|m| (dir, m))
        })
        .collect();
    list.sort_by(|a, b| (b.1.created_at, &b.1.id).cmp(&(a.1.created_at, &a.1.id)));
    list
}

pub fn list_manifests(config_dir: &Path, wc: &str) -> Vec<(PathBuf, Manifest)> {
    manifests_in(&wc_dir(config_dir, wc))
}

fn wc_dirs(config_dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(root_dir(config_dir))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect()
}

// ---- cleanup -----------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct CleanupReport {
    pub removed: u32,
    pub freed_bytes: u64,
}

/// Remove snapshots older than `retention_days`, then the oldest ones until the working copy's
/// snapshots fit `quota_bytes`. The newest snapshot always stays when only the quota is exceeded.
pub fn cleanup_wc_dir(wc_dir: &Path, retention_days: u32, quota_bytes: u64, now: u64) -> CleanupReport {
    let mut report = CleanupReport::default();
    let cutoff = now.saturating_sub(u64::from(retention_days) * 24 * 3600 * 1000);
    let mut kept_total = 0u64;
    let mut kept_any = false;
    for (dir, manifest) in manifests_in(wc_dir).into_iter().filter(|(_, m)| m.kind != STASH_KIND) {
        let too_old = manifest.created_at < cutoff;
        let over_quota = kept_any && kept_total.saturating_add(manifest.bytes) > quota_bytes;
        if too_old || over_quota {
            if std::fs::remove_dir_all(&dir).is_ok() {
                report.removed += 1;
                report.freed_bytes += manifest.bytes;
            }
        } else {
            kept_any = true;
            kept_total += manifest.bytes;
        }
    }
    // Half-written snapshots (no manifest) older than an hour.
    for entry in std::fs::read_dir(wc_dir).into_iter().flatten().flatten() {
        let dir = entry.path();
        if dir.is_dir() && !dir.join("manifest.json").exists() {
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 3600);
            if old {
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }
    report
}

/// Clean one working copy with the limits from the settings.
pub fn cleanup_for(config_dir: &Path, wc: &str) -> CleanupReport {
    let settings = crate::svn::store::load_settings(config_dir);
    cleanup_wc_dir(
        &wc_dir(config_dir, wc),
        settings.snapshot_retention_days,
        settings.snapshot_quota_mb * 1024 * 1024,
        now_ms(),
    )
}

/// Clean every working copy (application start).
pub fn cleanup_all(config_dir: &Path) -> CleanupReport {
    let settings = crate::svn::store::load_settings(config_dir);
    let mut total = CleanupReport::default();
    for dir in wc_dirs(config_dir) {
        let r = cleanup_wc_dir(
            &dir,
            settings.snapshot_retention_days,
            settings.snapshot_quota_mb * 1024 * 1024,
            now_ms(),
        );
        total.removed += r.removed;
        total.freed_bytes += r.freed_bytes;
    }
    total
}

// ---- usage -------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct WorkspaceUsage {
    pub path: String,
    /// Snapshots, stashes not counted.
    pub count: u32,
    pub bytes: u64,
    pub stash_count: u32,
    pub stash_bytes: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Usage {
    /// Snapshots only; stashes are counted apart in `stash_*`.
    pub total_bytes: u64,
    pub total_count: u32,
    pub stash_bytes: u64,
    pub stash_count: u32,
    pub workspaces: Vec<WorkspaceUsage>,
}

pub fn usage(config_dir: &Path) -> Usage {
    let mut workspaces = Vec::new();
    for dir in wc_dirs(config_dir) {
        let list = manifests_in(&dir);
        let Some((_, first)) = list.first() else { continue };
        let (stashes, snaps): (Vec<_>, Vec<_>) = list.iter().partition(|(_, m)| m.kind == STASH_KIND);
        workspaces.push(WorkspaceUsage {
            path: first.wc_path.clone(),
            count: snaps.len() as u32,
            bytes: snaps.iter().map(|(_, m)| m.bytes).sum(),
            stash_count: stashes.len() as u32,
            stash_bytes: stashes.iter().map(|(_, m)| m.bytes).sum(),
        });
    }
    workspaces.sort_by(|a, b| a.path.cmp(&b.path));
    Usage {
        total_bytes: workspaces.iter().map(|w| w.bytes).sum(),
        total_count: workspaces.iter().map(|w| w.count).sum(),
        stash_bytes: workspaces.iter().map(|w| w.stash_bytes).sum(),
        stash_count: workspaces.iter().map(|w| w.stash_count).sum(),
        workspaces,
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ClearReport {
    pub removed: u32,
    pub freed_bytes: u64,
}

/// Delete every snapshot of every working copy. Stashes stay (they hold work the user put
/// aside; deleting one is its own action).
pub fn clear_all(config_dir: &Path) -> Result<ClearReport, SvnError> {
    let mut report = ClearReport { removed: 0, freed_bytes: 0 };
    for dir in wc_dirs(config_dir) {
        for (snapshot_dir, manifest) in manifests_in(&dir).into_iter().filter(|(_, m)| m.kind != STASH_KIND) {
            std::fs::remove_dir_all(&snapshot_dir)
                .map_err(|e| SvnError::CommandFailed(tr!("无法清理快照：{e}", e)))?;
            report.removed += 1;
            report.freed_bytes += manifest.bytes;
        }
        // Leftovers without a manifest, and the working copy's folder when nothing is left.
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = entry.path();
            if p.is_dir() && !p.join("manifest.json").exists() {
                let _ = std::fs::remove_dir_all(&p);
            }
        }
        let _ = std::fs::remove_dir(&dir);
    }
    let _ = std::fs::remove_dir(root_dir(config_dir));
    Ok(report)
}

pub fn delete_snapshot(config_dir: &Path, wc: &str, id: &str) -> Result<(), SvnError> {
    let (dir, _) = load(config_dir, wc, id)?;
    std::fs::remove_dir_all(&dir).map_err(|e| SvnError::CommandFailed(tr!("无法删除快照：{e}", e)))
}
