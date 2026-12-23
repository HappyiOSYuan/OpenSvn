// Live refresh: watch a working copy and push `wc-status-delta` events.
//
// The watcher only produces candidates; svn decides the status. Changed paths are collected
// for 300 ms, then checked with a targeted `svn status --depth empty` (200 paths per call) and
// merged into an in-memory table; a path that was asked about and not returned is clean again.
// More than 500 paths, a removed or renamed directory, or a change to `.svn/wc.db` (another
// client ran an svn command) turns the batch into one full status instead.
//
// Our own write operations (revert, update, commit, stash...) pause the watcher; when the last
// one ends a full status follows. `.svn/` internals and OpenSvn's own config directory are
// ignored, except `.svn/wc.db`.
//
// Event, one JSON line: {"event": "wc-status-delta", "payload":
//   {"path": <working copy>, "upsert": SvnStatus[], "remove": string[], "full": bool}}
// `full` true: replace the whole table with `upsert`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use notify::event::{CreateKind, EventKind, ModifyKind, RemoveKind};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::task::JoinHandle;

use crate::rpc::Ctx;
use crate::status_cache;
use crate::svn::operations;
use crate::svn::types::SvnStatus;

/// Changes are collected this long before they are checked.
pub const DEBOUNCE: Duration = Duration::from_millis(300);
/// More changed paths than this: run a full status instead.
pub const FULL_THRESHOLD: usize = 500;
/// Working-file events that arrive this long after one of our own write operations still
/// count as its own. (`.svn/wc.db` is judged by its content instead, see `WcDbSig`.)
const OWN_GRACE: Duration = Duration::from_millis(1500);

/// The working copies with a write operation running, watched or not.
static WRITING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Whether one of our write operations is running on `wc`.
pub fn is_writing(wc: &str) -> bool {
    let key = key_of(wc);
    WRITING.lock().unwrap().contains(&key)
}

/// Modification time and size of `.svn/wc.db` and its `-wal` file.
type WcDbSig = [Option<(SystemTime, u64)>; 2];

fn wcdb_sig(root: &Path) -> WcDbSig {
    let one = |name: &str| {
        std::fs::metadata(root.join(".svn").join(name)).ok().map(|m| (m.modified().unwrap_or(UNIX_EPOCH), m.len()))
    };
    [one("wc.db"), one("wc.db-wal")]
}

#[derive(Serialize)]
struct StatusDelta<'a> {
    path: &'a str,
    upsert: Vec<SvnStatus>,
    remove: Vec<String>,
    full: bool,
}

enum Msg {
    Fs(Event, Instant),
    /// Run a full status (a write operation just ended).
    Full,
}

struct Span {
    id: u64,
    start: Instant,
    end: Option<Instant>,
    /// A write operation of ours (as opposed to one of our status runs).
    write: bool,
}

#[derive(Default)]
struct Spans {
    next: u64,
    list: Vec<Span>,
}

struct Shared {
    /// The changed items as last known; None until the first full status.
    table: Mutex<Option<BTreeMap<String, SvnStatus>>>,
    writes: AtomicUsize,
    spans: Mutex<Spans>,
    /// The first root, where `.svn/wc.db` lives.
    root: PathBuf,
    /// `.svn/wc.db` as it was when our last svn call ended (or the watch started). A change
    /// event that finds it unchanged is our own write; a different one is another client's.
    wcdb: Mutex<WcDbSig>,
}

fn norm(path: &str) -> String {
    path.replace('\\', "/").trim_matches('/').to_string()
}

impl Shared {
    fn new(root: PathBuf) -> Self {
        let sig = wcdb_sig(&root);
        Shared {
            table: Mutex::new(None),
            writes: AtomicUsize::new(0),
            spans: Mutex::new(Spans::default()),
            root,
            wcdb: Mutex::new(sig),
        }
    }

    /// Whether `.svn/wc.db` differs from what our last svn call left behind.
    fn wcdb_changed_externally(&self) -> bool {
        *self.wcdb.lock().unwrap() != wcdb_sig(&self.root)
    }

    fn begin_span(&self, write: bool) -> u64 {
        let mut spans = self.spans.lock().unwrap();
        let now = Instant::now();
        spans.list.retain(|s| s.end.is_none_or(|e| now.duration_since(e) < Duration::from_secs(30)));
        spans.next += 1;
        let id = spans.next;
        spans.list.push(Span { id, start: now, end: None, write });
        id
    }

    fn end_span(&self, id: u64) {
        let mut spans = self.spans.lock().unwrap();
        if let Some(s) = spans.list.iter_mut().find(|s| s.id == id) {
            s.end = Some(Instant::now());
        }
        drop(spans);
        *self.wcdb.lock().unwrap() = wcdb_sig(&self.root);
    }

    /// Whether an event that arrived at `at` was caused by us. `writes_only`: count only write
    /// operations (a status run changes no working file, but may touch `.svn/wc.db`).
    fn own(&self, at: Instant, writes_only: bool) -> bool {
        self.spans.lock().unwrap().list.iter().any(|s| {
            (s.write || !writes_only) && at >= s.start && s.end.is_none_or(|e| at <= e + OWN_GRACE)
        })
    }

    /// Whether a change to `.svn/wc.db` seen at `at` came from another client: not while one of
    /// our svn calls runs, and only if the file differs from what that call left.
    fn wcdb_foreign(&self, at: Instant) -> bool {
        let running = self.spans.lock().unwrap().list.iter().any(|s| at >= s.start && s.end.is_none());
        !running && self.wcdb_changed_externally()
    }

    fn has_children_under(&self, rel: &str) -> bool {
        let prefix = format!("{rel}/");
        self.table
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|t| t.range(prefix.clone()..).next().is_some_and(|(k, _)| k.starts_with(&prefix)))
    }
}

struct Entry {
    shared: Arc<Shared>,
    tx: UnboundedSender<Msg>,
    task: JoinHandle<()>,
    _watcher: RecommendedWatcher,
}

/// All watched working copies, keyed by path.
#[derive(Default)]
pub struct WatchHub {
    map: Mutex<HashMap<String, Entry>>,
}

fn key_of(wc: &str) -> String {
    let t = wc.trim();
    if t.len() > 1 {
        t.trim_end_matches(['/', '\\']).to_string()
    } else {
        t.to_string()
    }
}

impl WatchHub {
    /// Start watching `wc` recursively. Does nothing when it is already watched.
    pub fn start(&self, ctx: &Ctx, wc: &str) -> Result<(), String> {
        let key = key_of(wc);
        let mut map = self.map.lock().unwrap();
        if map.contains_key(&key) {
            return Ok(());
        }
        let (tx, rx) = unbounded_channel();
        let cb_tx = tx.clone();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            if let Ok(event) = res {
                let _ = cb_tx.send(Msg::Fs(event, Instant::now()));
            }
        })
        .map_err(|e| tr!("无法监听文件变化：{e}", e))?;
        watcher
            .watch(Path::new(&key), RecursiveMode::Recursive)
            .map_err(|e| tr!("无法监听文件变化：{e}", e))?;
        // Events carry real paths (macOS /var is /private/var), so match both spellings.
        let mut roots = vec![PathBuf::from(&key)];
        if let Ok(real) = std::fs::canonicalize(&key) {
            if real != roots[0] {
                roots.push(real);
            }
        }
        let shared = Arc::new(Shared::new(roots[0].clone()));
        let task = tokio::spawn(run(ctx.clone(), key.clone(), roots, shared.clone(), rx));
        map.insert(key, Entry { shared, tx, task, _watcher: watcher });
        Ok(())
    }

    /// Stop watching `wc` (no-op when it is not watched).
    pub fn stop(&self, wc: &str) {
        if let Some(entry) = self.map.lock().unwrap().remove(&key_of(wc)) {
            entry.task.abort();
        }
    }

    pub fn stop_all(&self) {
        for (_, entry) in self.map.lock().unwrap().drain() {
            entry.task.abort();
        }
    }

    pub fn is_watching(&self, wc: &str) -> bool {
        self.map.lock().unwrap().contains_key(&key_of(wc))
    }

    /// Remember the result of a full status as the table later deltas merge into.
    pub fn set_table(&self, wc: &str, items: &[SvnStatus]) {
        if let Some(entry) = self.map.lock().unwrap().get(&key_of(wc)) {
            *entry.shared.table.lock().unwrap() = Some(table_of(items));
        }
    }

    /// How many changed items lie below each directory directly under `dir`, from the table of
    /// the last full status; None when this working copy is not watched or has no table yet.
    pub fn child_counts(&self, wc: &str, dir: &str) -> Option<std::collections::HashMap<String, u32>> {
        let map = self.map.lock().unwrap();
        let entry = map.get(&key_of(wc))?;
        let table = entry.shared.table.lock().unwrap();
        let table = table.as_ref()?;
        let prefix = if dir == "." { String::new() } else { format!("{dir}/") };
        let keys = table.range(prefix.clone()..).take_while(|(k, _)| k.starts_with(&prefix)).map(|(k, _)| k.as_str());
        Some(crate::files::list::child_counts(keys, dir))
    }

    /// Mark the start of one of our write operations; the watcher stays quiet until the guard
    /// is dropped, then runs one full status.
    pub fn begin_write(&self, wc: &str) -> WriteGuard {
        let found = self.map.lock().unwrap().get(&key_of(wc)).map(|e| (e.shared.clone(), e.tx.clone()));
        let inner = found.map(|(shared, tx)| {
            shared.writes.fetch_add(1, Ordering::SeqCst);
            let span = shared.begin_span(true);
            (shared, tx, span)
        });
        let key = key_of(wc);
        WRITING.lock().unwrap().push(key.clone());
        WriteGuard { inner, key }
    }
}

pub struct WriteGuard {
    key: String,
    inner: Option<(Arc<Shared>, UnboundedSender<Msg>, u64)>,
}

impl Drop for WriteGuard {
    fn drop(&mut self) {
        let mut writing = WRITING.lock().unwrap();
        if let Some(i) = writing.iter().position(|k| *k == self.key) {
            writing.swap_remove(i);
        }
        drop(writing);
        if let Some((shared, tx, span)) = self.inner.take() {
            shared.end_span(span);
            if shared.writes.fetch_sub(1, Ordering::SeqCst) == 1 {
                let _ = tx.send(Msg::Full);
            }
        }
    }
}

fn table_of(items: &[SvnStatus]) -> BTreeMap<String, SvnStatus> {
    items.iter().map(|s| (norm(&s.path), s.clone())).collect()
}

/// Merge the answer of a targeted status into the table. Returns what changed for the
/// frontend: every returned item (its content may have changed even if its status did not) and
/// the table items that were asked about and are not returned any more.
fn merge(
    table: &mut BTreeMap<String, SvnStatus>,
    queried: &[String],
    results: Vec<SvnStatus>,
) -> (Vec<SvnStatus>, Vec<String>) {
    let returned: BTreeSet<String> = results.iter().map(|s| norm(&s.path)).collect();
    let mut remove = Vec::new();
    for q in queried {
        let key = norm(q);
        if !returned.contains(&key) {
            if let Some(old) = table.remove(&key) {
                remove.push(old.path);
            }
        }
    }
    for item in &results {
        table.insert(norm(&item.path), item.clone());
    }
    (results, remove)
}

#[derive(Default)]
struct Batch {
    paths: BTreeSet<String>,
    full: bool,
}

fn relative(roots: &[PathBuf], path: &Path) -> Option<String> {
    roots.iter().find_map(|r| path.strip_prefix(r).ok()).map(|rest| norm(&rest.to_string_lossy()))
}

impl Batch {
    fn add(&mut self, msg: Msg, config_dir: &Path, roots: &[PathBuf], shared: &Shared) {
        let (event, at) = match msg {
            Msg::Full => {
                self.full = true;
                return;
            }
            Msg::Fs(event, at) => (event, at),
        };
        if matches!(event.kind, EventKind::Access(_)) {
            return;
        }
        for path in &event.paths {
            if path.starts_with(config_dir) {
                continue;
            }
            let Some(rel) = relative(roots, path) else { continue };
            if rel.is_empty() {
                continue;
            }
            if rel == ".svn" || rel.starts_with(".svn/") {
                // Another client changed the metadata: only a full status can tell what.
                if (rel == ".svn/wc.db" || rel == ".svn/wc.db-wal") && shared.wcdb_foreign(at) {
                    self.full = true;
                }
                continue;
            }
            if crate::svn::parser::has_temp_component(&rel) {
                continue;
            }
            if shared.own(at, true) {
                continue;
            }
            match event.kind {
                EventKind::Remove(RemoveKind::Folder) => self.full = true,
                EventKind::Remove(_) => {
                    if shared.has_children_under(&rel) {
                        self.full = true;
                    } else {
                        self.paths.insert(rel);
                    }
                }
                EventKind::Modify(ModifyKind::Name(_)) => {
                    if path.is_dir() || shared.has_children_under(&rel) {
                        self.full = true;
                    } else {
                        self.paths.insert(rel);
                    }
                }
                EventKind::Create(CreateKind::File) => {
                    self.paths.insert(rel);
                }
                // A directory's own timestamp changes whenever something inside it does.
                EventKind::Modify(_) if path.is_dir() => {}
                _ => {
                    self.paths.insert(rel);
                }
            }
        }
    }
}

async fn run(ctx: Ctx, wc: String, roots: Vec<PathBuf>, shared: Arc<Shared>, mut rx: UnboundedReceiver<Msg>) {
    loop {
        let Some(first) = rx.recv().await else { return };
        let mut batch = Batch::default();
        batch.add(first, &ctx.config_dir, &roots, &shared);
        let deadline = tokio::time::Instant::now() + DEBOUNCE;
        loop {
            match tokio::time::timeout_at(deadline, rx.recv()).await {
                Ok(Some(msg)) => batch.add(msg, &ctx.config_dir, &roots, &shared),
                Ok(None) => return,
                Err(_) => break,
            }
        }
        process(&ctx, &wc, &shared, batch).await;
    }
}

async fn process(ctx: &Ctx, wc: &str, shared: &Shared, batch: Batch) {
    // Our own write is running: its end brings a full status.
    if shared.writes.load(Ordering::SeqCst) > 0 || (!batch.full && batch.paths.is_empty()) {
        return;
    }
    let ready = shared.table.lock().unwrap().is_some();
    if !batch.full && ready && batch.paths.len() <= FULL_THRESHOLD {
        let mut targets: Vec<String> = batch.paths.into_iter().collect();
        add_conflict_owners(shared, &mut targets);
        let span = shared.begin_span(false);
        let answer = operations::status_targets(wc, &targets).await;
        shared.end_span(span);
        if shared.writes.load(Ordering::SeqCst) > 0 {
            return;
        }
        if let Ok(results) = answer {
            let (upsert, remove) = {
                let mut guard = shared.table.lock().unwrap();
                match guard.as_mut() {
                    Some(table) => merge(table, &targets, results),
                    None => return,
                }
            };
            if !upsert.is_empty() || !remove.is_empty() {
                ctx.emit("wc-status-delta", StatusDelta { path: wc, upsert, remove, full: false });
            }
            return;
        }
        // The targeted call failed: fall through to the full status.
    }
    let span = shared.begin_span(false);
    let answer = operations::status(wc).await;
    shared.end_span(span);
    if shared.writes.load(Ordering::SeqCst) > 0 {
        return;
    }
    if let Ok(items) = answer {
        *shared.table.lock().unwrap() = Some(table_of(&items));
        status_cache::save(&ctx.config_dir, wc, &items);
        ctx.emit("wc-status-delta", StatusDelta { path: wc, upsert: items, remove: Vec::new(), full: true });
    }
}

/// A conflict's helper files (`.mine`, `.r12`...) are attached to the conflicted item, so
/// a changed helper needs its owner asked about too.
fn add_conflict_owners(shared: &Shared, targets: &mut Vec<String>) {
    let owners: Vec<String> = {
        let guard = shared.table.lock().unwrap();
        let Some(table) = guard.as_ref() else { return };
        table
            .values()
            .filter(|c| c.status_code == "conflicted" || c.prop_status == "conflicted")
            .filter(|c| {
                targets.iter().any(|t| {
                    operations::is_conflict_helper(&norm(&c.path), t)
                        || *t == if c.path == "." { "dir_conflicts.prej".to_string() } else { format!("{}/dir_conflicts.prej", norm(&c.path)) }
                })
            })
            .map(|c| c.path.clone())
            .collect()
    };
    for owner in owners {
        if !targets.contains(&owner) {
            targets.push(owner);
        }
    }
}

#[cfg(test)]
mod tests;
