// Applying a patch wrapped in a snapshot, undoing it, and removing the `.rej` files it leaves.
// OpenSvn original code.
//
// Kind `patch`: the files the patch changes are stored before it runs (the content on disk, local
// changes included); the manifest also says which files and directories the patch created and which
// reject files it left, so the undo can put everything back: `svn revert` on what the patch touched,
// delete what it created, write the stored content back.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use serde::Serialize;

use super::capture::{self, norm};
use super::protect::run_protected;
use super::restore::{apply as restore_apply, save_current, RestoreFileResult};
use super::{load, write_manifest, Env, PatchInfo};
use crate::svn::error::CommandError;
use crate::svn::executor::{execute_svn, SvnError};
use crate::svn::operations::check_targets;
use crate::svn::patch::{self as pt, parse_dry_run, PatchFilePreview};

/// svn writes a hunk it could not place to `<file>.svnpatch.rej` (`<file>.2.svnpatch.rej` when that exists).
const REJ_SUFFIX: &str = ".svnpatch.rej";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PatchApplied {
    /// The snapshot taken before the patch (undo with `svn_patch_undo`).
    pub snapshot_id: Option<String>,
    pub files: Vec<PatchFilePreview>,
    /// Files svn updated, added or deleted.
    pub changed: u32,
    /// Hunks that did not fit; they are in the reject files.
    pub rejected_hunks: u32,
    /// Reject files the patch left, relative to the working copy.
    pub rejects: Vec<String>,
    /// svn's output.
    pub raw: String,
    /// The strip level used.
    pub strip: u32,
}

fn failed(message: impl Into<String>) -> SvnError {
    SvnError::Structured(Box::new(CommandError::patch_failed(message)))
}

fn is_reject_name(name: &str, file_name: &str) -> bool {
    let Some(rest) = name.strip_prefix(file_name).and_then(|r| r.strip_suffix(REJ_SUFFIX)) else { return false };
    rest.is_empty() || rest.strip_prefix('.').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Any file name svn gives a reject file.
fn is_any_reject(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(REJ_SUFFIX) else { return false };
    let stem = match stem.rsplit_once('.') {
        Some((base, n)) if !base.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => base,
        _ => stem,
    };
    !stem.is_empty()
}

/// The reject files next to `file` (relative to `wc`).
fn rejects_of(wc: &str, file: &str) -> Vec<String> {
    let full = Path::new(wc).join(file);
    let (Some(parent), Some(name)) = (full.parent(), full.file_name().and_then(|n| n.to_str())) else { return Vec::new() };
    let rel_parent = file.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
    std::fs::read_dir(parent)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|n| is_reject_name(n, name))
        .map(|n| if rel_parent.is_empty() { n } else { format!("{rel_parent}/{n}") })
        .collect()
}

fn patch_name(patch_file: &str) -> String {
    Path::new(patch_file).file_name().and_then(|n| n.to_str()).unwrap_or(&tr!("补丁")).to_string()
}

/// Apply `patch_file` (strip level auto-detected when `strip` is None). The files it changes are
/// stored first. A hunk that does not fit is left in a reject file; the rest goes in.
pub async fn apply(env: &Env, wc: &str, patch_file: &str, strip: Option<u32>, reverse: bool) -> Result<PatchApplied, SvnError> {
    let checked = pt::check(wc, patch_file, strip, reverse).await?;
    let preview = &checked.preview;
    if !preview.is_patch {
        return Err(failed(tr!("这个文件不是补丁，里面没有找到差异内容")));
    }
    if preview.applicable == 0 {
        return Err(failed(if preview.missing > 0 {
            tr!("补丁里的文件在这个工作副本里都找不到，可能是给别的项目的")
        } else {
            tr!("补丁里的每一处都打不上")
        }));
    }
    let existing: Vec<String> = preview
        .files
        .iter()
        .filter(|f| !f.missing && Path::new(wc).join(&f.path).is_file())
        .map(|f| f.path.clone())
        .collect();
    let planned = capture::plan_current(wc, &existing).await?;
    let before: BTreeSet<String> = preview.files.iter().flat_map(|f| rejects_of(wc, &f.path)).collect();
    let name = patch_name(patch_file);
    let title = if reverse { tr!("撤掉补丁 {name}", name) } else { tr!("应用补丁 {name}", name) };
    let strip_used = checked.strip;
    let args = pt::patch_command(strip_used, reverse, false, patch_file);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let paths: Vec<String> = preview.files.iter().filter(|f| !f.missing).map(|f| f.path.clone()).collect();

    struct Ran {
        raw: String,
        added: Vec<String>,
        added_dirs: Vec<String>,
        rejects: Vec<String>,
    }
    let op = async {
        let raw = execute_svn(&refs, Some(wc)).await?;
        let (entries, _) = parse_dry_run(&raw);
        let (mut added, mut added_dirs) = (Vec::new(), Vec::new());
        for entry in entries.iter().filter(|e| e.code == 'A') {
            if Path::new(wc).join(&entry.path).is_dir() {
                added_dirs.push(entry.path.clone());
            } else {
                added.push(entry.path.clone());
            }
        }
        let rejects: Vec<String> = paths.iter().flat_map(|p| rejects_of(wc, p)).filter(|r| !before.contains(r)).collect();
        Ok::<_, SvnError>(Ran { raw, added, added_dirs, rejects })
    };
    let strip_for_info = strip_used;
    let (ran, snapshot_id) = run_protected(env, wc, "patch", title, planned, true, op, |ran, manifest| {
        let mut touched = paths.clone();
        touched.extend(ran.added_dirs.iter().cloned());
        manifest.patch = Some(PatchInfo {
            patch_name: name.clone(),
            strip: strip_for_info,
            reverse,
            touched,
            added: ran.added.clone(),
            added_dirs: ran.added_dirs.clone(),
            rejects: ran.rejects.clone(),
        });
        true
    })
    .await?;
    let (entries, _) = parse_dry_run(&ran.raw);
    let changed = entries.iter().filter(|e| matches!(e.code, 'U' | 'A' | 'D' | 'M') && !ran.added_dirs.contains(&e.path)).count() as u32;
    let rejected_hunks = entries.iter().map(|e| e.rejected.len() as u32).sum();
    Ok(PatchApplied {
        snapshot_id,
        files: checked.preview.files,
        changed,
        rejected_hunks,
        rejects: ran.rejects,
        raw: ran.raw,
        strip: strip_used,
    })
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PatchUndone {
    /// Paths `svn revert` was run on.
    pub reverted: Vec<String>,
    /// Files, directories and reject files that were deleted.
    pub removed: Vec<String>,
    pub failed: Vec<String>,
    /// The files written back from the snapshot.
    pub files: Vec<RestoreFileResult>,
    /// What the touched files looked like just before the undo.
    pub new_snapshot_id: Option<String>,
}

/// Put the working copy back to before the patch: revert what it touched, delete what it created
/// and its reject files, write the stored content back.
pub async fn undo(env: &Env, wc: &str, id: &str) -> Result<PatchUndone, SvnError> {
    let (dir, mut manifest) = load(&env.config_dir, wc, id)?;
    let Some(info) = manifest.patch.clone().filter(|_| manifest.kind == "patch") else {
        return Err(SvnError::Refused(tr!("这不是一条补丁快照")));
    };
    if manifest.undone {
        return Err(SvnError::Refused(tr!("这个补丁已经撤销过了")));
    }
    let files: Vec<String> = info.touched.iter().filter(|p| !info.added_dirs.contains(p)).chain(info.added.iter()).map(|p| norm(p)).collect();
    let existing: Vec<String> = files.iter().filter(|p| Path::new(wc).join(p).is_file()).cloned().collect();
    let new_snapshot_id = save_current(env, wc, &existing).await?;
    let (mut reverted, mut removed, mut failed) = (Vec::new(), Vec::new(), Vec::new());
    for path in files.iter().chain(info.added_dirs.iter().rev()) {
        if check_targets(std::slice::from_ref(path)).is_err() {
            continue;
        }
        let target = crate::svn::operations::normalize_diff_target(path);
        match execute_svn(&["revert", "--depth", "empty", "--", target.as_str()], Some(wc)).await {
            Ok(_) => reverted.push(path.clone()),
            Err(e) => failed.push(tr!("{path}：{e}", path, e)),
        }
    }
    for path in info.added.iter().chain(info.rejects.iter()) {
        let full = Path::new(wc).join(path);
        if check_targets(std::slice::from_ref(path)).is_ok() && full.is_file() {
            match std::fs::remove_file(&full) {
                Ok(()) => removed.push(path.clone()),
                Err(e) => failed.push(tr!("{path}：{e}", path, e)),
            }
        }
    }
    let mut dirs: Vec<&String> = info.added_dirs.iter().collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.matches('/').count()));
    for path in dirs {
        let full = Path::new(wc).join(path);
        if check_targets(std::slice::from_ref(path)).is_ok() && full.is_dir() && std::fs::remove_dir(&full).is_ok() {
            removed.push(path.clone());
        }
    }
    let files = restore_apply(wc, &dir, manifest.files.clone(), &HashMap::new(), None).await;
    manifest.undone = true;
    let _ = write_manifest(&dir, &manifest);
    Ok(PatchUndone { reverted, removed, failed, files, new_snapshot_id })
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RejectsCleaned {
    pub removed: Vec<String>,
    pub failed: Vec<String>,
}

/// Remove reject files (only names svn gives them are accepted); `remove` does the deletion (the
/// system trash in production).
pub fn clean_rejects_with(
    wc: &str,
    files: &[String],
    remove: impl Fn(&Path) -> Result<(), String>,
) -> Result<RejectsCleaned, SvnError> {
    check_targets(files)?;
    for file in files {
        let name = file.rsplit('/').next().unwrap_or(file);
        let looks_right = is_any_reject(name);
        if !looks_right {
            return Err(SvnError::Refused(tr!("{file} 不是补丁留下的 .rej 文件，不删除", file)));
        }
    }
    let (mut removed, mut failed) = (Vec::new(), Vec::new());
    for file in files {
        let full = Path::new(wc).join(file);
        if !full.is_file() {
            continue;
        }
        match remove(&full) {
            Ok(()) => removed.push(file.clone()),
            Err(e) => failed.push(tr!("{file}：{e}", file, e)),
        }
    }
    Ok(RejectsCleaned { removed, failed })
}

/// `clean_rejects_with`, moving the files to the system trash.
pub fn clean_rejects(wc: &str, files: &[String]) -> Result<RejectsCleaned, SvnError> {
    clean_rejects_with(wc, files, |p| trash::delete(p).map_err(|e| e.to_string()))
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn reject_names() {
        assert!(is_reject_name("a.txt.svnpatch.rej", "a.txt"));
        assert!(is_reject_name("a.txt.2.svnpatch.rej", "a.txt"));
        assert!(!is_reject_name("a.txt.x.svnpatch.rej", "a.txt"));
        assert!(!is_reject_name("b.txt.svnpatch.rej", "a.txt"));
        assert!(!is_reject_name("a.txt.orig", "a.txt"));
        assert!(is_any_reject("x.java.svnpatch.rej") && is_any_reject("x.java.12.svnpatch.rej"));
        assert!(!is_any_reject(".svnpatch.rej") && !is_any_reject("x.rej") && !is_any_reject("x.java"));
    }
}
