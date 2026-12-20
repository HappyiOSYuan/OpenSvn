// Disk cache of the last full `svn status` per working copy, so a reopened working copy shows
// its list at once while the real status runs. The cache is only a candidate list: the full
// status that follows always corrects it.
//
//   <config_dir>/status-cache/<first 16 hex of sha256(working copy path)>.json
//   {"wc": "...", "saved_at": <unix ms>, "items": [SvnStatus...]}

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::snapshot::wc_key;
use crate::svn::types::SvnStatus;

/// A cache older than this is not used.
pub const MAX_AGE_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CachedStatus {
    pub items: Vec<SvnStatus>,
    /// Unix time in milliseconds when the full status finished.
    pub saved_at: u64,
}

#[derive(Serialize, Deserialize)]
struct CacheFile {
    wc: String,
    saved_at: u64,
    items: Vec<SvnStatus>,
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn file_of(config_dir: &Path, wc: &str) -> PathBuf {
    config_dir.join("status-cache").join(format!("{}.json", wc_key(wc)))
}

pub fn save(config_dir: &Path, wc: &str, items: &[SvnStatus]) {
    save_at(config_dir, wc, items, now_ms());
}

fn save_at(config_dir: &Path, wc: &str, items: &[SvnStatus], saved_at: u64) {
    let file = file_of(config_dir, wc);
    let Some(dir) = file.parent() else { return };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let body = CacheFile { wc: wc.to_string(), saved_at, items: items.to_vec() };
    let Ok(text) = serde_json::to_string(&body) else { return };
    // Write beside, then rename: a reader never sees half a file.
    let tmp = file.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, &file).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// The cache when it exists, parses, belongs to this working copy and is at most 24 hours old.
pub fn load(config_dir: &Path, wc: &str) -> Option<CachedStatus> {
    load_at(config_dir, wc, now_ms())
}

fn load_at(config_dir: &Path, wc: &str, now: u64) -> Option<CachedStatus> {
    let text = std::fs::read_to_string(file_of(config_dir, wc)).ok()?;
    let file: CacheFile = serde_json::from_str(&text).ok()?;
    if file.wc != wc || now.saturating_sub(file.saved_at) > MAX_AGE_MS {
        return None;
    }
    Some(CachedStatus { items: file.items, saved_at: file.saved_at })
}

pub fn remove(config_dir: &Path, wc: &str) {
    let _ = std::fs::remove_file(file_of(config_dir, wc));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str) -> SvnStatus {
        SvnStatus {
            path: path.into(),
            status: "modified".into(),
            status_code: "modified".into(),
            prop_status: "none".into(),
            locked: false,
            history: false,
            switched: false,
            changelist: None,
            conflict_files: vec![],
            conflict_kind: None,
            conflict_kinds: vec![],
            size: None,
            kind: Some("file".into()),
            moved_from: None,
            moved_to: None,
        }
    }

    #[test]
    fn cache_roundtrip_expiry_and_remove() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(dir.path(), "/w/a").is_none());
        save_at(dir.path(), "/w/a", &[item("x.txt")], 1_000);
        let hit = load_at(dir.path(), "/w/a", 1_000 + MAX_AGE_MS).unwrap();
        assert_eq!((hit.items.len(), hit.saved_at), (1, 1_000));
        assert!(load_at(dir.path(), "/w/a", 1_001 + MAX_AGE_MS).is_none());
        assert!(load_at(dir.path(), "/w/b", 1_000).is_none());
        remove(dir.path(), "/w/a");
        assert!(load_at(dir.path(), "/w/a", 1_000).is_none());
    }

    #[test]
    fn corrupt_cache_reads_as_missing() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), "/w/a", &[item("x")]);
        std::fs::write(file_of(dir.path(), "/w/a"), "{not json").unwrap();
        assert!(load(dir.path(), "/w/a").is_none());
    }
}
