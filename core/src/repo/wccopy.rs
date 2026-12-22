// `svn copy` inside a working copy ("copy with history"), with an undo in the time machine.

use std::path::Path;

use serde::Serialize;

use crate::files::moves::{check_new_name, FileOpUndo, UndoFailure};
use crate::files::{clean_item, name_of, parent_of};
use crate::snapshot::protect::run_protected;
use crate::snapshot::{load, write_manifest, Env, FileOpInfo, MoveRecord};
use crate::svn::executor::{execute_svn, SvnError};
use crate::svn::operations::normalize_diff_target;
use crate::svn::parser::parse_status_xml;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CopyInWcResult {
    /// The time machine entry that undoes the copy (`svn_file_op_undo`).
    pub snapshot_id: Option<String>,
    pub from: String,
    /// Where the copy went, relative to the working copy.
    pub to: String,
    /// The wanted name was taken: ` 2` (or the next free number) was added.
    pub renamed: bool,
}

/// `name` with ` N` before the extension (` N` after a directory's name).
pub fn numbered(name: &str, n: u32, is_dir: bool) -> String {
    if !is_dir {
        if let Some((stem, ext)) = name.rsplit_once('.') {
            if !stem.is_empty() {
                return format!("{stem} {n}.{ext}");
            }
        }
    }
    format!("{name} {n}")
}

fn join(dir: &str, name: &str) -> String {
    if dir == "." {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// The first free path next to `to` (`to` itself when it is free): ` 2`, ` 3`, ...
fn free_path(wc: &Path, to: &str, is_dir: bool) -> String {
    if wc.join(to).symlink_metadata().is_err() {
        return to.to_string();
    }
    let (dir, name) = (parent_of(to), name_of(to).to_string());
    (2u32..)
        .map(|n| join(&dir, &numbered(&name, n, is_dir)))
        .find(|candidate| wc.join(candidate).symlink_metadata().is_err())
        .unwrap_or_else(|| to.to_string())
}

/// `svn copy from to` in the working copy. A taken `to` gets ` 2` (` 3`, ...) added to its name.
pub async fn copy_in_wc(env: &Env, wc: &str, from: &str, to: &str) -> Result<CopyInWcResult, SvnError> {
    let (from, to) = (clean_item(from)?, clean_item(to)?);
    check_new_name(name_of(&to))?;
    let root = Path::new(wc);
    if root.join(&from).symlink_metadata().is_err() {
        return Err(SvnError::PathNotFound(tr!("找不到 {from}", from)));
    }
    if to.starts_with(&format!("{from}/")) {
        return Err(SvnError::Refused(tr!("不能把 {from} 复制到它自己的里面", from)));
    }
    let parent = parent_of(&to);
    if parent != "." && !root.join(&parent).is_dir() {
        return Err(SvnError::PathNotFound(tr!("目标文件夹不存在：{parent}", parent)));
    }
    let tf = normalize_diff_target(&from);
    if execute_svn(&["info", "--xml", "--", tf.as_str()], Some(wc)).await.is_err() {
        return Err(SvnError::Refused(tr!("{from} 还没有纳入版本管理，不能带着历史复制", from)));
    }
    let is_dir = root.join(&from).is_dir();
    let final_to = free_path(root, &to, is_dir);
    let renamed = final_to != to;
    let tt = normalize_diff_target(&final_to);
    let op = async {
        execute_svn(&["copy", "--", tf.as_str(), tt.as_str()], Some(wc)).await?;
        Ok(())
    };
    let record = MoveRecord { from: from.clone(), to: final_to.clone(), tracked: true, fix: false };
    let (_, snapshot_id) = run_protected(env, wc, "copy", tr!("复制 {name}", name = name_of(&from)), Vec::new(), true, op, |_, m| {
        m.file_op = Some(FileOpInfo {
            op: "copy".into(),
            moves: vec![record.clone()],
            targets: Vec::new(),
            created_dirs: Vec::new(),
            added_dirs: Vec::new(),
        });
        true
    })
    .await?;
    Ok(CopyInWcResult { snapshot_id, from, to: final_to, renamed })
}

/// Undo a copy: `svn revert` of the copy, then its files go (`remove` decides how: the system
/// trash, or deleting). Refused when the copy has been committed or changed to something else.
pub async fn undo_copy_with(
    env: &Env,
    wc: &str,
    id: &str,
    remove: impl Fn(&Path) -> Result<(), String>,
) -> Result<FileOpUndo, SvnError> {
    let (dir, mut manifest) = load(&env.config_dir, wc, id)?;
    let Some(info) = manifest.file_op.clone().filter(|i| i.op == "copy" && manifest.kind == "copy") else {
        return Err(SvnError::Refused(tr!("这不是一条可撤销的复制快照")));
    };
    if manifest.undone {
        return Err(SvnError::Refused(tr!("这次操作已经撤销过了")));
    }
    let mut failed: Vec<UndoFailure> = Vec::new();
    for rec in &info.moves {
        let t = normalize_diff_target(&rec.to);
        let full = Path::new(wc).join(&rec.to);
        let status = match execute_svn(&["status", "--xml", "--depth", "empty", "--", t.as_str()], Some(wc)).await {
            Ok(xml) => parse_status_xml(&xml).ok().and_then(|l| l.into_iter().next()),
            Err(_) => None,
        };
        let scheduled = status.is_some_and(|s| s.status_code == "added" || s.status_code == "replaced");
        if !scheduled {
            failed.push(UndoFailure {
                path: rec.to.clone(),
                message: tr!("{to} 已经提交或已经变了，没法撤销复制", to = rec.to),
            });
            continue;
        }
        if let Err(e) = execute_svn(&["revert", "-R", "-q", "--", t.as_str()], Some(wc)).await {
            failed.push(UndoFailure { path: rec.to.clone(), message: e.to_string() });
            continue;
        }
        if full.symlink_metadata().is_ok() {
            if let Err(message) = remove(&full) {
                failed.push(UndoFailure { path: rec.to.clone(), message });
            }
        }
    }
    let restored = (info.moves.len() - failed.len().min(info.moves.len())) as u32;
    if failed.is_empty() {
        manifest.undone = true;
        let _ = write_manifest(&dir, &manifest);
    }
    Ok(FileOpUndo { restored, failed })
}

/// [`undo_copy_with`], the removed files going to the system trash.
pub async fn undo_copy(env: &Env, wc: &str, id: &str) -> Result<FileOpUndo, SvnError> {
    undo_copy_with(env, wc, id, |p| {
        trash::delete(p).or_else(|_| {
            // No trash (a headless session): the copy has nothing else worth keeping.
            let result = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
            result.map_err(|e| trash::Error::Unknown { description: e.to_string() })
        })
        .map_err(|e| e.to_string())
    })
    .await
}
