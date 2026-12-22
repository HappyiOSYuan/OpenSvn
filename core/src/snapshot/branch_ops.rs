// Switch and merge wrapped in snapshots, and their undo. OpenSvn original code.
//
// A switch stores the local changes it carries over plus the original URL and revision. A merge
// starts from a clean working copy, so its snapshot holds no files, only where it started and
// which paths `svn status` listed (so the untracked leftovers of an undo can be told apart).
// svn stays the authority: undo is `svn switch` back / `svn revert -R .` plus ordinary file removal.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::Serialize;

use super::capture::{self, norm};
use super::query::changed_later;
use super::restore::{apply, save_current, RestoreFileResult};
use super::{load, list_manifests, write_manifest, Env, FileEntry, MergeInfo, SwitchInfo};
use crate::svn::branches::{
    self as br, check_mergeable, conflict_count, label_of, merge_eligible, merge_message, merge_precheck, status_paths,
    ParsedMerge, SwitchResult,
};
use crate::svn::executor::{execute_svn, CancelHandle, SvnError};
use crate::svn::net::NetSession;
use crate::svn::operations::{self as ops, check_targets};
use crate::svn::types::SvnLogEntry;

/// A failure that may have left a snapshot behind (an interrupted switch / merge).
#[derive(Debug)]
pub struct Failed {
    pub error: SvnError,
    pub snapshot_id: Option<String>,
}

impl From<SvnError> for Failed {
    fn from(error: SvnError) -> Self {
        Failed { error, snapshot_id: None }
    }
}

fn has_conflicts_error(n: usize, doing: &str) -> SvnError {
    SvnError::HasConflicts(tr!("工作副本里有 {n} 个冲突还没解决，解决后才能{doing}", n, doing))
}

// ---- switch -----------------------------------------------------------------------

/// Switch the working copy to `url`. Local changes are stored first (kind `switch`) unless `skip`;
/// open conflicts refuse the switch (`has_conflicts`).
#[allow(clippy::too_many_arguments)]
pub async fn switch(
    env: &Env,
    wc: &str,
    url: &str,
    rev: Option<u64>,
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    on_line: impl FnMut(&str),
    skip: bool,
) -> Result<(SwitchResult, Option<String>), Failed> {
    let entries = ops::status(wc).await?;
    let conflicts = conflict_count(&entries);
    if conflicts > 0 {
        return Err(has_conflicts_error(conflicts, &tr!("切换")).into());
    }
    if skip {
        return Ok((br::switch(wc, url, rev, net, cancel, on_line).await?, None));
    }
    let before = ops::info(wc).await?;
    let planned = capture::plan_update(wc).await?;
    let local_changed = planned.iter().filter(|p| p.node == "file").count() as u32;
    let cap = capture::begin(env, wc, "switch", tr!("切换到 {name}", name = label_of(url)), planned).await?;
    let info = |to_rev: u64, incomplete: bool| SwitchInfo {
        from_url: before.url.clone(),
        from_rev: before.revision,
        to_url: url.trim_end_matches('/').to_string(),
        to_rev,
        local_changed,
        incomplete,
    };
    match br::switch(wc, url, rev, net, cancel, on_line).await {
        Ok(result) => {
            let id = capture::finish(env, wc, cap, |m| {
                m.base_rev = before.revision;
                m.switch = Some(info(result.revision, false));
                true
            });
            Ok((result, id))
        }
        Err(error) => {
            let moved = matches!(error, SvnError::Cancelled)
                || ops::info(wc).await.map(|i| i.url.trim_end_matches('/') != before.url.trim_end_matches('/')).unwrap_or(false);
            if moved {
                let id = capture::finish(env, wc, cap, |m| {
                    m.title = tr!("切换到 {name}（没有完成）", name = label_of(url));
                    m.switch = Some(info(0, true));
                    true
                });
                Err(Failed { error, snapshot_id: id })
            } else {
                capture::abandon(cap);
                Err(error.into())
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SwitchUndoResult {
    /// Working copy revision after switching back.
    pub revision: u64,
    pub files: Vec<RestoreFileResult>,
    pub restored: u32,
    /// Files changed after the switch that were left as they are.
    pub kept: u32,
    pub failed: u32,
    pub cancelled: bool,
    /// Conflicts the switch back produced.
    pub conflicts: Vec<String>,
    pub new_snapshot_id: Option<String>,
}

/// Switch back to the original URL and revision, then write the local changes of that time back.
/// A file changed after the switch is kept unless `choices[file]` is `overwrite` (its current
/// content is then stored as a snapshot first).
pub async fn switch_undo(
    env: &Env,
    wc: &str,
    id: &str,
    choices: &HashMap<String, String>,
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    on_line: impl FnMut(&str),
) -> Result<SwitchUndoResult, Failed> {
    let (dir, mut manifest) = load(&env.config_dir, wc, id)?;
    let Some(info) = manifest.switch.clone().filter(|_| manifest.kind == "switch") else {
        return Err(SvnError::Refused(tr!("这不是一条切换快照")).into());
    };
    if manifest.undone {
        return Err(SvnError::Refused(tr!("这次切换已经撤销过了")).into());
    }
    if list_manifests(&env.config_dir, wc).into_iter().find(|(_, m)| m.kind == "switch").map(|(_, m)| m.id).as_deref()
        != Some(id)
    {
        return Err(SvnError::Refused(tr!("只能撤销最近一次切换")).into());
    }
    let entries = ops::status(wc).await?;
    let conflicts = conflict_count(&entries);
    if conflicts > 0 {
        return Err(has_conflicts_error(conflicts, &tr!("撤销切换")).into());
    }
    let mut overwrite: Vec<String> = Vec::new();
    let mut kept: Vec<RestoreFileResult> = Vec::new();
    let mut todo: Vec<FileEntry> = Vec::new();
    for entry in &manifest.files {
        if changed_later(env, wc, entry) {
            let chosen = choices.get(&entry.path).or_else(|| choices.get(&format!("./{}", entry.path)));
            if chosen.map(String::as_str) != Some("overwrite") {
                kept.push(RestoreFileResult { path: entry.path.clone(), status: "kept", message: None });
                continue;
            }
            overwrite.push(entry.path.clone());
        }
        todo.push(entry.clone());
    }
    let new_snapshot_id = save_current(env, wc, &overwrite).await?;
    let back = br::switch(wc, &info.from_url, Some(info.from_rev), net, cancel, on_line).await?;
    let refuse: HashMap<String, String> =
        back.conflicts.iter().map(|c| (norm(c), tr!("撤销切换时这个文件出现冲突，没有写回"))).collect();
    let mut files = apply(wc, &dir, todo, &refuse, cancel).await;
    let cancelled = files.iter().any(|r| r.status == "cancelled");
    if !cancelled {
        manifest.undone = true;
        let _ = write_manifest(&dir, &manifest);
    }
    files.extend(kept);
    let count = |s: &str| files.iter().filter(|f| f.status == s).count() as u32;
    Ok(SwitchUndoResult {
        revision: back.revision,
        restored: count("restored"),
        kept: count("kept"),
        failed: count("failed"),
        cancelled,
        conflicts: back.conflicts,
        files,
        new_snapshot_id,
    })
}

// ---- merge ------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct MergeOutcome {
    pub parsed: ParsedMerge,
    pub snapshot_id: Option<String>,
    pub suggested_message: String,
}

/// Merge `source_url` (all eligible revisions, or `revs` with `-c`) into the working copy. The
/// working copy must be clean and single-revision (`not_clean`, `mixed_revisions` otherwise). A
/// `merge` snapshot is always stored. An interrupted merge keeps the snapshot and reports it in
/// [`Failed`].
pub async fn merge(
    env: &Env,
    wc: &str,
    source_url: &str,
    revs: &[u64],
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    on_line: impl FnMut(&str),
) -> Result<MergeOutcome, Failed> {
    check_mergeable(&merge_precheck(wc).await?)?;
    let before = ops::info(wc).await?;
    let status_before: Vec<String> = status_paths(wc).await?.iter().map(|p| norm(p)).collect();
    // The revisions the commit message lists; a lookup that fails only costs the list.
    let eligible = merge_eligible(wc, source_url, net).await.unwrap_or_default();
    let listed: Vec<SvnLogEntry> = if revs.is_empty() {
        eligible
    } else {
        revs.iter()
            .map(|r| {
                eligible.iter().find(|e| e.revision == *r).cloned().unwrap_or(SvnLogEntry {
                    revision: *r,
                    author: String::new(),
                    date: String::new(),
                    message: String::new(),
                    changed_paths: Vec::new(),
                })
            })
            .collect()
    };
    let info = |incomplete: bool| MergeInfo {
        source_url: source_url.trim_end_matches('/').to_string(),
        revs: revs.to_vec(),
        base_url: before.url.clone(),
        base_rev: before.revision,
        status_before: status_before.clone(),
        incomplete,
        targets: Vec::new(),
    };
    let cap = capture::begin(env, wc, "merge", tr!("合并 {name} 前", name = label_of(source_url)), Vec::new()).await?;
    match br::merge_run(wc, source_url, revs, net, cancel, on_line).await {
        Ok(parsed) => {
            let id = capture::finish(env, wc, cap, |m| {
                m.merge = Some(info(false));
                true
            });
            Ok(MergeOutcome { parsed, snapshot_id: id, suggested_message: merge_message(source_url, &listed) })
        }
        Err(error) => {
            // Something already merged stays in the working copy: keep the way back.
            let touched = matches!(error, SvnError::Cancelled)
                || ops::status(wc).await.map(|e| e.iter().any(|s| s.status_code != "unversioned")).unwrap_or(true);
            if touched {
                let id = capture::finish(env, wc, cap, |m| {
                    m.title = tr!("合并 {name} 前（没有完成）", name = label_of(source_url));
                    m.merge = Some(info(true));
                    true
                });
                Err(Failed { error, snapshot_id: id })
            } else {
                capture::abandon(cap);
                Err(error.into())
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MergeUndoResult {
    /// Items that had changes before the revert.
    pub reverted: u32,
    /// Untracked files and directories the merge left behind that were deleted.
    pub removed: Vec<String>,
    /// Leftovers that could not be deleted, with the reason.
    pub failed: Vec<String>,
    /// The state before the undo, stored so changes made after the merge can be found again.
    pub new_snapshot_id: Option<String>,
    /// No local change is left.
    pub clean: bool,
}

/// `svn revert -R .` and delete what the merge added (untracked now, absent from the status the
/// snapshot recorded). What is in the working copy now is stored as a snapshot first.
pub async fn merge_undo(env: &Env, wc: &str, id: &str) -> Result<MergeUndoResult, SvnError> {
    let (dir, mut manifest) = load(&env.config_dir, wc, id)?;
    let Some(info) = manifest.merge.clone().filter(|_| matches!(manifest.kind.as_str(), "merge" | "revert_commit")) else {
        return Err(SvnError::Refused(tr!("这不是一条合并或撤销提交的快照")));
    };
    if manifest.undone {
        return Err(SvnError::Refused(tr!("这次操作已经退回过了")));
    }
    let planned = capture::plan_all_changes(wc).await?;
    let reverted = planned.len() as u32;
    let new_snapshot_id = if planned.is_empty() {
        None
    } else {
        let cap = capture::begin(env, wc, "restore", tr!("撤销合并前的当前内容"), planned).await?;
        capture::finish(env, wc, cap, |_| true)
    };
    execute_svn(&["revert", "-R", "--", "."], Some(wc)).await?;
    let known: HashSet<String> = info.status_before.iter().cloned().collect();
    let mut removed = Vec::new();
    let mut failed = Vec::new();
    for entry in ops::status(wc).await? {
        let path = norm(&entry.path);
        if entry.status_code != "unversioned" || known.contains(&path) || check_targets(std::slice::from_ref(&path)).is_err() {
            continue;
        }
        let full = Path::new(wc).join(&path);
        let outcome = if full.is_dir() { std::fs::remove_dir_all(&full) } else { std::fs::remove_file(&full) };
        match outcome {
            Ok(()) => removed.push(path),
            Err(e) => failed.push(tr!("{path}：{e}", path, e)),
        }
    }
    let left = ops::status(wc).await?;
    let clean = !left.iter().any(|e| !matches!(e.status_code.as_str(), "normal" | "unversioned" | "ignored" | "none" | "external"))
        && !left.iter().any(|e| e.conflict_kind.is_some())
        && failed.is_empty();
    manifest.undone = true;
    let _ = write_manifest(&dir, &manifest);
    Ok(MergeUndoResult { reverted, removed, failed, new_snapshot_id, clean })
}
