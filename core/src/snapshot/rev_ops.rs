// Revert commits and restore to a revision, wrapped in snapshots, and the undo of a restore.
// OpenSvn original code.
//
// Reverting a commit starts from a clean working copy, so its snapshot (kind `revert_commit`)
// holds no files, only where it started; its undo is `merge_undo`. Restoring (kind `restore_rev`)
// stores the local content it overwrites; its undo reverts the restored path, deletes what the
// restore left behind and writes the stored content back.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::Serialize;

use super::branch_ops::Failed;
use super::capture::{self, norm};
use super::restore::{apply, RestoreFileResult};
use super::{load, write_manifest, Env, MergeInfo};
use crate::svn::branches::{status_paths, ParsedMerge};
use crate::svn::executor::{execute_svn, CancelHandle, SvnError};
use crate::svn::net::NetSession;
use crate::svn::operations::{self as ops, check_targets};
use crate::svn::rev_ops::{
    self as rv, check_dir_restorable, check_file_restorable, check_revertable, newest_first, revert_merge, revert_message,
    RestoreAction, RestoreOptions, RestoreRun,
};

fn label(revisions: &[u64]) -> String {
    crate::i18n::list(&revisions.iter().map(|r| format!("r{r}")).collect::<Vec<_>>())
}

#[derive(Debug, Clone)]
pub struct RevertOutcome {
    pub parsed: ParsedMerge,
    pub snapshot_id: Option<String>,
    pub suggested_message: String,
}

/// Reverse-merge `revisions` (newest first) into the working copy. The working copy must be
/// clean and single-revision and hold every revision (`not_in_working_copy`, `not_clean`,
/// `mixed_revisions`). A `revert_commit` snapshot is always stored, also when the merge was
/// interrupted (reported in [`Failed`]).
pub async fn revert_commits(
    env: &Env,
    wc: &str,
    revisions: &[u64],
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    on_line: impl FnMut(&str),
) -> Result<RevertOutcome, Failed> {
    let revs = newest_first(revisions);
    let check = rv::revert_precheck(wc, &revs, net).await?;
    check_revertable(&check)?;
    let before = ops::info(wc).await?;
    let status_before: Vec<String> = status_paths(wc).await?.iter().map(|p| norm(p)).collect();
    let commits: Vec<(u64, String)> = check.revisions.iter().map(|r| (r.revision, r.summary.clone())).collect();
    let info = |incomplete: bool| MergeInfo {
        source_url: before.url.clone(),
        revs: revs.clone(),
        base_url: before.url.clone(),
        base_rev: before.revision,
        status_before: status_before.clone(),
        incomplete,
        targets: Vec::new(),
    };
    let cap = capture::begin(env, wc, "revert_commit", tr!("撤销 {name} 前", name = label(&revs)), Vec::new()).await?;
    match revert_merge(wc, &before.url, &revs, false, net, cancel, on_line).await {
        Ok(parsed) => {
            let id = capture::finish(env, wc, cap, |m| {
                m.merge = Some(info(false));
                true
            });
            Ok(RevertOutcome { parsed, snapshot_id: id, suggested_message: revert_message(&commits) })
        }
        Err(error) => {
            let touched = matches!(error, SvnError::Cancelled)
                || ops::status(wc).await.map(|e| e.iter().any(|s| s.status_code != "unversioned")).unwrap_or(true);
            if touched {
                let id = capture::finish(env, wc, cap, |m| {
                    m.title = tr!("撤销 {name} 前（没有完成）", name = label(&revs));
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

// ---- restore ------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct RestoreOutcome {
    pub options: RestoreOptions,
    pub action: RestoreAction,
    pub run: RestoreRun,
    pub snapshot_id: Option<String>,
}

fn short_name(path: &str) -> String {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path).to_string()
}

/// Restore `target` to what it was at `revision`; see [`rv::plan_restore`] for the modes. A
/// `restore_rev` snapshot is always stored (with the local content a file restore overwrites).
#[allow(clippy::too_many_arguments)]
pub async fn restore_to_revision(
    env: &Env,
    wc: &str,
    target: &str,
    revision: u64,
    mode: &str,
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    on_line: impl FnMut(&str),
) -> Result<RestoreOutcome, Failed> {
    let (options, action) = rv::plan_restore(wc, target, revision, mode, net).await?;
    let dest = action.dest().to_string();
    check_targets(std::slice::from_ref(&dest))?;
    let entries = ops::status(wc).await?;
    match &action {
        RestoreAction::MergeDir { .. } => check_dir_restorable(wc, &dest).await?,
        RestoreAction::Export { .. } => check_file_restorable(&entries, &dest)?,
        RestoreAction::Copy { .. } => {}
    }
    let before = ops::info(wc).await?;
    let status_before: Vec<String> = entries.iter().map(|e| norm(&e.path)).collect();
    // The file an export overwrites: its content now (with or without local changes).
    let planned = match &action {
        RestoreAction::Export { .. } if Path::new(wc).join(&dest).is_file() => capture::plan_current(wc, std::slice::from_ref(&dest)).await?,
        _ => Vec::new(),
    };
    let title = tr!("恢复 {name} 到 r{revision} 前", name = short_name(&dest), revision);
    let cap = capture::begin(env, wc, "restore_rev", title.clone(), planned).await?;
    let info = |incomplete: bool| MergeInfo {
        source_url: match &action {
            RestoreAction::Export { source, .. } | RestoreAction::Copy { source, .. } | RestoreAction::MergeDir { source, .. } => {
                source.clone()
            }
        },
        revs: vec![revision],
        base_url: before.url.clone(),
        base_rev: before.revision,
        status_before: status_before.clone(),
        incomplete,
        targets: vec![dest.clone()],
    };
    match rv::run_restore(wc, &action, revision, net, cancel, on_line).await {
        Ok(run) => {
            let id = capture::finish(env, wc, cap, |m| {
                m.merge = Some(info(false));
                true
            });
            Ok(RestoreOutcome { options, action, run, snapshot_id: id })
        }
        Err(error) => {
            let touched = matches!(error, SvnError::Cancelled)
                || ops::status(wc)
                    .await
                    .map(|e| e.iter().any(|s| norm(&s.path).starts_with(&norm(&dest)) && s.status_code != "unversioned"))
                    .unwrap_or(true);
            if touched {
                let id = capture::finish(env, wc, cap, |m| {
                    m.title = tr!("{title}（没有完成）", title);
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
pub struct RestoreUndoResult {
    /// The restored paths that were reverted.
    pub reverted: Vec<String>,
    /// Untracked files and directories the restore left behind that were deleted.
    pub removed: Vec<String>,
    pub failed: Vec<String>,
    /// Local content that was there before the restore, written back.
    pub files: Vec<RestoreFileResult>,
    /// The state before the undo, stored so later changes can be found again.
    pub new_snapshot_id: Option<String>,
}

fn inside(path: &str, target: &str) -> bool {
    path == target || path.strip_prefix(target).is_some_and(|rest| rest.starts_with('/'))
}

/// Undo a `restore_rev` snapshot: `svn revert -R <path>`, delete what the restore left, and put
/// the local content of that time back.
pub async fn restore_undo(env: &Env, wc: &str, id: &str) -> Result<RestoreUndoResult, SvnError> {
    let (dir, mut manifest) = load(&env.config_dir, wc, id)?;
    let Some(info) = manifest.merge.clone().filter(|_| manifest.kind == "restore_rev") else {
        return Err(SvnError::Refused(tr!("这不是一条恢复到旧版本的快照")));
    };
    if manifest.undone {
        return Err(SvnError::Refused(tr!("这次恢复已经退回过了")));
    }
    let targets: Vec<String> = info.targets.iter().map(|t| norm(t)).collect();
    if targets.is_empty() {
        return Err(SvnError::Refused(tr!("这条快照没有记录恢复了哪些路径")));
    }
    // What is there now, in case something was changed after the restore.
    let planned: Vec<_> = capture::plan_all_changes(wc)
        .await?
        .into_iter()
        .filter(|p| targets.iter().any(|t| inside(&p.path, t)))
        .collect();
    let new_snapshot_id = if planned.is_empty() {
        None
    } else {
        let cap = capture::begin(env, wc, "restore", tr!("退回恢复前的当前内容"), planned).await?;
        capture::finish(env, wc, cap, |_| true)
    };
    let mut reverted = Vec::new();
    let mut failed = Vec::new();
    for target in &targets {
        match execute_svn(&["revert", "-R", "--", target.as_str()], Some(wc)).await {
            Ok(_) => reverted.push(target.clone()),
            Err(e) => failed.push(tr!("{target}：{e}", target, e)),
        }
    }
    let known: HashSet<String> = info.status_before.iter().cloned().collect();
    let mut removed = Vec::new();
    for entry in ops::status(wc).await? {
        let path = norm(&entry.path);
        if entry.status_code != "unversioned"
            || known.contains(&path)
            || !targets.iter().any(|t| inside(&path, t))
            || check_targets(std::slice::from_ref(&path)).is_err()
        {
            continue;
        }
        let full = Path::new(wc).join(&path);
        let outcome = if full.is_dir() { std::fs::remove_dir_all(&full) } else { std::fs::remove_file(&full) };
        match outcome {
            Ok(()) => removed.push(path),
            Err(e) => failed.push(tr!("{path}：{e}", path, e)),
        }
    }
    let files = apply(wc, &dir, manifest.files.clone(), &HashMap::new(), None).await;
    manifest.undone = true;
    let _ = write_manifest(&dir, &manifest);
    Ok(RestoreUndoResult { reverted, removed, failed, files, new_snapshot_id })
}
