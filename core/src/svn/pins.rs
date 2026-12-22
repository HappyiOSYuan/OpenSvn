// "Stay at revision N" notes for working copies. OpenSvn original code.
//
// svn has no such state: a working copy updated with `svn update -r N` simply is at N. OpenSvn
// remembers the intent (so it does not nag about newer revisions) in `<config_dir>/pins.json`,
// a map from working copy path to revision, until the working copy is updated to the latest.

use std::collections::BTreeMap;
use std::path::Path;

const FILE: &str = "pins.json";

fn key(wc: &str) -> String {
    let trimmed = wc.trim();
    if trimmed.len() > 1 {
        trimmed.trim_end_matches(['/', '\\']).to_string()
    } else {
        trimmed.to_string()
    }
}

fn read(dir: &Path) -> BTreeMap<String, u64> {
    std::fs::read_to_string(dir.join(FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write(dir: &Path, pins: &BTreeMap<String, u64>) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| tr!("无法创建配置目录：{e}", e))?;
    let text = serde_json::to_string_pretty(pins).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| tr!("无法写入 {FILE}：{e}", FILE, e))?;
    std::fs::rename(&tmp, dir.join(FILE)).map_err(|e| tr!("无法写入 {FILE}：{e}", FILE, e))
}

pub fn get(dir: &Path, wc: &str) -> Option<u64> {
    read(dir).get(&key(wc)).copied()
}

pub fn set(dir: &Path, wc: &str, revision: u64) -> Result<(), String> {
    let mut pins = read(dir);
    pins.insert(key(wc), revision);
    write(dir, &pins)
}

/// Forget the note; true when there was one.
pub fn clear(dir: &Path, wc: &str) -> bool {
    let mut pins = read(dir);
    if pins.remove(&key(wc)).is_none() {
        return false;
    }
    write(dir, &pins).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_survive_a_reread_and_clear() {
        let dir = std::env::temp_dir().join(format!("opensvn-pins-{}", std::process::id()));
        assert_eq!(get(&dir, "/w/a"), None);
        set(&dir, "/w/a/", 5).unwrap();
        set(&dir, "/w/b", 7).unwrap();
        assert_eq!(get(&dir, "/w/a"), Some(5));
        assert!(clear(&dir, "/w/a"));
        assert!(!clear(&dir, "/w/a"));
        assert_eq!(get(&dir, "/w/a"), None);
        assert_eq!(get(&dir, "/w/b"), Some(7));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
