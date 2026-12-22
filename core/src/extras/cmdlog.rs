// The command log: every svn call `svn::executor` makes is written to one SQLite file
// (`<config dir>/cmdlog.sqlite`) with secrets masked before they are stored. OpenSvn original code.
//
// Recording never gets in the way of a call: any failure (no file, locked file, bad row) is dropped
// and the svn call goes on as if nothing was recorded. Binary output (`svn cat` of an image) is never
// stored, only its size.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use rusqlite::{params_from_iter, types::Value, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::svn::error::CommandError;
use crate::svn::executor::SvnError;

/// What a masked secret is replaced with.
pub const MASK: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";
/// One output (stdout or stderr) is kept up to this many bytes.
pub const MAX_OUTPUT_BYTES: usize = 64 * 1024;
pub const RETENTION_CHOICES: [u32; 3] = [7, 30, 90];
pub const DEFAULT_RETENTION_DAYS: u32 = 30;
const NOTE_MAX_CHARS: usize = 4000;
const SLOW_MS: i64 = 10_000;

// ---- masking -------------------------------------------------------------------------------

fn is_secret_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["password", "passphrase", "secret", "token"].iter().any(|w| n.contains(w))
}

/// `user:secret@host` inside any URL of `text`: the secret becomes the mask.
pub fn redact_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find("://") {
        let head_end = pos + 3;
        out.push_str(&rest[..head_end]);
        rest = &rest[head_end..];
        let seg_end = rest
            .find(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>'))
            .unwrap_or(rest.len());
        let segment = &rest[..seg_end];
        match segment.rfind('@') {
            Some(at) => {
                let userinfo = &segment[..at];
                match userinfo.split_once(':') {
                    Some((user, _)) => {
                        out.push_str(user);
                        out.push(':');
                        out.push_str(MASK);
                        out.push_str(&segment[at..]);
                    }
                    None => out.push_str(segment),
                }
            }
            None => out.push_str(segment),
        }
        rest = &rest[seg_end..];
    }
    out.push_str(rest);
    out
}

/// `FILE:SECTION:OPTION=VALUE` of `--config-option`: the value is masked when the option is a secret.
fn redact_config_option(value: &str) -> String {
    let Some((key, val)) = value.split_once('=') else { return redact_text(value) };
    let lower = val.to_ascii_lowercase();
    let secret_tunnel = key.to_ascii_lowercase().contains("tunnels") && (lower.contains("password") || lower.contains("passphrase"));
    if is_secret_name(key) || secret_tunnel {
        format!("{key}={MASK}")
    } else {
        redact_text(value)
    }
}

/// The arguments of one svn call with every secret masked: the value of `--password` (and any option
/// whose name says password / passphrase / secret / token), the password in a URL, secret
/// `--config-option` values.
pub fn redact_args(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut mask_next = false;
    let mut config_next = false;
    for arg in args {
        if mask_next {
            mask_next = false;
            out.push(MASK.to_string());
            continue;
        }
        if config_next {
            config_next = false;
            out.push(redact_config_option(arg));
            continue;
        }
        if arg == "--" || !arg.starts_with("--") {
            out.push(redact_text(arg));
            continue;
        }
        let (name, value) = match arg.split_once('=') {
            Some((n, v)) => (n, Some(v)),
            None => (arg.as_str(), None),
        };
        if name == "--config-option" {
            match value {
                Some(v) => out.push(format!("{name}={}", redact_config_option(v))),
                None => {
                    config_next = true;
                    out.push(arg.clone());
                }
            }
        } else if is_secret_name(name) && name != "--password-from-stdin" {
            match value {
                Some(_) => out.push(format!("{name}={MASK}")),
                None => {
                    mask_next = true;
                    out.push(arg.clone());
                }
            }
        } else {
            out.push(redact_text(arg));
        }
    }
    out
}

/// At most `max` bytes of `text`, cut at a character boundary; whether it was cut.
pub fn truncate_utf8(text: &str, max: usize) -> (String, bool) {
    if text.len() <= max {
        return (text.to_string(), false);
    }
    let mut end = max;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    (text[..end].to_string(), true)
}

/// The command as typed: `svn --non-interactive log "a b"`.
pub fn command_line(args: &[String]) -> String {
    let mut line = String::from("svn");
    for a in args {
        line.push(' ');
        if a.is_empty() || a.contains(|c: char| c.is_whitespace() || c == '"' || c == '\'') {
            line.push('"');
            line.push_str(&a.replace('"', "\\\""));
            line.push('"');
        } else {
            line.push_str(a);
        }
    }
    line
}

fn subcommand_of(args: &[String]) -> String {
    args.iter().find(|a| !a.starts_with('-')).cloned().unwrap_or_default()
}

fn wc_root_of(cwd: &str) -> Option<String> {
    let mut dir = Some(Path::new(cwd));
    let mut depth = 0;
    while let Some(d) = dir {
        if d.join(".svn").is_dir() {
            return Some(d.to_string_lossy().into_owned());
        }
        depth += 1;
        if depth > 40 {
            break;
        }
        dir = d.parent();
    }
    None
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

// ---- the file ------------------------------------------------------------------------------

pub struct Store {
    pub(crate) conn: Mutex<Connection>,
    file: PathBuf,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Filter {
    /// Only calls made in this working copy (its root).
    #[serde(default)]
    pub wc: Option<String>,
    /// Searched in the command, the output, the note and the working copy.
    #[serde(default)]
    pub query: Option<String>,
    /// `all` (default), `ok`, `failed` (failed and cancelled), `cancelled`, `running` or `slow` (over 10 seconds).
    #[serde(default)]
    pub result: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Item {
    pub id: i64,
    pub started_ms: i64,
    /// None while the call runs.
    pub duration_ms: Option<i64>,
    pub wc: Option<String>,
    pub cwd: Option<String>,
    pub subcommand: String,
    /// The masked command line.
    pub command: String,
    /// `ok`, `failed`, `cancelled` or `running`.
    pub result: String,
    pub has_note: bool,
    /// Size of binary output that was not stored.
    pub binary_size: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Entry {
    #[serde(flatten)]
    pub item: Item,
    /// The masked arguments (including the ones OpenSvn adds, such as `--non-interactive`).
    pub args: Vec<String>,
    pub stdout: String,
    pub stderr: String,
    /// The output was longer than 64 KB and cut.
    pub truncated: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Page {
    pub items: Vec<Item>,
    /// How many records match the filter.
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Stats {
    pub count: u64,
    pub size_bytes: u64,
}

fn db_err(e: rusqlite::Error) -> String {
    tr!("命令记录出错：{e}", e)
}

impl Store {
    pub fn open(file: &Path) -> Result<Store, String> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| tr!("无法创建目录：{e}", e))?;
        }
        let conn = Connection::open(file).map_err(db_err)?;
        conn.busy_timeout(std::time::Duration::from_secs(2)).map_err(db_err)?;
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        let _ = conn.pragma_update(None, "synchronous", "NORMAL");
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS cmdlog(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                started_ms INTEGER NOT NULL,
                duration_ms INTEGER,
                wc TEXT,
                cwd TEXT,
                subcommand TEXT NOT NULL,
                args TEXT NOT NULL,
                result TEXT NOT NULL,
                stdout TEXT NOT NULL DEFAULT '',
                stderr TEXT NOT NULL DEFAULT '',
                truncated INTEGER NOT NULL DEFAULT 0,
                binary_size INTEGER,
                note TEXT NOT NULL DEFAULT ''
             );
             CREATE INDEX IF NOT EXISTS cmdlog_started ON cmdlog(started_ms);",
        )
        .map_err(db_err)?;
        // Calls that were running when the last process ended never finished.
        let _ = conn.execute("UPDATE cmdlog SET result = 'cancelled' WHERE result = 'running'", []);
        Ok(Store { conn: Mutex::new(conn), file: file.to_path_buf() })
    }

    /// A new record in state `running`; None when it could not be written.
    pub fn begin(&self, args: &[String], cwd: Option<&str>) -> Option<i64> {
        let masked = redact_args(args);
        let args_json = serde_json::to_string(&masked).ok()?;
        let wc = cwd.and_then(wc_root_of);
        let conn = self.conn.lock().ok()?;
        conn.execute(
            "INSERT INTO cmdlog(started_ms, wc, cwd, subcommand, args, result) VALUES(?1, ?2, ?3, ?4, ?5, 'running')",
            rusqlite::params![now_ms(), wc, cwd, subcommand_of(&masked), args_json],
        )
        .ok()?;
        Some(conn.last_insert_rowid())
    }

    /// Close a record. `binary` stores only a size; text output is masked and cut to 64 KB.
    pub fn finish(&self, id: i64, duration_ms: i64, result: &str, stdout: &str, stderr: &str, binary: Option<usize>) {
        let (out, t1) = truncate_utf8(&redact_text(stdout), MAX_OUTPUT_BYTES);
        let (err, t2) = truncate_utf8(&redact_text(stderr), MAX_OUTPUT_BYTES);
        let Ok(conn) = self.conn.lock() else { return };
        let _ = conn.execute(
            "UPDATE cmdlog SET duration_ms = ?2, result = ?3, stdout = ?4, stderr = ?5, truncated = ?6, binary_size = ?7 WHERE id = ?1",
            rusqlite::params![id, duration_ms, result, out, err, i64::from(t1 || t2), binary.map(|b| b as i64)],
        );
    }

    /// Delete records older than `days` that have no note. Returns how many went.
    pub fn cleanup(&self, days: u32) -> usize {
        let cutoff = now_ms() - i64::from(days) * 86_400_000;
        let Ok(conn) = self.conn.lock() else { return 0 };
        conn.execute("DELETE FROM cmdlog WHERE started_ms < ?1 AND note = '' AND result != 'running'", [cutoff]).unwrap_or(0)
    }

    fn where_clause(filter: &Filter) -> (String, Vec<Value>) {
        let mut conds: Vec<String> = Vec::new();
        let mut args: Vec<Value> = Vec::new();
        if let Some(wc) = filter.wc.as_deref().filter(|w| !w.is_empty()) {
            conds.push("wc = ?".into());
            args.push(Value::Text(wc.to_string()));
        }
        if let Some(q) = filter.query.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
            let escaped = q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
            let like = format!("%{escaped}%");
            conds.push("(args LIKE ? ESCAPE '\\' OR stdout LIKE ? ESCAPE '\\' OR stderr LIKE ? ESCAPE '\\' OR note LIKE ? ESCAPE '\\' OR IFNULL(wc, '') LIKE ? ESCAPE '\\')".into());
            for _ in 0..5 {
                args.push(Value::Text(like.clone()));
            }
        }
        match filter.result.as_deref().unwrap_or("all") {
            "ok" => conds.push("result = 'ok'".into()),
            "failed" => conds.push("result IN ('failed', 'cancelled')".into()),
            "cancelled" => conds.push("result = 'cancelled'".into()),
            "running" => conds.push("result = 'running'".into()),
            "slow" => {
                conds.push("duration_ms > ?".into());
                args.push(Value::Integer(SLOW_MS));
            }
            _ => {}
        }
        if conds.is_empty() {
            (String::new(), args)
        } else {
            (format!(" WHERE {}", conds.join(" AND ")), args)
        }
    }

    pub fn list(&self, filter: &Filter, offset: u64, limit: u64) -> Result<Page, String> {
        let (clause, args) = Self::where_clause(filter);
        let conn = self.conn.lock().map_err(|_| tr!("命令记录被占用"))?;
        let total: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM cmdlog{clause}"), params_from_iter(args.iter()), |r| r.get(0))
            .map_err(db_err)?;
        let mut all = args;
        all.push(Value::Integer(limit.clamp(1, 500) as i64));
        all.push(Value::Integer(offset.min(i64::MAX as u64) as i64));
        let sql = format!("SELECT {ITEM_COLUMNS} FROM cmdlog{clause} ORDER BY id DESC LIMIT ? OFFSET ?");
        let mut stmt = conn.prepare(&sql).map_err(db_err)?;
        let items = stmt
            .query_map(params_from_iter(all.iter()), item_of)
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        Ok(Page { items, total: total.max(0) as u64 })
    }

    pub fn get(&self, id: i64) -> Result<Option<Entry>, String> {
        let conn = self.conn.lock().map_err(|_| tr!("命令记录被占用"))?;
        conn.query_row(&format!("SELECT {ITEM_COLUMNS}, stdout, stderr, truncated, note FROM cmdlog WHERE id = ?1"), [id], |r| {
            let item = item_of(r)?;
            let args: Vec<String> = serde_json::from_str(&r.get::<_, String>(9)?).unwrap_or_default();
            Ok(Entry {
                item,
                args,
                stdout: r.get(10)?,
                stderr: r.get(11)?,
                truncated: r.get::<_, i64>(12)? != 0,
                note: r.get(13)?,
            })
        })
        .optional()
        .map_err(db_err)
    }

    /// The note of a record (empty text removes it). False when the record is gone.
    pub fn set_note(&self, id: i64, text: &str) -> Result<bool, String> {
        let note: String = text.trim().chars().take(NOTE_MAX_CHARS).collect();
        let conn = self.conn.lock().map_err(|_| tr!("命令记录被占用"))?;
        Ok(conn.execute("UPDATE cmdlog SET note = ?2 WHERE id = ?1", rusqlite::params![id, note]).map_err(db_err)? > 0)
    }

    /// Delete every record (notes too). Returns how many.
    pub fn clear(&self) -> Result<u64, String> {
        let conn = self.conn.lock().map_err(|_| tr!("命令记录被占用"))?;
        let n = conn.execute("DELETE FROM cmdlog", []).map_err(db_err)?;
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;");
        Ok(n as u64)
    }

    pub fn stats(&self) -> Result<Stats, String> {
        let count: i64 = {
            let conn = self.conn.lock().map_err(|_| tr!("命令记录被占用"))?;
            conn.query_row("SELECT COUNT(*) FROM cmdlog", [], |r| r.get(0)).map_err(db_err)?
        };
        let size = ["", "-wal", "-shm"]
            .iter()
            .map(|s| std::fs::metadata(format!("{}{s}", self.file.display())).map(|m| m.len()).unwrap_or(0))
            .sum();
        Ok(Stats { count: count.max(0) as u64, size_bytes: size })
    }

    /// Every record matching the filter, oldest first, as masked text (`text`) or JSON.
    pub fn export(&self, filter: &Filter, format: &str) -> Result<String, String> {
        let (clause, args) = Self::where_clause(filter);
        let ids: Vec<i64> = {
            let conn = self.conn.lock().map_err(|_| tr!("命令记录被占用"))?;
            let mut stmt = conn.prepare(&format!("SELECT id FROM cmdlog{clause} ORDER BY id ASC")).map_err(db_err)?;
            let rows = stmt.query_map(params_from_iter(args.iter()), |r| r.get(0)).map_err(db_err)?.collect::<Result<Vec<i64>, _>>().map_err(db_err)?;
            rows
        };
        let mut entries = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(e) = self.get(id)? {
                entries.push(e);
            }
        }
        if format == "json" {
            let list: Vec<serde_json::Value> = entries
                .iter()
                .map(|e| {
                    let mut v = serde_json::to_value(e).unwrap_or(serde_json::Value::Null);
                    if let Some(o) = v.as_object_mut() {
                        for key in ["command", "stdout", "stderr", "note"] {
                            if let Some(s) = o.get(key).and_then(|s| s.as_str()).map(redact_text) {
                                o.insert(key.into(), serde_json::Value::String(s));
                            }
                        }
                    }
                    v
                })
                .collect();
            return serde_json::to_string_pretty(&list).map_err(|e| e.to_string());
        }
        let mut text = tr!("# OpenSvn 命令记录（密码已打码）\n");
        for e in &entries {
            let when = crate::server::timeutil::format_utc(e.item.started_ms / 1000);
            let took = e.item.duration_ms.map(|d| tr!("{seconds} 秒", seconds = format!("{:.2}", d as f64 / 1000.0))).unwrap_or_else(|| tr!("运行中"));
            text.push_str(&format!("\n[{when}] #{} {} {took}", e.item.id, e.item.result));
            if let Some(wc) = &e.item.wc {
                text.push_str(&tr!(" 工作副本：{wc}", wc));
            }
            text.push('\n');
            text.push_str(&format!("$ {}\n", redact_text(&e.item.command)));
            if let Some(size) = e.item.binary_size {
                text.push_str(&tr!("(二进制内容，{size} 字节，不写进记录)\n", size));
            }
            for (label, body) in [(tr!("输出"), &e.stdout), (tr!("错误"), &e.stderr)] {
                if !body.trim().is_empty() {
                    text.push_str(&format!("--- {label} ---\n{}\n", redact_text(body.trim_end())));
                }
            }
            if e.truncated {
                text.push_str(&tr!("(输出超过 64 KB，已截断)\n"));
            }
            if !e.note.is_empty() {
                text.push_str(&tr!("备注：{note}\n", note = e.note));
            }
        }
        Ok(text)
    }
}

const ITEM_COLUMNS: &str = "id, started_ms, duration_ms, wc, cwd, subcommand, result, note != '', binary_size, args";

fn item_of(r: &rusqlite::Row<'_>) -> rusqlite::Result<Item> {
    let args: Vec<String> = serde_json::from_str(&r.get::<_, String>(9)?).unwrap_or_default();
    Ok(Item {
        id: r.get(0)?,
        started_ms: r.get(1)?,
        duration_ms: r.get(2)?,
        wc: r.get(3)?,
        cwd: r.get(4)?,
        subcommand: r.get(5)?,
        command: command_line(&args),
        result: r.get(6)?,
        has_note: r.get::<_, i64>(7)? != 0,
        binary_size: r.get::<_, Option<i64>>(8)?.map(|b| b.max(0) as u64),
    })
}

// ---- the process-wide recorder -------------------------------------------------------------

static STORE: RwLock<Option<Arc<Store>>> = RwLock::new(None);

/// Open the file in `config_dir`, drop old records and start recording. A file that cannot be opened
/// only means no recording.
pub fn init(config_dir: &Path, retention_days: u32) -> Option<Arc<Store>> {
    let store = match Store::open(&config_dir.join("cmdlog.sqlite")) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            eprintln!("opensvn-core: {e}");
            return None;
        }
    };
    store.cleanup(retention_days);
    install(Some(store.clone()));
    Some(store)
}

pub fn install(store: Option<Arc<Store>>) {
    if let Ok(mut slot) = STORE.write() {
        *slot = store;
    }
}

pub fn current() -> Option<Arc<Store>> {
    STORE.read().ok().and_then(|s| s.clone())
}

pub fn store_or_err() -> Result<Arc<Store>, CommandError> {
    current().ok_or_else(|| CommandError::other(tr!("命令记录不可用（记录文件无法打开）")))
}

/// One svn call being recorded. Finish it with one of `ok_*` / `fail`; a run dropped without that
/// (the call was cut off) is recorded as cancelled.
pub struct Run {
    store: Option<Arc<Store>>,
    id: Option<i64>,
    start: Instant,
}

impl Run {
    /// `args` are the full argument list handed to svn (with `--non-interactive`).
    pub fn begin(args: &[String], cwd: Option<&str>) -> Run {
        let store = current();
        let id = store.as_ref().and_then(|s| s.begin(args, cwd));
        Run { store, id, start: Instant::now() }
    }

    fn end(&mut self, result: &str, stdout: &str, stderr: &str, binary: Option<usize>) {
        if let (Some(store), Some(id)) = (self.store.as_ref(), self.id.take()) {
            store.finish(id, self.start.elapsed().as_millis() as i64, result, stdout, stderr, binary);
        }
    }

    pub fn ok_text(mut self, stdout: &str) {
        self.end("ok", stdout, "", None);
    }

    /// A call whose output is binary (file content): only its size is recorded.
    pub fn ok_binary(mut self, size: usize) {
        self.end("ok", "", "", Some(size));
    }

    pub fn fail(mut self, error: &SvnError) {
        let result = if matches!(error, SvnError::Cancelled) { "cancelled" } else { "failed" };
        self.end(result, "", &error.to_string(), None);
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.end("cancelled", "", "", None);
    }
}
