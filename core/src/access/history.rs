// The history cache and history search. OpenSvn original code.
//
// The cache is a local copy of `svn log --xml -v` of a whole repository (revision number, author,
// date, message and the changed paths; never file content), one SQLite file per repository UUID
// under `<config dir>/history-cache/`. It is filled oldest to newest in batches of 500 revisions,
// so what is stored is always the first N revisions and a stopped fill resumes after the last whole
// batch. svn stays the authority: nothing but the log is cached and every diff is still read from
// the server.
//
// Search uses the cache when there is one. Without one it reads `svn log -v` from the server,
// newest first, filters here and stops as soon as the page is full, so the first hits come at once.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::clientcert::{now_secs, parse_utc};
use crate::svn::error::{CommandError, ErrorKind};
use crate::svn::executor::{register_cancel, CancelHandle, SvnError};
use crate::svn::net::NetSession;
use crate::svn::parser::parse_log_xml;
use crate::svn::store::{percent_decode, utc_now};
use crate::svn::types::{SvnLogEntry, SvnLogPath};

pub const BATCH: u64 = 500;
const DIR: &str = "history-cache";

fn other(message: impl Into<String>) -> CommandError {
    CommandError::other(message)
}

fn invalid(message: impl Into<String>) -> CommandError {
    CommandError::with_kind(ErrorKind::InvalidValue, message)
}

fn db_error(e: rusqlite::Error) -> CommandError {
    other(tr!("历史缓存出错：{e}", e))
}

// ---- the file --------------------------------------------------------------------------------

fn safe_uuid(uuid: &str) -> Result<&str, CommandError> {
    if uuid.is_empty() || !uuid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(other(tr!("仓库没有可用的 UUID")));
    }
    Ok(uuid)
}

pub fn cache_file(config_dir: &Path, uuid: &str) -> Result<PathBuf, CommandError> {
    Ok(config_dir.join(DIR).join(format!("{}.sqlite", safe_uuid(uuid)?)))
}

fn lower(text: &str) -> String {
    text.to_lowercase()
}

fn open(file: &Path) -> Result<Connection, CommandError> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| other(tr!("无法创建缓存目录：{e}", e)))?;
    }
    let conn = Connection::open(file).map_err(db_error)?;
    conn.busy_timeout(std::time::Duration::from_secs(5)).map_err(db_error)?;
    conn.create_scalar_function("ulower", 1, rusqlite::functions::FunctionFlags::SQLITE_UTF8 | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC, |ctx| {
        let text: String = ctx.get(0)?;
        Ok(lower(&text))
    })
    .map_err(db_error)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS revs(rev INTEGER PRIMARY KEY, author TEXT NOT NULL, date TEXT NOT NULL, ts INTEGER NOT NULL, message TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS paths(rev INTEGER NOT NULL, path TEXT NOT NULL, action TEXT NOT NULL, kind TEXT NOT NULL, copyfrom_path TEXT, copyfrom_rev INTEGER);
         CREATE INDEX IF NOT EXISTS paths_rev ON paths(rev);",
    )
    .map_err(db_error)?;
    Ok(conn)
}

fn meta_get(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten()
}

fn meta_set(conn: &Connection, key: &str, value: &str) -> Result<(), CommandError> {
    conn.execute("INSERT INTO meta(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [key, value]).map_err(db_error)?;
    Ok(())
}

fn file_size(file: &Path) -> u64 {
    ["", "-wal", "-shm", "-journal"].iter().map(|s| std::fs::metadata(format!("{}{s}", file.display())).map(|m| m.len()).unwrap_or(0)).sum()
}

fn date_ts(date: &str) -> i64 {
    // `2026-12-15T14:37:09.123456Z`
    let head = date.get(..19).unwrap_or(date);
    parse_utc(&format!("{head}Z")).unwrap_or(0)
}

// ---- timeline use -------------------------------------------------------------------------------

/// The cache of `uuid` opened for the timeline, when it is complete (up to the newest revision seen at
/// the last sync), with the newest revision it holds. The first use adds an index on the changed paths.
pub fn open_for_timeline(config_dir: &Path, uuid: &str) -> Option<(Connection, u64)> {
    let file = cache_file(config_dir, uuid).ok()?;
    let status = status_of_file(&file, uuid);
    if status.state != "complete" || status.building {
        return None;
    }
    let conn = open(&file).ok()?;
    conn.execute_batch("CREATE INDEX IF NOT EXISTS paths_path ON paths(path);").ok()?;
    Some((conn, status.last_rev))
}

/// One revision of an opened cache.
pub fn load_entry_for_timeline(conn: &Connection, rev: i64) -> Result<SvnLogEntry, CommandError> {
    load_entry(conn, rev)
}

// ---- status -------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct CacheStatus {
    /// `none`, `partial` (stopped before the newest revision) or `complete` (up to the newest one
    /// seen at the last sync).
    pub state: String,
    pub uuid: String,
    pub root: String,
    /// The newest revision stored (the cache holds revisions 1 to this).
    pub last_rev: u64,
    /// The newest revision of the repository at the last sync.
    pub head_rev: u64,
    pub revision_count: u64,
    pub size_bytes: u64,
    pub updated_at: Option<String>,
    /// A fill is running now.
    pub building: bool,
}

static BUILDING: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn is_building(uuid: &str) -> bool {
    BUILDING.lock().ok().and_then(|g| g.as_ref().map(|s| s.contains(uuid))).unwrap_or(false)
}

struct BuildGuard(String);

impl BuildGuard {
    fn take(uuid: &str) -> Result<Self, CommandError> {
        let mut guard = BUILDING.lock().map_err(|_| other(tr!("缓存状态出错")))?;
        let set = guard.get_or_insert_with(HashSet::new);
        if !set.insert(uuid.to_string()) {
            return Err(other(tr!("正在缓存这个仓库的历史")));
        }
        Ok(BuildGuard(uuid.to_string()))
    }
}

impl Drop for BuildGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = BUILDING.lock() {
            if let Some(set) = guard.as_mut() {
                set.remove(&self.0);
            }
        }
    }
}

pub fn status_of_file(file: &Path, uuid: &str) -> CacheStatus {
    let mut status = CacheStatus { state: "none".into(), uuid: uuid.to_string(), building: is_building(uuid), ..CacheStatus::default() };
    if !file.is_file() {
        return status;
    }
    let Ok(conn) = open(file) else { return status };
    let count: u64 = conn.query_row("SELECT count(*) FROM revs", [], |r| r.get::<_, i64>(0)).map(|n| n as u64).unwrap_or(0);
    let last: u64 = meta_get(&conn, "synced_rev").and_then(|v| v.parse().ok()).unwrap_or(0);
    status.root = meta_get(&conn, "root").unwrap_or_default();
    status.last_rev = last;
    status.head_rev = meta_get(&conn, "head_rev").and_then(|v| v.parse().ok()).unwrap_or(last);
    status.revision_count = count;
    status.size_bytes = file_size(file);
    status.updated_at = meta_get(&conn, "updated_at");
    status.state = if last == 0 {
        "none"
    } else if last >= status.head_rev {
        "complete"
    } else {
        "partial"
    }
    .into();
    status
}

/// Every cache on this computer.
pub fn list_all(config_dir: &Path) -> Vec<CacheStatus> {
    let Ok(entries) = std::fs::read_dir(config_dir.join(DIR)) else { return Vec::new() };
    let mut all: Vec<CacheStatus> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let uuid = name.strip_suffix(".sqlite")?.to_string();
            Some(status_of_file(&e.path(), &uuid))
        })
        .collect();
    all.sort_by(|a, b| a.root.cmp(&b.root));
    all
}

/// Delete one cache (by repository UUID) or, with None, all of them. Returns how many were removed.
pub fn clear(config_dir: &Path, uuid: Option<&str>) -> Result<u32, CommandError> {
    let files: Vec<PathBuf> = match uuid {
        Some(u) => vec![cache_file(config_dir, u)?],
        None => std::fs::read_dir(config_dir.join(DIR)).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "sqlite")).collect()).unwrap_or_default(),
    };
    let mut removed = 0;
    for file in files {
        if uuid.is_none() {
            if let Some(u) = file.file_stem().and_then(|s| s.to_str()) {
                if is_building(u) {
                    continue;
                }
            }
        } else if let Some(u) = uuid {
            if is_building(u) {
                return Err(other(tr!("正在缓存这个仓库的历史，先暂停再清除")));
            }
        }
        let mut gone = false;
        for suffix in ["", "-wal", "-shm", "-journal"] {
            gone |= std::fs::remove_file(format!("{}{suffix}", file.display())).is_ok() && suffix.is_empty();
        }
        if gone {
            removed += 1;
        }
    }
    Ok(removed)
}

// ---- filling ------------------------------------------------------------------------------------

/// What `svn info` says about the working copy that the cache needs.
#[derive(Debug, Clone)]
pub struct RepoRef {
    pub uuid: String,
    pub root: String,
    /// The working copy's address.
    pub url: String,
}

impl RepoRef {
    /// The folder the working copy shows, as a repository path (`/trunk`), percent-decoded.
    pub fn path_in_repo(&self) -> String {
        let rest = self.url.strip_prefix(&self.root).unwrap_or("");
        let decoded = percent_decode(rest);
        if decoded.is_empty() {
            "/".to_string()
        } else if decoded.starts_with('/') {
            decoded
        } else {
            format!("/{decoded}")
        }
    }
}

fn insert_entries(conn: &mut Connection, entries: &[SvnLogEntry]) -> Result<(), CommandError> {
    let tx = conn.transaction().map_err(db_error)?;
    {
        let mut rev = tx.prepare("INSERT OR REPLACE INTO revs(rev, author, date, ts, message) VALUES(?1, ?2, ?3, ?4, ?5)").map_err(db_error)?;
        let mut clear = tx.prepare("DELETE FROM paths WHERE rev = ?1").map_err(db_error)?;
        let mut path = tx.prepare("INSERT INTO paths(rev, path, action, kind, copyfrom_path, copyfrom_rev) VALUES(?1, ?2, ?3, ?4, ?5, ?6)").map_err(db_error)?;
        for e in entries {
            rev.execute(params![e.revision as i64, e.author, e.date, date_ts(&e.date), e.message]).map_err(db_error)?;
            clear.execute([e.revision as i64]).map_err(db_error)?;
            for p in &e.changed_paths {
                path.execute(params![e.revision as i64, p.path, p.action, p.kind, p.copyfrom_path, p.copyfrom_rev.map(|r| r as i64)]).map_err(db_error)?;
            }
        }
    }
    tx.commit().map_err(db_error)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncMode {
    /// Fill from the first missing revision to the newest (a first fill, a resumed one or an update).
    Fill,
    /// Delete the cache and fill it again.
    Rebuild,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncOptions {
    pub mode: SyncMode,
    /// Revisions per `svn log` call.
    pub batch: u64,
}

impl SyncOptions {
    pub fn new(mode: SyncMode) -> Self {
        SyncOptions { mode, batch: BATCH }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Progress {
    pub uuid: String,
    pub done: u64,
    pub total: u64,
}

/// Fill the cache of `repo` up to `head`. `on_progress` sees the state after each batch. Stops with
/// `cancelled` after the batch that is running when a cancel arrives (that batch is dropped, the
/// earlier ones stay).
pub async fn sync(
    config_dir: &Path,
    repo: &RepoRef,
    head: u64,
    session: &NetSession,
    options: SyncOptions,
    cancel: &CancelHandle,
    mut on_progress: impl FnMut(Progress),
) -> Result<CacheStatus, SvnError> {
    let to_svn = |e: CommandError| SvnError::Structured(Box::new(e));
    let _guard = BuildGuard::take(&repo.uuid).map_err(to_svn)?;
    let file = cache_file(config_dir, &repo.uuid).map_err(to_svn)?;
    if options.mode == SyncMode::Rebuild {
        clear(config_dir, None).ok();
        let _ = clear_one_file(&file);
    }
    let mut conn = open(&file).map_err(to_svn)?;
    meta_set(&conn, "uuid", &repo.uuid).map_err(to_svn)?;
    meta_set(&conn, "root", &repo.root).map_err(to_svn)?;
    meta_set(&conn, "head_rev", &head.to_string()).map_err(to_svn)?;
    let mut done: u64 = meta_get(&conn, "synced_rev").and_then(|v| v.parse().ok()).unwrap_or(0);
    on_progress(Progress { uuid: repo.uuid.clone(), done, total: head });
    while done < head {
        let from = done + 1;
        let to = (done + options.batch.max(1)).min(head);
        let range = format!("{from}:{to}");
        let args = session.build(&["log", "--xml", "-v", "-r", &range], &[&repo.root]);
        let xml = session.stream(&args, None, Some(cancel), |_| {}).await?;
        let entries = parse_log_xml(&xml)?;
        insert_entries(&mut conn, &entries).map_err(to_svn)?;
        meta_set(&conn, "synced_rev", &to.to_string()).map_err(to_svn)?;
        meta_set(&conn, "updated_at", &utc_now()).map_err(to_svn)?;
        done = to;
        on_progress(Progress { uuid: repo.uuid.clone(), done, total: head });
    }
    meta_set(&conn, "updated_at", &utc_now()).map_err(to_svn)?;
    drop(conn);
    drop(_guard);
    Ok(status_of_file(&file, &repo.uuid))
}

fn clear_one_file(file: &Path) -> std::io::Result<()> {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let p = format!("{}{suffix}", file.display());
        if Path::new(&p).exists() {
            std::fs::remove_file(p)?;
        }
    }
    Ok(())
}

/// A cancel handle for one fill (`svn_cancel("history_cache")`).
pub fn cancel_handle() -> CancelHandle {
    register_cancel("history_cache")
}

// ---- search -------------------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Range {
    pub since_days: Option<u32>,
    /// `YYYY-MM-DD`, inclusive (UTC days).
    pub from_date: Option<String>,
    pub to_date: Option<String>,
    pub from_rev: Option<u64>,
    pub to_rev: Option<u64>,
}

impl Range {
    fn is_empty(&self) -> bool {
        self.since_days.is_none() && self.from_date.is_none() && self.to_date.is_none() && self.from_rev.is_none() && self.to_rev.is_none()
    }

    /// `(oldest ts, newest ts)` bounds.
    fn ts_bounds(&self) -> Result<(Option<i64>, Option<i64>), CommandError> {
        let mut low = self.since_days.map(|d| now_secs() - i64::from(d) * 86_400);
        let mut high = None;
        if let Some(d) = &self.from_date {
            let ts = parse_utc(&format!("{d}T00:00:00Z")).ok_or_else(|| invalid(tr!("日期不对：{d}", d)))?;
            low = Some(low.map_or(ts, |l| l.max(ts)));
        }
        if let Some(d) = &self.to_date {
            high = Some(parse_utc(&format!("{d}T00:00:00Z")).ok_or_else(|| invalid(tr!("日期不对：{d}", d)))? + 86_400 - 1);
        }
        Ok((low, high))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fields {
    pub message: bool,
    pub author: bool,
    pub path: bool,
    pub revision: bool,
}

impl Fields {
    pub fn parse(names: &[String]) -> Result<Fields, CommandError> {
        if names.is_empty() {
            return Ok(Fields { message: true, author: true, path: true, revision: true });
        }
        let mut f = Fields { message: false, author: false, path: false, revision: false };
        for n in names {
            match n.as_str() {
                "message" => f.message = true,
                "author" => f.author = true,
                "path" => f.path = true,
                "revision" => f.revision = true,
                other => return Err(invalid(tr!("不认识的搜索范围：{other}", other))),
            }
        }
        Ok(f)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    #[serde(flatten)]
    pub entry: SvnLogEntry,
    /// Which fields matched: `message`, `author`, `path`, `revision`.
    pub matched: Vec<&'static str>,
    /// The changed paths that matched (for the line under the entry).
    pub matched_paths: Vec<String>,
}

/// `4790` / `r4790`.
pub fn revision_query(query: &str) -> Option<u64> {
    let q = query.trim();
    q.strip_prefix(['r', 'R']).unwrap_or(q).parse().ok().filter(|_| q.chars().rev().take(1).all(|c| c.is_ascii_digit()))
}

/// Test one entry against the query; None when it does not match.
pub fn match_entry(entry: &SvnLogEntry, query_lower: &str, rev_query: Option<u64>, fields: Fields) -> Option<Hit> {
    let mut matched = Vec::new();
    let mut matched_paths = Vec::new();
    if fields.revision && rev_query == Some(entry.revision) {
        matched.push("revision");
    }
    if fields.message && lower(&entry.message).contains(query_lower) {
        matched.push("message");
    }
    if fields.author && lower(&entry.author).contains(query_lower) {
        matched.push("author");
    }
    if fields.path {
        matched_paths = entry.changed_paths.iter().filter(|p| lower(&p.path).contains(query_lower)).map(|p| p.path.clone()).collect();
        if !matched_paths.is_empty() {
            matched.push("path");
        }
    }
    (!matched.is_empty()).then(|| Hit { entry: entry.clone(), matched, matched_paths })
}

/// Does the entry touch the repository path `scope` (a path inside it, the path itself, or a
/// parent that was copied or deleted)?
pub fn touches_scope(entry: &SvnLogEntry, scope: &str) -> bool {
    let scope = scope.trim_end_matches('/');
    if scope.is_empty() {
        return true;
    }
    entry.changed_paths.iter().any(|p| {
        let path = p.path.trim_end_matches('/');
        let inside = path == scope || path.strip_prefix(scope).is_some_and(|r| r.starts_with('/'));
        // A parent counts when it was replaced, deleted or copied (the scope came or went with it),
        // not when it was only created or had a property changed.
        let parent = scope.strip_prefix(path).is_some_and(|r| r.starts_with('/')) && (matches!(p.action.as_str(), "D" | "R") || p.copyfrom_path.is_some());
        inside || parent
    })
}

#[derive(Debug, Clone)]
pub struct SearchSpec {
    pub query: String,
    pub fields: Fields,
    pub range: Range,
    pub limit: usize,
    pub offset: usize,
    /// A repository path to limit the search to (`/trunk`); None for the whole repository.
    pub scope: Option<String>,
}

pub fn check_query(query: &str) -> Result<String, CommandError> {
    let q = query.trim();
    if q.is_empty() {
        return Err(invalid(tr!("要输入搜索的内容")));
    }
    Ok(q.to_string())
}

#[derive(Debug, Clone, Serialize)]
pub struct CacheSearch {
    pub hits: Vec<Hit>,
    /// Matches in the range.
    pub total: u64,
    /// Matches outside the range (when a range was given).
    pub outside_range: u64,
}

fn load_entry(conn: &Connection, rev: i64) -> Result<SvnLogEntry, CommandError> {
    let (author, date, message): (String, String, String) =
        conn.query_row("SELECT author, date, message FROM revs WHERE rev = ?1", [rev], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(db_error)?;
    let mut stmt = conn.prepare("SELECT path, action, kind, copyfrom_path, copyfrom_rev FROM paths WHERE rev = ?1 ORDER BY rowid").map_err(db_error)?;
    let changed_paths = stmt
        .query_map([rev], |r| {
            Ok(SvnLogPath { path: r.get(0)?, action: r.get(1)?, kind: r.get(2)?, copyfrom_path: r.get(3)?, copyfrom_rev: r.get::<_, Option<i64>>(4)?.map(|v| v as u64) })
        })
        .map_err(db_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_error)?;
    Ok(SvnLogEntry { revision: rev as u64, author, date, message, changed_paths })
}

/// The WHERE clause and its parameters of a cache search.
fn where_clause(spec: &SearchSpec, rev_query: Option<u64>, with_range: bool) -> Result<(String, Vec<rusqlite::types::Value>), CommandError> {
    use rusqlite::types::Value;
    let q = lower(spec.query.trim());
    let mut any: Vec<String> = Vec::new();
    let mut args: Vec<Value> = Vec::new();
    if spec.fields.message {
        any.push("instr(ulower(revs.message), ?) > 0".into());
        args.push(Value::Text(q.clone()));
    }
    if spec.fields.author {
        any.push("instr(ulower(revs.author), ?) > 0".into());
        args.push(Value::Text(q.clone()));
    }
    if spec.fields.path {
        any.push("EXISTS (SELECT 1 FROM paths p WHERE p.rev = revs.rev AND instr(ulower(p.path), ?) > 0)".into());
        args.push(Value::Text(q));
    }
    if spec.fields.revision {
        if let Some(n) = rev_query {
            any.push("revs.rev = ?".into());
            args.push(Value::Integer(n as i64));
        }
    }
    if any.is_empty() {
        return Err(invalid(tr!("没有可搜索的范围")));
    }
    let mut parts = vec![format!("({})", any.join(" OR "))];
    if let Some(scope) = spec.scope.as_deref().map(|s| s.trim_end_matches('/')).filter(|s| !s.is_empty()) {
        // The entry touches the scope: a path inside it, the scope itself, or a parent of it that was
        // replaced, deleted or copied.
        parts.push(
            "EXISTS (SELECT 1 FROM paths s WHERE s.rev = revs.rev AND (s.path = ? OR substr(s.path, 1, length(?) + 1) = ? || '/' OR (substr(?, 1, length(s.path) + 1) = s.path || '/' AND (s.action IN ('D', 'R') OR s.copyfrom_path IS NOT NULL))))".to_string(),
        );
        for _ in 0..4 {
            args.push(Value::Text(scope.to_string()));
        }
    }
    if with_range {
        let (low, high) = spec.range.ts_bounds()?;
        if let Some(l) = low {
            parts.push("revs.ts >= ?".into());
            args.push(Value::Integer(l));
        }
        if let Some(h) = high {
            parts.push("revs.ts <= ?".into());
            args.push(Value::Integer(h));
        }
        if let Some(r) = spec.range.from_rev {
            parts.push("revs.rev >= ?".into());
            args.push(Value::Integer(r as i64));
        }
        if let Some(r) = spec.range.to_rev {
            parts.push("revs.rev <= ?".into());
            args.push(Value::Integer(r as i64));
        }
    }
    Ok((parts.join(" AND "), args))
}

/// Search the cache of `uuid`.
pub fn search_cache(config_dir: &Path, uuid: &str, spec: &SearchSpec) -> Result<CacheSearch, CommandError> {
    let file = cache_file(config_dir, uuid)?;
    if !file.is_file() {
        return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("还没有这个仓库的历史缓存")));
    }
    let conn = open(&file)?;
    let rev_query = revision_query(&spec.query);
    let q = lower(spec.query.trim());
    let (clause, args) = where_clause(spec, rev_query, true)?;
    let total = conn.query_row(&format!("SELECT count(*) FROM revs WHERE {clause}"), params_from_iter(args.iter()), |r| r.get::<_, i64>(0)).map_err(db_error)? as u64;
    let outside_range = if spec.range.is_empty() {
        0
    } else {
        let (all_clause, all_args) = where_clause(spec, rev_query, false)?;
        let all = conn.query_row(&format!("SELECT count(*) FROM revs WHERE {all_clause}"), params_from_iter(all_args.iter()), |r| r.get::<_, i64>(0)).map_err(db_error)? as u64;
        all.saturating_sub(total)
    };
    let mut page_args = args;
    page_args.push(rusqlite::types::Value::Integer(spec.limit as i64));
    page_args.push(rusqlite::types::Value::Integer(spec.offset as i64));
    let mut stmt = conn.prepare(&format!("SELECT rev FROM revs WHERE {clause} ORDER BY rev DESC LIMIT ? OFFSET ?")).map_err(db_error)?;
    let revs: Vec<i64> = stmt.query_map(params_from_iter(page_args.iter()), |r| r.get(0)).map_err(db_error)?.collect::<Result<_, _>>().map_err(db_error)?;
    let mut hits = Vec::with_capacity(revs.len());
    for rev in revs {
        let entry = load_entry(&conn, rev)?;
        let hit = match_entry(&entry, &q, rev_query, spec.fields).unwrap_or(Hit { entry, matched: Vec::new(), matched_paths: Vec::new() });
        hits.push(hit);
    }
    Ok(CacheSearch { hits, total, outside_range })
}

/// Cut `svn log --xml -v` output into one `<logentry>` at a time. Feed lines; get an entry each time
/// its end tag arrives.
#[derive(Default)]
pub struct EntrySplitter {
    buffer: String,
}

impl EntrySplitter {
    pub fn push_line(&mut self, line: &str) -> Option<Result<SvnLogEntry, SvnError>> {
        let trimmed = line.trim();
        if self.buffer.is_empty() && !trimmed.starts_with("<logentry") {
            return None;
        }
        self.buffer.push_str(line);
        self.buffer.push('\n');
        if trimmed == "</logentry>" {
            let xml = format!("<log>{}</log>", std::mem::take(&mut self.buffer));
            return Some(parse_log_xml(&xml).and_then(|mut v| v.pop().ok_or_else(|| SvnError::ParseError(tr!("空的日志条目")))));
        }
        None
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerBatch {
    pub hits: Vec<Hit>,
    /// The revision the search has reached (it goes from the newest down).
    pub scanned_rev: u64,
    pub scanned: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerSearch {
    pub hits: Vec<Hit>,
    /// Every revision was looked at (no stop because the page was full).
    pub complete: bool,
    pub scanned_rev: u64,
    pub scanned: u64,
    pub found: u64,
}

/// Search the server's log: `svn log -v` of `url`, newest first, filtered here. Stops once
/// `offset + limit` hits are found (`complete` false) or when the range's lower bound is passed.
/// `on_batch` gets the hits found since the last call, about every 25 revisions and at the end.
pub async fn search_server(
    session: &NetSession,
    url: &str,
    spec: &SearchSpec,
    cancel: &CancelHandle,
    mut on_batch: impl FnMut(ServerBatch),
) -> Result<ServerSearch, SvnError> {
    let to_svn = |e: CommandError| SvnError::Structured(Box::new(e));
    let rev_query = revision_query(&spec.query);
    let q = lower(spec.query.trim());
    let (low_ts, high_ts) = spec.range.ts_bounds().map_err(to_svn)?;
    let wanted = spec.offset + spec.limit;
    let top = spec.range.to_rev.map(|r| r.to_string()).unwrap_or_else(|| "HEAD".into());
    let bottom = spec.range.from_rev.unwrap_or(1).max(1).to_string();
    let range = format!("{top}:{bottom}");
    let args = session.build(&["log", "--xml", "-v", "-r", &range], &[url]);

    let mut splitter = EntrySplitter::default();
    let mut scanned: u64 = 0;
    let mut scanned_rev: u64 = 0;
    let mut found: u64 = 0;
    let mut page: Vec<Hit> = Vec::new();
    let mut unsent: Vec<Hit> = Vec::new();
    let mut page_full = false;
    let mut range_passed = false;
    let mut parse_error: Option<SvnError> = None;
    let result = session
        .stream(&args, None, Some(cancel), |line| {
            // Lines that were already read when the stop was asked for are not part of the result.
            if page_full || range_passed || parse_error.is_some() {
                return;
            }
            let Some(parsed) = splitter.push_line(line) else { return };
            let entry = match parsed {
                Ok(e) => e,
                Err(e) => {
                    parse_error.get_or_insert(e);
                    cancel.request_stop();
                    return;
                }
            };
            let ts = date_ts(&entry.date);
            if low_ts.is_some_and(|l| ts < l) {
                // Older than the range: everything after is older still.
                range_passed = true;
                cancel.request_stop();
                return;
            }
            scanned += 1;
            scanned_rev = entry.revision;
            if high_ts.is_some_and(|h| ts > h) {
                return;
            }
            if let Some(hit) = match_entry(&entry, &q, rev_query, spec.fields) {
                found += 1;
                if found as usize > spec.offset && page.len() < spec.limit {
                    page.push(hit.clone());
                    unsent.push(hit);
                }
                if found as usize >= wanted {
                    page_full = true;
                    cancel.request_stop();
                }
            }
            if scanned.is_multiple_of(25) && !unsent.is_empty() {
                on_batch(ServerBatch { hits: std::mem::take(&mut unsent), scanned_rev, scanned });
            }
        })
        .await;
    if let Some(e) = parse_error {
        return Err(e);
    }
    match result {
        Ok(_) => {}
        // We stopped it ourselves (page full or range passed): a result, not a failure. A cancel
        // from outside has neither mark and stays an error.
        Err(SvnError::Cancelled) if page_full || range_passed => {}
        Err(e) => return Err(e),
    }
    if !unsent.is_empty() {
        on_batch(ServerBatch { hits: std::mem::take(&mut unsent), scanned_rev, scanned });
    }
    Ok(ServerSearch { hits: page, complete: !page_full, scanned_rev, scanned, found })
}

/// `std::time::Instant` based timer for the reply.
pub fn millis_since(start: Instant) -> u64 {
    start.elapsed().as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(rev: u64, action: &str, path: &str, copyfrom: Option<&str>) -> SvnLogEntry {
        SvnLogEntry {
            revision: rev,
            author: "a".into(),
            date: "2026-12-01T10:00:00.000000Z".into(),
            message: format!("note {rev}"),
            changed_paths: vec![SvnLogPath { path: path.into(), action: action.into(), kind: "dir".into(), copyfrom_path: copyfrom.map(str::to_string), copyfrom_rev: copyfrom.map(|_| 1) }],
        }
    }

    #[test]
    fn a_parent_that_was_deleted_or_copied_touches_the_scope_but_one_that_was_only_created_does_not() {
        let entries = [
            entry(1, "A", "/trunk", None),
            entry(2, "M", "/trunk", None),
            entry(3, "D", "/trunk", None),
            entry(4, "A", "/trunk", Some("/branches/x")),
            entry(5, "R", "/trunk", None),
            entry(6, "M", "/trunk/billing/a.py", None),
        ];
        let dir = tempfile::tempdir().unwrap();
        let file = cache_file(dir.path(), "u-1").unwrap();
        let mut conn = open(&file).unwrap();
        insert_entries(&mut conn, &entries).unwrap();
        drop(conn);
        let mut spec = SearchSpec { query: "note".into(), fields: Fields::parse(&["message".to_string()]).unwrap(), range: Range::default(), limit: 50, offset: 0, scope: Some("/trunk/billing".into()) };
        let from_cache: Vec<u64> = search_cache(dir.path(), "u-1", &spec).unwrap().hits.iter().map(|h| h.entry.revision).collect();
        let in_memory: Vec<u64> = entries.iter().rev().filter(|e| touches_scope(e, "/trunk/billing")).map(|e| e.revision).collect();
        assert_eq!(from_cache, [6, 5, 4, 3]);
        assert_eq!(in_memory, from_cache);
        spec.scope = Some("/trunk".into());
        assert_eq!(search_cache(dir.path(), "u-1", &spec).unwrap().total, 6);
        spec.scope = Some("/".into());
        assert_eq!(search_cache(dir.path(), "u-1", &spec).unwrap().total, 6);
    }

    #[test]
    fn entries_are_cut_from_a_line_stream() {
        let xml = "<?xml version=\"1.0\"?>\n<log>\n<logentry\n   revision=\"3\">\n<author>bob</author>\n<date>2026-12-01T10:00:00.000000Z</date>\n<msg>a &amp; b</msg>\n</logentry>\n<logentry\n   revision=\"2\">\n<author>al</author>\n<date>2026-11-01T10:00:00.000000Z</date>\n<msg>x</msg>\n</logentry>\n</log>\n";
        let mut splitter = EntrySplitter::default();
        let got: Vec<SvnLogEntry> = xml.lines().filter_map(|l| splitter.push_line(l)).map(Result::unwrap).collect();
        assert_eq!(got.iter().map(|e| (e.revision, e.message.as_str())).collect::<Vec<_>>(), [(3, "a & b"), (2, "x")]);
    }
}
