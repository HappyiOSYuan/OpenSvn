// Change groups (svn changelists). svn keeps which file is in which group; a group without
// files does not exist in svn, so OpenSvn remembers such empty groups itself:
//   <config_dir>/changelists/<first 16 hex of sha256(working copy path)>.json
//     {"wc": "<path>", "empty": ["group", ...]}
// A group is only ever in that list while it has no files in svn. OpenSvn original code.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::snapshot::wc_key;
use crate::svn::executor::{execute_svn, SvnError};
use crate::svn::operations::{check_targets, normalize_diff_target};
use crate::svn::parser::parse_status_xml;
use crate::svn::types::SvnStatus;

pub const MAX_NAME_CHARS: usize = 64;

#[derive(Debug, Default, Serialize, Deserialize)]
struct LocalGroups {
    #[serde(default)]
    wc: String,
    #[serde(default)]
    empty: Vec<String>,
}

fn store_file(config_dir: &Path, wc: &str) -> std::path::PathBuf {
    config_dir.join("changelists").join(format!("{}.json", wc_key(wc)))
}

fn load_local(config_dir: &Path, wc: &str) -> Vec<String> {
    std::fs::read_to_string(store_file(config_dir, wc))
        .ok()
        .and_then(|t| serde_json::from_str::<LocalGroups>(&t).ok())
        .map(|g| g.empty)
        .unwrap_or_default()
}

fn save_local(config_dir: &Path, wc: &str, empty: &[String]) -> Result<(), SvnError> {
    let file = store_file(config_dir, wc);
    if empty.is_empty() {
        let _ = std::fs::remove_file(&file);
        return Ok(());
    }
    let fail = |e: &dyn std::fmt::Display| SvnError::CommandFailed(tr!("无法保存空分组：{e}", e));
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| fail(&e))?;
    }
    let groups = LocalGroups { wc: wc.trim_end_matches(['/', '\\']).to_string(), empty: empty.to_vec() };
    let text = serde_json::to_string_pretty(&groups).map_err(|e| fail(&e))?;
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| fail(&e))?;
    std::fs::rename(&tmp, &file).map_err(|e| fail(&e))
}

/// Trim, then refuse an empty name, a name over 64 characters and control characters.
pub fn validate_name(raw: &str) -> Result<String, SvnError> {
    let name = raw.trim().to_string();
    if name.is_empty() {
        return Err(SvnError::InvalidArguments(tr!("分组名不能为空")));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(SvnError::InvalidArguments(tr!("分组名不能超过 {MAX_NAME_CHARS} 个字符", MAX_NAME_CHARS)));
    }
    if name.chars().any(char::is_control) {
        return Err(SvnError::InvalidArguments(tr!("分组名不能包含换行或控制字符")));
    }
    Ok(name)
}

fn duplicate(name: &str) -> SvnError {
    SvnError::DuplicateName(tr!("已经有叫「{name}」的分组", name))
}

/// Every item of the working copy that is in a changelist, unchanged members included.
async fn members(wc: &str) -> Result<Vec<SvnStatus>, SvnError> {
    let xml = execute_svn(&["status", "--xml"], Some(wc)).await?;
    Ok(parse_status_xml(&xml)?.into_iter().filter(|e| e.changelist.is_some()).collect())
}

fn has_changes(entry: &SvnStatus) -> bool {
    !matches!(entry.status_code.as_str(), "normal" | "none") || matches!(entry.prop_status.as_str(), "modified" | "conflicted")
}

fn norm(path: &str) -> String {
    path.trim_start_matches("./").replace('\\', "/").trim_end_matches('/').to_string()
}

fn group_of<'a>(members: &'a [SvnStatus], name: &str) -> Vec<&'a SvnStatus> {
    members.iter().filter(|e| e.changelist.as_deref() == Some(name)).collect()
}

/// Run `svn changelist` (or `--remove`) on `files`, a hundred at a time. Returns the paths svn
/// reported as skipped.
async fn run_changelist(wc: &str, name: Option<&str>, files: &[String]) -> Result<Vec<String>, SvnError> {
    let mut skipped = Vec::new();
    for chunk in files.chunks(100) {
        let targets: Vec<String> = chunk.iter().map(|f| normalize_diff_target(f)).collect();
        let mut args: Vec<&str> = vec!["changelist"];
        match name {
            Some(n) => args.extend(["--", n]),
            None => args.extend(["--remove", "--"]),
        }
        args.extend(targets.iter().map(String::as_str));
        let output = execute_svn(&args, Some(wc)).await?;
        for line in output.lines() {
            if let Some(rest) = line.trim().strip_prefix("Skipped '") {
                skipped.push(norm(rest.trim_end_matches('\'')));
            }
        }
    }
    Ok(skipped)
}

/// Names of the groups that have files in svn.
fn svn_names(members: &[SvnStatus]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for e in members {
        if let Some(n) = &e.changelist {
            if !names.contains(n) {
                names.push(n.clone());
            }
        }
    }
    names
}

/// Keep the groups in `names` that no longer have files as local empty groups.
pub async fn keep_if_empty(config_dir: &Path, wc: &str, names: &[String]) -> Result<(), SvnError> {
    if names.is_empty() {
        return Ok(());
    }
    let alive = svn_names(&members(wc).await?);
    let mut local = load_local(config_dir, wc);
    let before = local.len();
    for n in names {
        if !alive.contains(n) && !local.contains(n) {
            local.push(n.clone());
        }
    }
    if local.len() != before {
        save_local(config_dir, wc, &local)?;
    }
    Ok(())
}

/// A group that has files is no longer an empty group.
pub fn forget_empty(config_dir: &Path, wc: &str, name: &str) {
    let mut local = load_local(config_dir, wc);
    let before = local.len();
    local.retain(|n| n != name);
    if local.len() != before {
        let _ = save_local(config_dir, wc, &local);
    }
}

// ---- list --------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ChangelistInfo {
    pub name: String,
    /// Files with local changes in the group (what the change list shows).
    pub count: u32,
    /// All files svn has in the group, unchanged ones included.
    pub total: u32,
    /// The group has no file in svn and exists only in OpenSvn.
    pub local_only: bool,
}

/// Groups that have files in svn (by name), then the empty groups kept locally (no duplicates).
///
/// svn prints the `<changelist>` blocks of `status --xml` in APR hash order, which differs from
/// one svn process to the next, so the order is made here instead of taken from svn.
pub async fn list(config_dir: &Path, wc: &str) -> Result<Vec<ChangelistInfo>, SvnError> {
    let all = members(wc).await?;
    let mut names = svn_names(&all);
    names.sort();
    let mut out: Vec<ChangelistInfo> = names
        .into_iter()
        .map(|name| {
            let group = group_of(&all, &name);
            ChangelistInfo {
                count: group.iter().filter(|e| has_changes(e)).count() as u32,
                total: group.len() as u32,
                local_only: false,
                name,
            }
        })
        .collect();
    for name in load_local(config_dir, wc) {
        if !out.iter().any(|g| g.name == name) {
            out.push(ChangelistInfo { name, count: 0, total: 0, local_only: true });
        }
    }
    Ok(out)
}

async fn all_names(config_dir: &Path, wc: &str) -> Result<Vec<String>, SvnError> {
    Ok(list(config_dir, wc).await?.into_iter().map(|g| g.name).collect())
}

/// Make an empty group (kept in OpenSvn only until it gets files).
pub async fn create(config_dir: &Path, wc: &str, name: &str) -> Result<String, SvnError> {
    let name = validate_name(name)?;
    if all_names(config_dir, wc).await?.contains(&name) {
        return Err(duplicate(&name));
    }
    let mut local = load_local(config_dir, wc);
    local.push(name.clone());
    save_local(config_dir, wc, &local)?;
    Ok(name)
}

// ---- add ---------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Skipped {
    pub path: String,
    /// `directory` or `unversioned`.
    pub reason: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Moved {
    pub path: String,
    /// The group the file was in before.
    pub from: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AddResult {
    pub name: String,
    pub added: Vec<String>,
    pub skipped: Vec<Skipped>,
    pub moved: Vec<Moved>,
}

/// Put `files` into the group `name` (created when new). Directories and untracked files are
/// skipped and reported; a file that was in another group is moved and reported.
pub async fn add(config_dir: &Path, wc: &str, name: &str, files: &[String]) -> Result<AddResult, SvnError> {
    let name = validate_name(name)?;
    check_targets(files)?;
    let targets: Vec<String> = files.iter().map(|f| normalize_diff_target(f)).collect();
    let mut args: Vec<&str> = vec!["status", "--xml", "--verbose", "--depth", "empty", "--"];
    args.extend(targets.iter().map(String::as_str));
    let entries = parse_status_xml(&execute_svn(&args, Some(wc)).await?)?;

    let root = Path::new(wc);
    let mut candidates: Vec<String> = Vec::new();
    let mut skipped: Vec<Skipped> = Vec::new();
    let mut moved: Vec<Moved> = Vec::new();
    for file in files {
        let path = norm(file);
        if candidates.contains(&path) || skipped.iter().any(|s| s.path == path) {
            continue;
        }
        let entry = entries.iter().find(|e| norm(&e.path) == path);
        if root.join(&path).is_dir() {
            skipped.push(Skipped { path, reason: "directory" });
        } else if entry.is_none_or(|e| matches!(e.status_code.as_str(), "unversioned" | "ignored" | "external")) {
            skipped.push(Skipped { path, reason: "unversioned" });
        } else {
            if let Some(from) = entry.and_then(|e| e.changelist.clone()).filter(|g| *g != name) {
                moved.push(Moved { path: path.clone(), from });
            }
            candidates.push(path);
        }
    }
    let mut added = candidates;
    if !added.is_empty() {
        let refused = run_changelist(wc, Some(&name), &added).await?;
        for path in refused {
            added.retain(|p| *p != path);
            moved.retain(|m| m.path != path);
            skipped.push(Skipped { path, reason: "directory" });
        }
    }
    if !added.is_empty() {
        forget_empty(config_dir, wc, &name);
        // A group that lost its last file to this move stays as an empty group.
        let left: Vec<String> = moved.iter().map(|m| m.from.clone()).collect();
        keep_if_empty(config_dir, wc, &left).await?;
    }
    Ok(AddResult { name, added, skipped, moved })
}

// ---- remove / rename / delete ---------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RemoveResult {
    pub removed: Vec<String>,
}

/// Take `files` out of whatever group they are in. Files in no group are ignored. A group that
/// ends up without files stays as an empty group.
pub async fn remove(config_dir: &Path, wc: &str, files: &[String]) -> Result<RemoveResult, SvnError> {
    check_targets(files)?;
    let all = members(wc).await?;
    let mut removed: Vec<String> = Vec::new();
    let mut groups: Vec<String> = Vec::new();
    for file in files {
        let path = norm(file);
        if let Some(e) = all.iter().find(|e| norm(&e.path) == path) {
            if !removed.contains(&path) {
                removed.push(path);
                if let Some(g) = &e.changelist {
                    if !groups.contains(g) {
                        groups.push(g.clone());
                    }
                }
            }
        }
    }
    if !removed.is_empty() {
        run_changelist(wc, None, &removed).await?;
        keep_if_empty(config_dir, wc, &groups).await?;
    }
    Ok(RemoveResult { removed })
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RenameResult {
    pub name: String,
    pub moved: u32,
}

pub async fn rename(config_dir: &Path, wc: &str, old: &str, new: &str) -> Result<RenameResult, SvnError> {
    let new = validate_name(new)?;
    let old = old.trim().to_string();
    let all = members(wc).await?;
    let mut local = load_local(config_dir, wc);
    let exists_old = all.iter().any(|e| e.changelist.as_deref() == Some(old.as_str())) || local.contains(&old);
    if !exists_old {
        return Err(SvnError::Refused(tr!("找不到分组「{old}」", old)));
    }
    if new == old {
        return Ok(RenameResult { name: new, moved: 0 });
    }
    if svn_names(&all).contains(&new) || local.contains(&new) {
        return Err(duplicate(&new));
    }
    let paths: Vec<String> = group_of(&all, &old).iter().map(|e| norm(&e.path)).collect();
    if !paths.is_empty() {
        run_changelist(wc, Some(&new), &paths).await?;
    }
    if let Some(slot) = local.iter_mut().find(|n| **n == old) {
        *slot = new.clone();
        save_local(config_dir, wc, &local)?;
    }
    Ok(RenameResult { name: new, moved: paths.len() as u32 })
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DeleteResult {
    /// Files taken out of the group.
    pub removed: u32,
}

/// Delete the group: its files go back to no group, their content is not touched.
pub async fn delete(config_dir: &Path, wc: &str, name: &str) -> Result<DeleteResult, SvnError> {
    let name = name.trim().to_string();
    let all = members(wc).await?;
    let mut local = load_local(config_dir, wc);
    let paths: Vec<String> = group_of(&all, &name).iter().map(|e| norm(&e.path)).collect();
    if paths.is_empty() && !local.contains(&name) {
        return Err(SvnError::Refused(tr!("找不到分组「{name}」", name)));
    }
    if !paths.is_empty() {
        run_changelist(wc, None, &paths).await?;
    }
    if local.contains(&name) {
        local.retain(|n| *n != name);
        save_local(config_dir, wc, &local)?;
    }
    Ok(DeleteResult { removed: paths.len() as u32 })
}

/// How many files with changes the group has now (what is left after a commit).
pub async fn remaining(wc: &str, name: &str) -> Result<u32, SvnError> {
    let all = members(wc).await?;
    Ok(group_of(&all, name).iter().filter(|e| has_changes(e)).count() as u32)
}

/// The group of each file that is in one, as `path -> group`.
pub async fn groups_of(wc: &str) -> Result<BTreeMap<String, String>, SvnError> {
    Ok(members(wc).await?.into_iter().filter_map(|e| e.changelist.clone().map(|g| (norm(&e.path), g))).collect())
}

#[cfg(test)]
mod tests;
