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
use crate::svn::preflight::{self, ChoiceNote, UpdateChoicesResult};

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
    let title = tr!("还原 {n} 个文件", n = count_files(&planned));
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
    let title = tr!("删除 {n} 个未跟踪文件", n = count_files(&planned));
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

fn accept_title(accept: &str) -> Option<String> {
    match accept {
        "mine-full" => Some(tr!("整个文件用我的")),
        "theirs-full" => Some(tr!("整个文件用服务器的")),
        "base" => Some(tr!("整个文件回到基础版本")),
        "mine-conflict" => Some(tr!("冲突块全用我的")),
        "theirs-conflict" => Some(tr!("冲突块全用服务器的")),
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
        title,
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
        tr!("冲突块全用我的")
    } else if all("theirs") {
        tr!("冲突块全用服务器的")
    } else {
        tr!("逐块选择后保存")
    };
    let planned = capture::plan_conflicted(wc, &[file.to_string()]).await?;
    let (_, id) = run_protected(
        env,
        wc,
        "conflict",
        title,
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
        "accept_delete" => Some(tr!("接受服务器的删除")),
        "use_theirs" => Some(tr!("改用服务器新增的文件")),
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
        title,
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
        tr!("更新"),
        planned,
        true,
        ops::update(wc, revision, net, cancel, on_line),
        |result, manifest| {
            // The revision before the update (the newest the changed files were at).
            let from_rev = manifest.base_rev;
            if result.changed == 0 && result.revision == from_rev {
                return false;
            }
            manifest.title = tr!("更新到 r{revision}", revision = result.revision);
            manifest.update = Some(UpdateInfo {
                from_rev,
                to_rev: result.revision,
                targets: vec![".".to_string()],
                local_changed,
                conflicts: result.conflicts.iter().map(|c| c.replace('\\', "/")).collect(),
            });
            true
        },
    )
    .await
}

/// Update the whole working copy to `revision` with a choice per file: `server` first moves a copy
/// of the local version to `trash` and reverts it (a new file of the same name is removed), so it
/// becomes what the server has; `local` keeps the local version when the update leaves a conflict;
/// `later` (and files without a choice) are updated as they are. The snapshot is taken before
/// anything is touched, so "undo update" brings everything back.
#[allow(clippy::too_many_arguments)]
pub async fn update_with_choices_with(
    env: &Env,
    wc: &str,
    revision: u64,
    choices: &std::collections::BTreeMap<String, String>,
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    mut on_line: impl FnMut(&str),
    trash: impl Fn(&Path) -> Result<(), String>,
    skip: bool,
) -> Result<(UpdateChoicesResult, Option<String>), SvnError> {
    let choices = preflight::check_choices(choices)?;
    let of = |side: &str| -> Vec<String> {
        choices.iter().filter(|(_, c)| c.as_str() == side).map(|(f, _)| f.clone()).collect()
    };
    let (server, local) = (of("server"), of("local"));
    let op = async {
        let root = Path::new(wc);
        // "local": the file must end up exactly as the user has it now, so its content and
        // properties are read before the update and written back after it.
        let mut saved: Vec<SavedLocal> = Vec::new();
        for file in &local {
            let full = root.join(file);
            if full.is_file() {
                if let Ok(bytes) = std::fs::read(&full) {
                    saved.push((file.clone(), bytes, read_props(wc, file).await));
                }
            }
        }
        let mut trashed = 0u32;
        // Every copy reaches the trash before anything is changed.
        for file in &server {
            if conflict::trash_copy(&root.join(file), &trash)? {
                trashed += 1;
            }
        }
        let mut to_revert: Vec<String> = Vec::new();
        let mut to_remove: Vec<&String> = Vec::new();
        if !server.is_empty() {
            let entries = ops::status_targets(wc, &server).await?;
            for file in &server {
                let Some(entry) = entries.iter().find(|e| preflight::same_path(&e.path, file)) else { continue };
                match entry.status_code.as_str() {
                    "unversioned" => to_remove.push(file),
                    "added" => {
                        to_revert.push(file.clone());
                        to_remove.push(file);
                    }
                    _ => to_revert.push(file.clone()),
                }
            }
        }
        if !to_revert.is_empty() {
            ops::revert(wc, &to_revert).await?;
        }
        for file in to_remove {
            let full = root.join(file);
            if full.is_dir() {
                continue;
            }
            std::fs::remove_file(&full)
                .map_err(|e| SvnError::CommandFailed(tr!("无法移除 {file}：{e}", file, e)))?;
        }
        let mut plain = 0u32;
        let result = ops::update(wc, Some(revision), net, cancel, |line| {
            if ops::is_status_line(line) {
                let path = preflight::path_of_status_line(line);
                if !choices.keys().any(|k| preflight::same_path(k, &path)) {
                    plain += 1;
                }
            }
            on_line(line);
        })
        .await?;
        let mut kept = Vec::new();
        let mut notes: Vec<ChoiceNote> = Vec::new();
        for file in &local {
            let outcome = conflict::keep_local(wc, file).await;
            let settled = matches!(outcome, Ok(Some(true)) | Ok(None));
            if settled {
                if let Some((_, bytes, props)) = saved.iter().find(|(f, _, _)| f == file) {
                    let full = root.join(file);
                    if full.is_file() {
                        std::fs::write(&full, bytes)
                            .map_err(|e| SvnError::CommandFailed(tr!("无法写回 {file}：{e}", file, e)))?;
                        write_props(wc, file, props).await?;
                    }
                }
            }
            match outcome {
                Ok(Some(true)) => kept.push(file.clone()),
                Ok(None) if saved.iter().any(|(f, _, _)| f == file) => kept.push(file.clone()),
                Ok(None) => {}
                Ok(Some(false)) => notes.push(ChoiceNote {
                    path: file.clone(),
                    message: tr!("svn 不能自动采用本地版本，冲突保留，请在冲突界面处理"),
                }),
                Err(SvnError::Cancelled) => return Err(SvnError::Cancelled),
                Err(e) => notes.push(ChoiceNote { path: file.clone(), message: e.to_string() }),
            }
        }
        let still: Vec<String> = result
            .conflicts
            .iter()
            .filter(|c| !kept.iter().any(|k| preflight::same_path(k, c)))
            .cloned()
            .collect();
        Ok(UpdateChoicesResult {
            revision: result.revision,
            changed: result.changed,
            kept_local: kept,
            took_server: server.clone(),
            still_conflicted: still,
            plain_updated: plain,
            trashed,
            notes,
        })
    };
    if skip {
        return Ok((op.await?, None));
    }
    let mut planned = capture::plan_update(wc).await?;
    // A new file of the same name that "server" removes is not in the status list: keep it too.
    if !server.is_empty() {
        let entries = ops::status_targets(wc, &server).await?;
        let new_files: Vec<String> = server
            .iter()
            .filter(|f| entries.iter().any(|e| e.status_code == "unversioned" && preflight::same_path(&e.path, f)))
            .cloned()
            .collect();
        planned.extend(capture::plan_unversioned(wc, &new_files));
    }
    let local_changed = planned.iter().filter(|p| p.node == "file").count() as u32;
    run_protected(
        env,
        wc,
        "update",
        tr!("更新"),
        planned,
        true,
        op,
        |result, manifest| {
            let from_rev = manifest.base_rev;
            if result.changed == 0 && result.revision == from_rev {
                return false;
            }
            manifest.title = tr!("更新到 r{revision}", revision = result.revision);
            manifest.update = Some(UpdateInfo {
                from_rev,
                to_rev: result.revision,
                targets: vec![".".to_string()],
                local_changed,
                conflicts: result.still_conflicted.iter().map(|c| c.replace('\\', "/")).collect(),
            });
            true
        },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn update_with_choices(
    env: &Env,
    wc: &str,
    revision: u64,
    choices: &std::collections::BTreeMap<String, String>,
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    on_line: impl FnMut(&str),
    skip: bool,
) -> Result<(UpdateChoicesResult, Option<String>), SvnError> {
    update_with_choices_with(env, wc, revision, choices, net, cancel, on_line, |p| trash::delete(p).map_err(|e| e.to_string()), skip)
        .await
}

/// The properties of `file` as (name, value) pairs; empty when it has none or svn cannot say.
async fn read_props(wc: &str, file: &str) -> Vec<(String, String)> {
    let target = ops::normalize_diff_target(file);
    let Ok(names) = crate::svn::executor::execute_svn(&["proplist", "-q", "--", target.as_str()], Some(wc)).await else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for name in names.lines().map(str::trim).filter(|n| !n.is_empty()) {
        let args = ["propget", "--strip-newline", name, "--", target.as_str()];
        if let Ok(value) = crate::svn::executor::execute_svn(&args, Some(wc)).await {
            out.push((name.to_string(), value));
        }
    }
    out
}

/// Make the properties of `file` exactly `props`.
async fn write_props(wc: &str, file: &str, props: &[(String, String)]) -> Result<(), SvnError> {
    let now = read_props(wc, file).await;
    let target = ops::normalize_diff_target(file);
    for (name, value) in &now {
        if !props.iter().any(|(n, v)| n == name && v == value) && !props.iter().any(|(n, _)| n == name) {
            crate::svn::executor::execute_svn(&["propdel", name, "--", target.as_str()], Some(wc)).await?;
        }
    }
    for (name, value) in props {
        if now.iter().any(|(n, v)| n == name && v == value) {
            continue;
        }
        let tmp = tempfile::NamedTempFile::new().map_err(|e| SvnError::CommandFailed(tr!("无法创建临时文件：{e}", e)))?;
        std::fs::write(tmp.path(), value).map_err(|e| SvnError::CommandFailed(tr!("无法写入临时文件：{e}", e)))?;
        let path = tmp.path().to_string_lossy().into_owned();
        crate::svn::executor::execute_svn(&["propset", name, "-F", path.as_str(), "--", target.as_str()], Some(wc)).await?;
    }
    Ok(())
}

/// A "local" file before the update: path, content, properties.
type SavedLocal = (String, Vec<u8>, Vec<(String, String)>);
