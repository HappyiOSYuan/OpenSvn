// The timeline: the history of files and folders as points on lanes. OpenSvn original code.
//
// One lane per target. A point is a commit that touched the target, with what it did to it: added,
// changed, renamed (moved), copied (a branch point) or deleted. History is followed through renames
// and copies (no `--stop-on-copy`), so the lane goes on under the old name. Entries come from the
// history cache (2.4.0) when it is complete, else from `svn log -v --xml`; either way they go through
// the same `step`.

use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::access::history;
use crate::svn::branches::{join_url, percent_decode, target_at};
use crate::svn::error::CommandError;
use crate::svn::executor::SvnError;
use crate::svn::net::NetSession;
use crate::svn::parser::parse_log_xml;
use crate::svn::types::SvnLogEntry;

pub const DEFAULT_LIMIT: u32 = 200;
pub const MAX_LIMIT: u32 = 1000;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CopyFrom {
    pub path: String,
    pub rev: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Point {
    pub rev: u64,
    pub author: String,
    pub date: String,
    /// The first line of the commit message.
    pub message: String,
    /// `add`, `modify`, `replace`, `rename`, `copy` or `delete`.
    pub action: String,
    /// The path of the target in this revision (repository path).
    pub path: String,
    /// `file`, `dir` or empty.
    pub kind: String,
    /// `rename` / `copy`: the path it came from.
    pub old_path: Option<String>,
    /// `rename` / `copy`: where the copy came from (path and revision).
    pub copy_from: Option<CopyFrom>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RenameRef {
    pub rev: u64,
    pub old_path: String,
    pub new_path: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CopyRef {
    pub rev: u64,
    pub path: String,
    pub from_path: String,
    pub from_rev: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DeleteRef {
    pub rev: u64,
    pub path: String,
}

fn first_line(message: &str) -> String {
    message.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_string()
}

/// The point `entry` makes on the lane of `cur`, and the path the lane goes on with (older commits
/// know the target under that path).
pub fn step(cur: &str, entry: &SvnLogEntry) -> (Point, String) {
    let paths = &entry.changed_paths;
    let exact = paths.iter().find(|p| p.path == cur);
    // The nearest folder above that was added / replaced / deleted in this commit.
    let parent = paths
        .iter()
        .filter(|p| matches!(p.action.as_str(), "A" | "R" | "D") && cur.len() > p.path.len() && cur.starts_with(&p.path) && cur.as_bytes()[p.path.len()] == b'/')
        .max_by_key(|p| p.path.len());
    let moved_away = |from: &str| paths.iter().any(|q| q.action == "D" && q.path == from);
    let mut point = Point {
        rev: entry.revision,
        author: entry.author.clone(),
        date: entry.date.clone(),
        message: first_line(&entry.message),
        action: "modify".into(),
        path: cur.to_string(),
        kind: exact.map(|p| p.kind.clone()).unwrap_or_default(),
        old_path: None,
        copy_from: None,
    };
    let mut next = cur.to_string();
    match (exact, parent) {
        (Some(p), _) => match p.action.as_str() {
            "A" | "R" if p.copyfrom_path.is_some() => {
                let from = p.copyfrom_path.clone().unwrap_or_default();
                point.action = if moved_away(&from) { "rename" } else { "copy" }.into();
                point.copy_from = Some(CopyFrom { path: from.clone(), rev: p.copyfrom_rev.unwrap_or(0) });
                point.old_path = Some(from.clone());
                next = from;
            }
            "A" => point.action = "add".into(),
            "D" => point.action = "delete".into(),
            "R" => point.action = "replace".into(),
            _ => {}
        },
        (None, Some(p)) => match (p.action.as_str(), &p.copyfrom_path) {
            ("D", _) => point.action = "delete".into(),
            (_, Some(from)) => {
                let old = format!("{}{}", from, &cur[p.path.len()..]);
                point.action = if moved_away(from) { "rename" } else { "copy" }.into();
                point.copy_from = Some(CopyFrom { path: old.clone(), rev: p.copyfrom_rev.unwrap_or(0) });
                point.old_path = Some(old.clone());
                next = old;
            }
            _ => point.action = "add".into(),
        },
        (None, None) => {}
    }
    (point, next)
}

/// One lane to read.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TargetSpec {
    /// A path relative to the working copy (`path` of the call).
    #[serde(default)]
    pub path: Option<String>,
    /// Or a repository address (a file on a branch, ...).
    #[serde(default)]
    pub url: Option<String>,
    /// Continue a lane: the repository path it had (`next_path` of the last answer).
    #[serde(default)]
    pub before_path: Option<String>,
    /// Continue a lane: the revision `before_path` is valid at (`next_peg`).
    #[serde(default)]
    pub peg: Option<u64>,
    /// Continue a lane of an address: the repository root (`root` of the last answer).
    #[serde(default)]
    pub root: Option<String>,
}

impl TargetSpec {
    pub fn label(&self) -> String {
        self.url.clone().or_else(|| self.path.clone()).unwrap_or_default()
    }
}

impl<'de> Deserialize<'de> for TargetRaw {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Text(String),
            Spec(TargetSpec),
        }
        Ok(TargetRaw(match Raw::deserialize(d)? {
            Raw::Text(t) if t.contains("://") => TargetSpec { url: Some(t), ..TargetSpec::default() },
            Raw::Text(t) => TargetSpec { path: Some(t), ..TargetSpec::default() },
            Raw::Spec(s) => s,
        }))
    }
}

/// A target as the frontend sends it: a string (path or address) or an object (`TargetSpec`).
#[derive(Debug, Clone)]
pub struct TargetRaw(pub TargetSpec);

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Lane {
    /// The target as it was given.
    pub target: String,
    pub name: String,
    /// The repository path the lane starts at.
    pub repo_path: String,
    pub url: String,
    /// The repository root address.
    pub root: String,
    pub kind: String,
    pub points: Vec<Point>,
    pub renames: Vec<RenameRef>,
    pub copies: Vec<CopyRef>,
    pub deletions: Vec<DeleteRef>,
    /// There are older commits: ask again with `before_rev` = `next_before` (and `next_path` / `next_peg`).
    pub has_more: bool,
    pub next_before: Option<u64>,
    pub next_path: Option<String>,
    pub next_peg: Option<u64>,
    pub from_cache: bool,
    /// The cache was used but the newest commits could not be asked for.
    pub cache_stale: bool,
    /// Why this lane has nothing (the path is not in the repository, ...).
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TimelineResult {
    pub lanes: Vec<Lane>,
}

fn lane_of(target: &str, repo_path: &str, url: &str) -> Lane {
    Lane {
        target: target.to_string(),
        name: repo_path.rsplit('/').find(|s| !s.is_empty()).unwrap_or("").to_string(),
        repo_path: repo_path.to_string(),
        url: url.to_string(),
        root: String::new(),
        kind: String::new(),
        points: Vec::new(),
        renames: Vec::new(),
        copies: Vec::new(),
        deletions: Vec::new(),
        has_more: false,
        next_before: None,
        next_path: None,
        next_peg: None,
        from_cache: false,
        cache_stale: false,
        error: None,
    }
}

fn finish_lane(lane: &mut Lane) {
    for p in &lane.points {
        match p.action.as_str() {
            "rename" => lane.renames.push(RenameRef { rev: p.rev, old_path: p.old_path.clone().unwrap_or_default(), new_path: p.path.clone() }),
            "copy" => {
                if let Some(c) = &p.copy_from {
                    lane.copies.push(CopyRef { rev: p.rev, path: p.path.clone(), from_path: c.path.clone(), from_rev: c.rev });
                }
            }
            "delete" => lane.deletions.push(DeleteRef { rev: p.rev, path: p.path.clone() }),
            _ => {}
        }
    }
    if lane.kind.is_empty() {
        lane.kind = lane.points.iter().find(|p| !p.kind.is_empty()).map(|p| p.kind.clone()).unwrap_or_default();
    }
}

// ---- reading -------------------------------------------------------------------------------

/// What the walk of one lane starts from.
pub struct Start {
    pub root: String,
    pub repo_path: String,
    /// The revision the path is valid at (None: HEAD).
    pub peg: Option<u64>,
    /// Only commits before this one (a page after the first).
    pub before_rev: Option<u64>,
    pub limit: u32,
}

/// Server entries of `-r top:bottom` for the lane at `cur` (newest first), at most `count`.
#[allow(clippy::too_many_arguments)]
async fn log_server(net: &NetSession, start: &Start, cur: &str, peg: Option<u64>, top: Option<u64>, bottom: u64, count: u32, cwd: Option<&str>) -> Result<Vec<SvnLogEntry>, SvnError> {
    let target = target_at(&join_url(&start.root, cur), peg);
    let range = format!("{}:{}", top.map(|t| t.to_string()).unwrap_or_else(|| "HEAD".into()), bottom);
    let count = count.to_string();
    let args = net.build(&["log", "--xml", "-v", "-l", count.as_str(), "-r", range.as_str()], &[target.as_str()]);
    parse_log_xml(&net.run(&args, cwd).await?)
}

fn ancestors(path: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut p = path.trim_end_matches('/');
    while let Some(i) = p.rfind('/') {
        if i == 0 {
            break;
        }
        p = &p[..i];
        out.push(p.to_string());
    }
    out
}

/// The cache: the newest revision `<= top` that touched `cur` (the path itself, something below it,
/// or a folder above that was added, replaced or deleted).
fn cache_next(conn: &Connection, cur: &str, top: u64) -> Option<u64> {
    let anc = ancestors(cur);
    let marks = std::iter::repeat_n("?", anc.len()).collect::<Vec<_>>().join(",");
    let anc_clause = if anc.is_empty() { String::new() } else { format!(" OR (path IN ({marks}) AND action IN ('A','D','R'))") };
    let sql = format!("SELECT MAX(rev) FROM paths WHERE rev <= ? AND (path = ? OR (path >= ? AND path < ?){anc_clause})");
    let mut values: Vec<rusqlite::types::Value> = vec![
        rusqlite::types::Value::Integer(top as i64),
        cur.to_string().into(),
        format!("{cur}/").into(),
        format!("{cur}0").into(),
    ];
    values.extend(anc.into_iter().map(rusqlite::types::Value::from));
    conn.query_row(&sql, rusqlite::params_from_iter(values.iter()), |r| r.get::<_, Option<i64>>(0)).ok().flatten().map(|v| v as u64)
}

/// A complete history cache and the newest revision it holds.
#[derive(Clone)]
pub struct CacheHandle {
    pub conn: Arc<Mutex<Connection>>,
    pub last_rev: u64,
}

/// Read one lane.
pub async fn read_lane(
    net: &NetSession,
    start: &Start,
    cache: Option<&CacheHandle>,
    cwd: Option<&str>,
    lane: &mut Lane,
) -> Result<(), SvnError> {
    let limit = start.limit.clamp(1, MAX_LIMIT) as usize;
    let mut cur = start.repo_path.clone();
    // A later page reads from the revision just before the last point (or where the lane's path is valid).
    let top: Option<u64> = start.peg.or_else(|| start.before_rev.map(|b| b.saturating_sub(1)));
    let peg = top;
    if top == Some(0) {
        return Ok(());
    }
    let mut points: Vec<Point> = Vec::new();
    let mut has_more = false;
    let mut next_peg_hint: Option<u64> = None;

    // The newest commits the cache does not have yet (first page only).
    let mut cache_top = top;
    if let Some(CacheHandle { last_rev, .. }) = cache.cloned() {
        if start.before_rev.is_none() && start.peg.is_none() {
            lane.from_cache = true;
            match log_server(net, start, &cur, None, None, last_rev + 1, (limit + 1) as u32, cwd).await {
                Ok(tail) => {
                    for e in tail.iter().take(limit) {
                        let (p, next) = step(&cur, e);
                        next_peg_hint = p.copy_from.as_ref().map(|c| c.rev);
                        points.push(p);
                        cur = next;
                    }
                    has_more = tail.len() > limit;
                    if has_more {
                        // Not through the tail yet: the cache is not needed for this page.
                        cache_top = Some(0);
                    }
                }
                Err(SvnError::CommandFailed(t)) if t.contains("E160006") || t.contains("No such revision") => {}
                Err(SvnError::CommandFailed(_)) | Err(SvnError::Timeout) | Err(SvnError::SvnNotFound) => lane.cache_stale = true,
                Err(e) => return Err(e),
            }
            cache_top = cache_top.or(Some(last_rev));
        } else {
            lane.from_cache = true;
        }
    }

    match cache {
        Some(CacheHandle { conn, last_rev }) => {
            let last_rev = *last_rev;
            let mut t = cache_top.unwrap_or(last_rev).min(last_rev);
            let mut guard = 0usize;
            while !has_more && t > 0 && guard < 100_000 {
                guard += 1;
                let guard_conn = conn.lock().map_err(|_| SvnError::CommandFailed("历史缓存被占用".into()))?;
                let Some(rev) = cache_next(&guard_conn, &cur, t) else { break };
                if points.len() >= limit {
                    has_more = true;
                    break;
                }
                let entry = history::load_entry_for_timeline(&guard_conn, rev as i64).map_err(|e| SvnError::CommandFailed(e.message))?;
                drop(guard_conn);
                let (p, next) = step(&cur, &entry);
                next_peg_hint = p.copy_from.as_ref().map(|c| c.rev);
                points.push(p);
                cur = next;
                t = rev - 1;
            }
        }
        None => {
            let entries = log_server(net, start, &cur, peg, top, 1, (limit + 1) as u32, cwd).await?;
            has_more = entries.len() > limit;
            for e in entries.iter().take(limit) {
                let (p, next) = step(&cur, e);
                next_peg_hint = p.copy_from.as_ref().map(|c| c.rev);
                points.push(p);
                cur = next;
            }
        }
    }
    if let Some(last) = points.last() {
        lane.next_before = Some(last.rev);
        lane.next_path = Some(cur.clone());
        let plain = last.rev.saturating_sub(1);
        // A lane that went on under a copy source continues at the source's revision (the path may
        // not exist at the commit before the copy).
        lane.next_peg = Some(match (&last.copy_from, next_peg_hint) {
            (Some(_), Some(from_rev)) if from_rev < plain => from_rev,
            _ => plain,
        });
    }
    lane.has_more = has_more && lane.next_peg.unwrap_or(0) > 0;
    lane.points = points;
    finish_lane(lane);
    Ok(())
}

/// Where the lane of a spec starts: (root, repository path, url, peg).
pub fn start_of(root: &str, spec_path_in_repo: &str) -> (String, String) {
    (join_url(root, spec_path_in_repo), spec_path_in_repo.to_string())
}

/// The repository path of `url` below `root` (decoded).
pub fn repo_path_of_url(root: &str, url: &str) -> Option<String> {
    let rest = url.strip_prefix(root.trim_end_matches('/'))?;
    let decoded = percent_decode(rest);
    Some(if decoded.is_empty() { "/".to_string() } else if decoded.starts_with('/') { decoded } else { format!("/{decoded}") })
}

pub fn new_lane(target: &str, repo_path: &str, url: &str) -> Lane {
    lane_of(target, repo_path, url)
}

pub fn lane_error(lane: &mut Lane, error: &CommandError) {
    lane.error = Some(error.message.clone());
}

/// The complete history cache of a repository (and the newest revision it holds), when there is one.
pub fn cache_for(config_dir: &Path, uuid: &str) -> Option<CacheHandle> {
    let (conn, last_rev) = history::open_for_timeline(config_dir, uuid)?;
    Some(CacheHandle { conn: Arc::new(Mutex::new(conn)), last_rev })
}
