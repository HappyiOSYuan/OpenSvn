// Reading snapshots: the list, one snapshot's files, and the diff previews.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;
use similar::{ChangeTag, TextDiff};

use super::capture::{file_state, proplist};
use super::{list_manifests, load, Env, FileEntry, FileOpInfo, Manifest, MergeInfo, PatchInfo, SwitchInfo, UpdateInfo, ABSENT};
use crate::svn::diff::{DiffFile, DiffLine, Hunk, PropChange};
use crate::svn::executor::{execute_svn, SvnError};
use crate::svn::operations::{self as ops, normalize_diff_target, DIFF_SIZE_LIMIT};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SnapshotSummary {
    pub id: String,
    /// `revert`, `delete_unversioned`, `conflict`, `tree_conflict`, `update`, `move`, `delete`,
    /// `ignore`, `prop`, `restore`, `revert_commit`, `restore_rev`, `hunk`, `patch` or `extmerge`.
    pub kind: String,
    pub title: String,
    /// Unix time in milliseconds.
    pub created_at: u64,
    pub base_rev: u64,
    pub files_count: u32,
    pub bytes: u64,
    pub changed_later_count: u32,
    /// Files whose content was too big to store.
    pub unsaved_count: u32,
    /// True only for the newest update / switch / merge snapshot (of its kind) that was not undone yet.
    pub undoable: bool,
    pub undone: bool,
    /// Paths of the files, for filtering by name.
    pub paths: Vec<String>,
    pub update: Option<UpdateInfo>,
    pub switch: Option<SwitchInfo>,
    pub merge: Option<MergeInfo>,
    pub file_op: Option<FileOpInfo>,
    pub patch: Option<PatchInfo>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CurrentStats {
    pub added: u32,
    pub removed: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FileDetail {
    pub path: String,
    /// `file` or `dir`.
    pub node: String,
    pub status_before: String,
    pub history: bool,
    /// What a restore does: `write`, `write_add`, `write_untracked`, `write_mine`,
    /// `write_replace`, `delete`, `props` or `mkdir_add`.
    pub restore_action: String,
    pub size: u64,
    pub stored: bool,
    pub changed_later: bool,
    /// Modification time of the current file (ms since epoch) when it changed later; None otherwise.
    pub changed_at: Option<i64>,
    /// The file is on disk now.
    pub exists_now: bool,
    /// Current change against the base (only for files changed later).
    pub current_stats: Option<CurrentStats>,
    /// The item's properties are part of the snapshot.
    pub has_props: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SnapshotDetail {
    #[serde(flatten)]
    pub summary: SnapshotSummary,
    pub files: Vec<FileDetail>,
}

/// Does the file on disk differ from what the operation left behind?
pub fn changed_later(env: &Env, wc: &str, entry: &FileEntry) -> bool {
    if entry.node != "file" || !entry.stored {
        return false;
    }
    // A properties-only snapshot (kinds `prop`, `ignore`) keeps no content to overwrite.
    if entry.index.is_none() && entry.props.is_some() && entry.status_before == "normal" {
        return false;
    }
    if entry.sha_after.is_none() && entry.size_after.is_none() {
        return false;
    }
    let current = file_state(&Path::new(wc).join(&entry.path), env.max_file_bytes);
    if entry.sha_after.as_deref() == Some(ABSENT) {
        return current.is_some();
    }
    let Some((size, sha)) = current else { return true };
    if entry.size_after.is_some_and(|s| s != size) {
        return true;
    }
    match (entry.sha_after.as_deref(), sha.as_deref()) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    }
}

pub fn restore_action(entry: &FileEntry) -> &'static str {
    if entry.node == "dir" {
        return match entry.status_before.as_str() {
            "added" | "replaced" => "mkdir_add",
            "deleted" => "delete",
            _ => "props",
        };
    }
    match entry.status_before.as_str() {
        "added" => "write_add",
        "deleted" => "delete",
        "unversioned" => "write_untracked",
        "conflicted" => "write_mine",
        "replaced" => "write_replace",
        _ => "write",
    }
}

fn summarize(env: &Env, wc: &str, manifest: &Manifest, newest_update: Option<&str>) -> SnapshotSummary {
    let newest_of = |kind: &str| -> bool {
        list_manifests(&env.config_dir, wc).into_iter().find(|(_, m)| m.kind == kind).is_some_and(|(_, m)| m.id == manifest.id)
    };
    SnapshotSummary {
        id: manifest.id.clone(),
        kind: manifest.kind.clone(),
        title: manifest.title.clone(),
        created_at: manifest.created_at,
        base_rev: manifest.base_rev,
        files_count: manifest.files.len() as u32,
        bytes: manifest.bytes,
        changed_later_count: manifest.files.iter().filter(|e| changed_later(env, wc, e)).count() as u32,
        unsaved_count: manifest.files.iter().filter(|e| !e.stored).count() as u32,
        undoable: !manifest.undone
            && match manifest.kind.as_str() {
                "update" => newest_update == Some(manifest.id.as_str()),
                "switch" | "merge" | "revert_commit" | "restore_rev" => newest_of(&manifest.kind),
                "move" | "delete" | "copy" => manifest.file_op.is_some(),
                "patch" => manifest.patch.is_some(),
                _ => false,
            },
        undone: manifest.undone,
        paths: manifest.files.iter().map(|e| e.path.clone()).collect(),
        update: manifest.update.clone(),
        switch: manifest.switch.clone(),
        merge: manifest.merge.clone(),
        file_op: manifest.file_op.clone(),
        patch: manifest.patch.clone(),
    }
}

/// The id of the working copy's newest update snapshot.
pub fn newest_update_id(env: &Env, wc: &str) -> Option<String> {
    list_manifests(&env.config_dir, wc)
        .into_iter()
        .find(|(_, m)| m.kind == "update")
        .map(|(_, m)| m.id)
}

/// The working copy's snapshots, newest first.
pub fn list(env: &Env, wc: &str) -> Vec<SnapshotSummary> {
    let all: Vec<_> = list_manifests(&env.config_dir, wc).into_iter().filter(|(_, m)| m.kind != super::STASH_KIND).collect();
    let newest = all.iter().find(|(_, m)| m.kind == "update").map(|(_, m)| m.id.clone());
    all.iter().map(|(_, m)| summarize(env, wc, m, newest.as_deref())).collect()
}

pub(crate) async fn current_stats(wc: &str, entry: &FileEntry) -> Option<CurrentStats> {
    if matches!(entry.status_before.as_str(), "unversioned") {
        return None;
    }
    let d = ops::diff(wc, &entry.path, None, false).await.ok()?;
    Some(CurrentStats { added: d.added, removed: d.removed })
}

pub(crate) fn modified_ms(full: &Path) -> Option<i64> {
    let t = std::fs::metadata(full).ok()?.modified().ok()?;
    let d = t.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(d.as_millis()).ok()
}

pub async fn detail(env: &Env, wc: &str, id: &str) -> Result<SnapshotDetail, SvnError> {
    let (_, manifest) = load(&env.config_dir, wc, id)?;
    let newest = newest_update_id(env, wc);
    let summary = summarize(env, wc, &manifest, newest.as_deref());
    let mut files = Vec::new();
    for entry in &manifest.files {
        let later = changed_later(env, wc, entry);
        let full = Path::new(wc).join(&entry.path);
        files.push(FileDetail {
            path: entry.path.clone(),
            node: entry.node.clone(),
            status_before: entry.status_before.clone(),
            history: entry.history,
            restore_action: restore_action(entry).to_string(),
            size: entry.size,
            stored: entry.stored,
            changed_later: later,
            changed_at: if later { modified_ms(&full) } else { None },
            exists_now: full.exists(),
            current_stats: if later { current_stats(wc, entry).await } else { None },
            has_props: entry.props.is_some(),
        });
    }
    Ok(SnapshotDetail { summary, files })
}

// ---- preview -----------------------------------------------------------------

fn looks_binary(data: &[u8]) -> bool {
    data.iter().take(8000).any(|&b| b == 0)
}

fn trim_eol(line: &str) -> String {
    line.strip_suffix('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).unwrap_or(line).to_string()
}

/// A unified diff of `old` -> `new` in the structure `svn_diff` returns.
pub fn text_diff(path: &str, old: &str, new: &str) -> DiffFile {
    let diff = TextDiff::from_lines(old, new);
    let mut file = DiffFile::empty(path);
    for group in diff.grouped_ops(3) {
        let (Some(first), Some(last)) = (group.first(), group.last()) else { continue };
        let old_len = last.old_range().end - first.old_range().start;
        let new_len = last.new_range().end - first.new_range().start;
        let old_start = if old_len == 0 { first.old_range().start } else { first.old_range().start + 1 };
        let new_start = if new_len == 0 { first.new_range().start } else { first.new_range().start + 1 };
        let mut lines = Vec::new();
        for op in &group {
            for change in diff.iter_changes(op) {
                let text = trim_eol(change.value());
                let (kind, old_no, new_no) = match change.tag() {
                    ChangeTag::Equal => {
                        ("ctx", change.old_index().map(|i| i as u32 + 1), change.new_index().map(|i| i as u32 + 1))
                    }
                    ChangeTag::Delete => {
                        file.removed += 1;
                        ("del", change.old_index().map(|i| i as u32 + 1), None)
                    }
                    ChangeTag::Insert => {
                        file.added += 1;
                        ("add", None, change.new_index().map(|i| i as u32 + 1))
                    }
                };
                lines.push(DiffLine { kind, old_no, new_no, text, cr: false });
            }
        }
        file.hunks.push(Hunk {
            header: format!("@@ -{old_start},{old_len} +{new_start},{new_len} @@"),
            old_start: old_start as u32,
            old_len: old_len as u32,
            new_start: new_start as u32,
            new_len: new_len as u32,
            lines,
        });
    }
    file
}

fn prop_changes(old: &BTreeMap<String, String>, new: &BTreeMap<String, String>) -> Vec<PropChange> {
    let mut out = Vec::new();
    for (name, value) in new {
        match old.get(name) {
            None => out.push(PropChange { name: name.clone(), action: "added", old: None, new: Some(value.clone()) }),
            Some(o) if o != value => out.push(PropChange {
                name: name.clone(),
                action: "modified",
                old: Some(o.clone()),
                new: Some(value.clone()),
            }),
            _ => {}
        }
    }
    for (name, value) in old {
        if !new.contains_key(name) {
            out.push(PropChange { name: name.clone(), action: "deleted", old: Some(value.clone()), new: None });
        }
    }
    out
}

/// `mode` is `then` (the snapshot's content against the base revision of that time) or
/// `current` (the current file against the snapshot's content: what a restore would change).
pub async fn preview(env: &Env, wc: &str, id: &str, file: &str, mode: &str) -> Result<DiffFile, SvnError> {
    if !matches!(mode, "then" | "current") {
        return Err(SvnError::InvalidArguments(tr!("未知的预览方式：{mode}", mode)));
    }
    let (dir, manifest) = load(&env.config_dir, wc, id)?;
    let wanted = super::capture::norm(file);
    let entry = manifest
        .files
        .iter()
        .find(|e| e.path == wanted)
        .ok_or_else(|| SvnError::Refused(tr!("快照里没有 {file}", file)))?;
    if !entry.stored {
        return Err(SvnError::Refused(tr!("这个文件没有存快照")));
    }
    let snapshot: Vec<u8> = match entry.index {
        Some(i) => std::fs::read(dir.join("files").join(i.to_string()))
            .map_err(|e| SvnError::CommandFailed(tr!("无法读取快照内容：{e}", e)))?,
        None => Vec::new(),
    };
    let full = Path::new(wc).join(&entry.path);
    let current: Vec<u8> = if mode == "current" { std::fs::read(&full).unwrap_or_default() } else { Vec::new() };
    let mut result = DiffFile::empty(&entry.path);
    if looks_binary(&snapshot) || looks_binary(&current) {
        result.binary = true;
        return Ok(result);
    }
    let biggest = snapshot.len().max(current.len()) as u64;
    if biggest > DIFF_SIZE_LIMIT {
        result.too_large = Some(biggest);
        return Ok(result);
    }
    let snapshot_text = String::from_utf8_lossy(&snapshot).into_owned();
    let (old_text, old_props) = if mode == "current" {
        (String::from_utf8_lossy(&current).into_owned(), proplist(wc, &entry.path, None).await)
    } else {
        let rev = entry.base_rev.unwrap_or(manifest.base_rev).to_string();
        let tracked_before = !matches!(entry.status_before.as_str(), "unversioned" | "added");
        let base = if tracked_before {
            let target = normalize_diff_target(&entry.path);
            execute_svn(&["cat", "-r", rev.as_str(), "--", target.as_str()], Some(wc)).await.unwrap_or_default()
        } else {
            String::new()
        };
        let props =
            if tracked_before { proplist(wc, &entry.path, Some(rev.as_str())).await } else { BTreeMap::new() };
        (base, props)
    };
    let mut diff = text_diff(&entry.path, &old_text, &snapshot_text);
    if let Some(props) = &entry.props {
        diff.props = prop_changes(&old_props, props);
    }
    Ok(diff)
}
