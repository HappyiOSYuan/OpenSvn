// The operations that lose local content, each wrapped in a snapshot of what they would lose.
// A snapshot that cannot be written stops the operation (`SvnError::SnapshotFailed`); with
// `skip` set the operation runs without one.

use std::future::Future;
use std::path::Path;

use super::capture::{self, count_files, Planned};
use super::{Env, Manifest, UpdateInfo};
use crate::svn::conflict::{self, ResolveChoice, ResolveResult, TreeResolveResult};
use crate::svn::executor::{CancelHandle, SvnError};
use crate::svn::net::NetSession;
use crate::svn::operations::{self as ops, check_targets, UpdateResult};

/// Snapshot `planned`, run `op`, then keep or drop the snapshot. Nothing planned means
/// nothing to lose: `op` just runs, unless `always` (update keeps one for the undo).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_protected<T>(
    env: &Env,
    wc: &str,
    kind: &str,
    title: String,
    planned: Vec<Planned>,
    always: bool,
    op: impl Future<Output = Result<T, SvnError>>,
    adjust: impl FnOnce(&T, &mut Manifest) -> bool,
) -> Result<(T, Option<String>), SvnError> {
    if planned.is_empty() && !always {
        return Ok((op.await?, None));
    }
    let cap = capture::begin(env, wc, kind, title, planned).await?;
    match op.await {
        Ok(value) => {
            let id = capture::finish(env, wc, cap, |m| adjust(&value, m));
            Ok((value, id))
        }
        Err(e) => {
            capture::finish_failed(env, wc, cap);
            Err(e)
        }
    }
}

pub async fn revert(env: &Env, wc: &str, files: &[String], skip: bool) -> Result<Option<String>, SvnError> {
    check_targets(files)?;
    if skip {
        ops::revert(wc, files).await?;
        return Ok(None);
    }
    let planned = capture::plan_revert(wc, files).await?;
    let title = format!("还原 {} 个文件", count_files(&planned));
    let (_, id) = run_protected(env, wc, "revert", title, planned, false, ops::revert(wc, files), |_, _| true).await?;
    Ok(id)
}

pub async fn delete_unversioned_with(
    env: &Env,
    wc: &str,
    files: &[String],
    remove: impl Fn(&Path) -> Result<(), String>,
    skip: bool,
) -> Result<Option<String>, SvnError> {
    check_targets(files)?;
    if skip {
        ops::delete_unversioned_with(wc, files, remove).await?;
        return Ok(None);
    }
    let planned = capture::plan_unversioned(wc, files);
    let title = format!("删除 {} 个未跟踪文件", count_files(&planned));
    let (_, id) = run_protected(
        env,
        wc,
        "delete_unversioned",
        title,
        planned,
        false,
        ops::delete_unversioned_with(wc, files, remove),
        |_, _| true,
    )
    .await?;
    Ok(id)
}

pub async fn delete_unversioned(env: &Env, wc: &str, files: &[String], skip: bool) -> Result<Option<String>, SvnError> {
    delete_unversioned_with(env, wc, files, |p| trash::delete(p).map_err(|e| e.to_string()), skip).await
}

fn accept_title(accept: &str) -> Option<&'static str> {
    match accept {
        "mine-full" => Some("整个文件用我的"),
        "theirs-full" => Some("整个文件用服务器的"),
        "base" => Some("整个文件回到基础版本"),
        "mine-conflict" => Some("冲突块全用我的"),
        "theirs-conflict" => Some("冲突块全用服务器的"),
        _ => None,
    }
}

pub async fn resolve_with(
    env: &Env,
    wc: &str,
    files: &[String],
    accept: &str,
    trash: impl Fn(&Path) -> Result<(), String>,
    skip: bool,
) -> Result<(ResolveResult, Option<String>), SvnError> {
    check_targets(files)?;
    let Some(title) = accept_title(accept).filter(|_| !skip) else {
        return Ok((conflict::resolve_with(wc, files, accept, trash).await?, None));
    };
    let planned = capture::plan_conflicted(wc, files).await?;
    run_protected(
        env,
        wc,
        "conflict",
        title.to_string(),
        planned,
        false,
        conflict::resolve_with(wc, files, accept, trash),
        |_, _| true,
    )
    .await
}

pub async fn resolve(
    env: &Env,
    wc: &str,
    files: &[String],
    accept: &str,
    skip: bool,
) -> Result<(ResolveResult, Option<String>), SvnError> {
    resolve_with(env, wc, files, accept, |p| trash::delete(p).map_err(|e| e.to_string()), skip).await
}

pub async fn resolve_blocks(
    env: &Env,
    wc: &str,
    file: &str,
    fingerprint: &str,
    choices: &[ResolveChoice],
    skip: bool,
) -> Result<Option<String>, SvnError> {
    check_targets(&[file.to_string()])?;
    if skip {
        conflict::resolve_blocks(wc, file, fingerprint, choices).await?;
        return Ok(None);
    }
    let all = |side: &str| !choices.is_empty() && choices.iter().all(|c| c.choice == side);
    let title = if all("mine") {
        "冲突块全用我的"
    } else if all("theirs") {
        "冲突块全用服务器的"
    } else {
        "逐块选择后保存"
    };
    let planned = capture::plan_conflicted(wc, &[file.to_string()]).await?;
    let (_, id) = run_protected(
        env,
        wc,
        "conflict",
        title.to_string(),
        planned,
        false,
        conflict::resolve_blocks(wc, file, fingerprint, choices),
        |_, _| true,
    )
    .await?;
    Ok(id)
}

pub async fn resolve_tree_with(
    env: &Env,
    wc: &str,
    file: &str,
    choice: &str,
    trash: impl Fn(&Path) -> Result<(), String>,
    skip: bool,
) -> Result<(TreeResolveResult, Option<String>), SvnError> {
    check_targets(&[file.to_string()])?;
    let title = match choice {
        "accept_delete" => Some("接受服务器的删除"),
        "use_theirs" => Some("改用服务器新增的文件"),
        _ => None,
    };
    let Some(title) = title.filter(|_| !skip) else {
        return Ok((conflict::resolve_tree_with(wc, file, choice, trash).await?, None));
    };
    let planned = capture::plan_conflicted(wc, &[file.to_string()]).await?;
    run_protected(
        env,
        wc,
        "tree_conflict",
        title.to_string(),
        planned,
        false,
        conflict::resolve_tree_with(wc, file, choice, trash),
        |_, _| true,
    )
    .await
}

pub async fn resolve_tree(
    env: &Env,
    wc: &str,
    file: &str,
    choice: &str,
    skip: bool,
) -> Result<(TreeResolveResult, Option<String>), SvnError> {
    resolve_tree_with(env, wc, file, choice, |p| trash::delete(p).map_err(|e| e.to_string()), skip).await
}

/// `svn update` of the whole working copy. Every file with local changes is stored first; the
/// snapshot is kept when the update changed anything, so it can be undone.
pub async fn update(
    env: &Env,
    wc: &str,
    revision: Option<u64>,
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    on_line: impl FnMut(&str),
    skip: bool,
) -> Result<(UpdateResult, Option<String>), SvnError> {
    if skip {
        return Ok((ops::update(wc, revision, net, cancel, on_line).await?, None));
    }
    let planned = capture::plan_update(wc).await?;
    let local_changed = planned.iter().filter(|p| p.node == "file").count() as u32;
    run_protected(
        env,
        wc,
        "update",
        "更新".to_string(),
        planned,
        true,
        ops::update(wc, revision, net, cancel, on_line),
        |result, manifest| {
            // The revision before the update (the newest the changed files were at).
            let from_rev = manifest.base_rev;
            if result.changed == 0 && result.revision == from_rev {
                return false;
            }
            manifest.title = format!("更新到 r{}", result.revision);
            manifest.update = Some(UpdateInfo {
                from_rev,
                to_rev: result.revision,
                targets: vec![".".to_string()],
                local_changed,
            });
            true
        },
    )
    .await
}
