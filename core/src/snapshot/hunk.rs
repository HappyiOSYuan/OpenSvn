// Revert one place of a changed file. OpenSvn original code.
//
// The place comes from the plain `svn diff` (see `svn::diffplus`); it is written as a one-hunk patch
// and undone with `svn patch --reverse-diff`, so svn still does the writing (line ends, keywords).
// The whole file is stored first (kind `hunk`) and comes back with `snapshot_restore`.

use serde::Serialize;

use super::capture;
use super::protect::run_protected;
use super::Env;
use crate::svn::diffplus::{self, ChangeGroup};
use crate::svn::error::CommandError;
use crate::svn::executor::{execute_svn, SvnError};
use crate::svn::operations::{check_targets, file_looks_binary, normalize_diff_target};
use crate::svn::patch::{self as pt, parse_dry_run};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HunkReverted {
    /// The snapshot of the whole file before the change was reverted.
    pub snapshot_id: Option<String>,
    /// What the file looks like now; the next `svn_revert_hunk` on this file needs it.
    pub fingerprint: Option<String>,
}

fn stale(file: &str) -> SvnError {
    SvnError::Structured(Box::new(CommandError::stale_diff(tr!("{file} 在显示差异之后又改过，差异已过期", file))))
}

fn failed(file: &str, detail: &str) -> SvnError {
    SvnError::Structured(Box::new(CommandError::patch_failed(tr!("没能还原 {file} 的这一处：{detail}", file, detail))))
}

/// The change that `svn patch` would make, checked without writing: one file updated, nothing rejected.
fn clean_dry_run(output: &str) -> bool {
    let (entries, _) = parse_dry_run(output);
    entries.len() == 1 && entries[0].code == 'U' && entries[0].rejected.is_empty() && entries[0].already.is_empty()
}

pub async fn revert_hunk(
    env: &Env,
    wc: &str,
    target: &str,
    group: ChangeGroup,
    fingerprint: &str,
) -> Result<HunkReverted, SvnError> {
    check_targets(&[target.to_string()])?;
    let full = std::path::Path::new(wc).join(target);
    if !full.is_file() {
        return Err(SvnError::Refused(tr!("{target} 不是文件，只有修改过的文本文件能按处还原", target)));
    }
    let entry = super::restore::status_of(wc, target).await;
    match entry {
        Some(e) if e.status_code == "modified" && e.conflict_kind.is_none() => {}
        _ => return Err(SvnError::Refused(tr!("{target} 不是修改过的文本文件，不能按处还原", target))),
    }
    if file_looks_binary(&full) {
        return Err(SvnError::Binary(tr!("{target} 是二进制文件，不能按处还原", target)));
    }
    if diffplus::fingerprint_of(&full).as_deref() != Some(fingerprint) {
        return Err(stale(target));
    }
    let path = normalize_diff_target(target);
    let text = execute_svn(&["diff", "--internal-diff", "--force", "--", path.as_str()], Some(wc)).await?;
    let Some(patch) = diffplus::single_place_patch(&text, target, group, "BASE", "working copy") else {
        return Err(stale(target));
    };
    let file = tempfile::Builder::new()
        .prefix("opensvn-hunk-")
        .suffix(".patch")
        .tempfile()
        .map_err(|e| SvnError::Refused(tr!("无法创建临时补丁：{e}", e)))?;
    std::fs::write(file.path(), patch.as_bytes()).map_err(|e| SvnError::Refused(tr!("无法写入临时补丁：{e}", e)))?;
    let patch_path = file.path().to_string_lossy().into_owned();
    let dry = pt::patch_command(0, true, true, &patch_path);
    let refs: Vec<&str> = dry.iter().map(String::as_str).collect();
    if !clean_dry_run(&execute_svn(&refs, Some(wc)).await?) {
        return Err(failed(target, &tr!("和文件现在的内容对不上")));
    }
    let planned = capture::plan_revert(wc, &[target.to_string()]).await?;
    let line = if group.new_count > 0 { group.new_start } else { group.new_start.saturating_sub(1).max(1) };
    let title = tr!("还原 1 处改动（{target} 第 {line} 行）", target, line);
    let real = pt::patch_command(0, true, false, &patch_path);
    let refs: Vec<&str> = real.iter().map(String::as_str).collect();
    let (_, snapshot_id) = run_protected(env, wc, "hunk", title, planned, true, async { execute_svn(&refs, Some(wc)).await }, |_, _| true).await?;
    Ok(HunkReverted { snapshot_id, fingerprint: diffplus::fingerprint_of(&full) })
}
