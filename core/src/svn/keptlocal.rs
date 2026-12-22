// Files the user kept their own version of when updating with choices ("以本地为准"), remembered per
// working copy so the commit page can remind once. OpenSvn original code.
//
// Stored in `<config_dir>/kept-local.json` (working copy path -> relative paths). An entry is
// dropped when the file has no local change any more (committed or reverted); that is checked when
// the list is read.

use std::collections::BTreeMap;
use std::path::Path;

use super::operations as ops;

const FILE: &str = "kept-local.json";

fn key(wc: &str) -> String {
    let trimmed = wc.trim();
    if trimmed.len() > 1 { trimmed.trim_end_matches(['/', '\\']).to_string() } else { trimmed.to_string() }
}

fn read(dir: &Path) -> BTreeMap<String, Vec<String>> {
    std::fs::read_to_string(dir.join(FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write(dir: &Path, map: &BTreeMap<String, Vec<String>>) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| tr!("无法创建配置目录：{e}", e))?;
    let text = serde_json::to_string_pretty(map).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| tr!("无法写入 {FILE}：{e}", FILE, e))?;
    std::fs::rename(&tmp, dir.join(FILE)).map_err(|e| tr!("无法写入 {FILE}：{e}", FILE, e))
}

/// Remember `files` (relative paths) of `wc`.
pub fn add(dir: &Path, wc: &str, files: &[String]) -> Result<(), String> {
    if files.is_empty() {
        return Ok(());
    }
    let mut map = read(dir);
    let list = map.entry(key(wc)).or_default();
    for f in files {
        let f = f.replace('\\', "/");
        if !list.contains(&f) {
            list.push(f);
        }
    }
    list.sort();
    write(dir, &map)
}

/// The remembered files that still have local changes; the others are forgotten.
pub async fn list(dir: &Path, wc: &str) -> Vec<String> {
    let mut map = read(dir);
    let Some(files) = map.get(&key(wc)).cloned() else { return Vec::new() };
    let Ok(entries) = ops::status_targets(wc, &files).await else { return files };
    let live: Vec<String> = files
        .iter()
        .filter(|f| {
            entries.iter().any(|e| {
                e.path.replace('\\', "/") == **f
                    && (matches!(e.status_code.as_str(), "modified" | "added" | "deleted" | "replaced" | "conflicted")
                        || !matches!(e.prop_status.as_str(), "" | "none" | "normal"))
            })
        })
        .cloned()
        .collect();
    if live.len() != files.len() {
        if live.is_empty() {
            map.remove(&key(wc));
        } else {
            map.insert(key(wc), live.clone());
        }
        let _ = write(dir, &map);
    }
    live
}
