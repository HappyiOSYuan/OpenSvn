// Candidates from `.svn/wc.db`: which tracked paths might have changed, without asking svn.
//
// wc.db is only read (SQLITE_OPEN_READ_ONLY, never written) and only produces candidates; svn
// itself decides the status of each one (a targeted `svn status`). A file counts as a candidate
// when it is gone, is not a plain file any more, its size differs from the recorded
// `translated_size` (missing / -1: unknown), or its mtime differs from `last_mod_time` (the same
// test svn uses before it compares content). Every NODES row above op_depth 0 (local adds,
// deletes, copies, moves) and every ACTUAL_NODE row (properties, conflicts, changelists) is a
// candidate too. Untracked files are not in wc.db at all; only a full status finds them.
//
// Only format 31 (svn 1.8 - 1.14) is read; anything else is reported as unsupported so the
// caller falls back to the full status.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};

/// More candidates than this: the targeted status is not worth it, the caller skips it.
pub const MAX_CANDIDATES: usize = 2000;
/// `PRAGMA user_version` of svn 1.8 - 1.14.
pub const SUPPORTED_FORMAT: i64 = 31;
const BUSY_TIMEOUT: Duration = Duration::from_millis(200);

#[derive(Debug, PartialEq, Eq)]
pub enum WcdbError {
    /// Missing, unknown format or unreadable: use the full status.
    Unsupported(String),
    /// More than `MAX_CANDIDATES` candidates.
    TooMany,
}

fn unsupported(e: impl std::fmt::Display) -> WcdbError {
    WcdbError::Unsupported(e.to_string())
}

/// Open `<wc>/.svn/wc.db` read-only and check its format.
pub fn open_readonly(wc: &Path) -> Result<Connection, WcdbError> {
    let file = wc.join(".svn").join("wc.db");
    if !file.is_file() {
        return Err(unsupported(tr!("没有 .svn/wc.db")));
    }
    let conn = Connection::open_with_flags(&file, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(unsupported)?;
    conn.busy_timeout(BUSY_TIMEOUT).map_err(unsupported)?;
    let format: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(unsupported)?;
    if format != SUPPORTED_FORMAT {
        return Err(unsupported(tr!("wc.db 格式 {format} 不支持", format)));
    }
    Ok(conn)
}

fn micros(t: std::time::SystemTime) -> Option<i64> {
    t.duration_since(UNIX_EPOCH).ok().map(|d| d.as_micros() as i64)
}

/// Whether the file on disk differs from what wc.db recorded (or cannot be compared).
fn file_differs(path: &Path, size: Option<i64>, mtime: Option<i64>) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return true };
    if !meta.is_file() {
        return true;
    }
    let (Some(size), Some(mtime)) = (size, mtime) else { return true };
    if size < 0 || meta.len() as i64 != size {
        return true;
    }
    let Some(actual) = meta.modified().ok().and_then(micros) else { return true };
    // svn records some timestamps rounded down to whole seconds (a file it just committed);
    // such a value matches any time within that second.
    if mtime % 1_000_000 == 0 {
        actual.div_euclid(1_000_000) != mtime / 1_000_000
    } else {
        actual != mtime
    }
}

fn query_err(e: rusqlite::Error) -> WcdbError {
    unsupported(e)
}

/// The paths (relative to `wc`, `/`-separated; `.` for the root) svn should be asked about.
pub fn candidates(wc: &Path) -> Result<Vec<String>, WcdbError> {
    let conn = open_readonly(wc)?;
    let mut out: BTreeSet<String> = BTreeSet::new();
    let name = |rel: String| if rel.is_empty() { ".".to_string() } else { rel };

    // Local structure changes: every row above the base layer. A base row that svn left
    // incomplete (an interrupted update) is asked about too.
    {
        let mut stmt = conn
            .prepare("SELECT DISTINCT local_relpath FROM NODES WHERE op_depth > 0 OR presence = 'incomplete'")
            .map_err(query_err)?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(query_err)?;
        for row in rows {
            out.insert(name(row.map_err(query_err)?));
            if out.len() > MAX_CANDIDATES {
                return Err(WcdbError::TooMany);
            }
        }
    }
    // Properties, conflicts, changelists.
    {
        let mut stmt = conn.prepare("SELECT local_relpath FROM ACTUAL_NODE").map_err(query_err)?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(query_err)?;
        for row in rows {
            out.insert(name(row.map_err(query_err)?));
            if out.len() > MAX_CANDIDATES {
                return Err(WcdbError::TooMany);
            }
        }
    }
    // Base files whose size or mtime moved.
    {
        let mut stmt = conn
            .prepare(
                "SELECT local_relpath, translated_size, last_mod_time FROM NODES \
                 WHERE op_depth = 0 AND kind = 'file' AND presence = 'normal'",
            )
            .map_err(query_err)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, Option<i64>>(2)?)))
            .map_err(query_err)?;
        for row in rows {
            let (rel, size, mtime) = row.map_err(query_err)?;
            if file_differs(&wc.join(&rel), size, mtime) {
                out.insert(rel);
                if out.len() > MAX_CANDIDATES {
                    return Err(WcdbError::TooMany);
                }
            }
        }
    }
    Ok(out.into_iter().collect())
}

#[cfg(test)]
mod tests;
