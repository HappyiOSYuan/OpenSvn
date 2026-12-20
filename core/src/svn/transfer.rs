// Exact transfer progress for commit / update / checkout: what will be sent or received, which
// file is on the wire now, and how many bytes are done. Emitted as `svn-transfer` events next to
// the older `svn-progress` ones (which stay as they are).
//
// Commit: svn prints one `Sending` / `Adding` line per path while it walks the targets, then one
// dot per file whose content it uploads, in the same order (verified against svn 1.14, see the
// integration test). A file with only property changes sends no content and gets no dot.
// Update / checkout: svn prints one status line per item as it arrives; the plan (what is
// coming, how big) comes from `status -u` / `diff --summarize` plus `svn list` sizes and is
// optional: without it the events carry counts only.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use quick_xml::events::Event;
use quick_xml::Reader;
use serde::Serialize;
use serde_json::{json, Value};

use super::branches::join_url;
use super::executor::SvnError;
use super::net::NetSession;
use super::operations::{self as ops, CommitProgress};
use super::preflight::{parse_status_u, UEntry};
use super::types::SvnStatus;
use crate::rpc::Ctx;

/// The event name on the wire.
pub const EVENT: &str = "svn-transfer";
/// At most one progress event per this long (the last one of a burst is still sent).
pub const THROTTLE: Duration = Duration::from_millis(50);
/// Total time for building an update plan (list of files and their sizes).
pub const PLAN_BUDGET: Duration = Duration::from_secs(10);
/// More files than this: sizes are not looked up.
pub const SIZE_LOOKUP_LIMIT: usize = 2000;
/// Targets per `svn list` call.
const LIST_BATCH: usize = 200;

/// One file or folder that will be sent or received.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PlanFile {
    /// Relative to the working copy root, forward slashes.
    pub path: String,
    /// `add`, `modify`, `delete` or `replace`.
    pub action: &'static str,
    /// Commit only: whether the content looks binary.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<bool>,
    /// Bytes of content; None for folders, deletions, property-only changes and unknown sizes.
    pub size: Option<u64>,
    pub dir: bool,
    /// Whether file content goes over the wire (false: folder, deletion, properties only).
    #[serde(skip)]
    pub content: bool,
}

fn norm(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches("./").to_string()
}

fn sum_sizes(files: &[PlanFile]) -> u64 {
    files.iter().filter_map(|f| f.size).sum()
}

// ---- throttled sending ------------------------------------------------------------------

/// Lets one event through per interval. What was held back stays pending until the next push
/// that passes, a forced one, or [`Throttle::take_pending`].
pub struct Throttle {
    interval: Duration,
    last: Option<Instant>,
    pending: Option<Value>,
}

impl Throttle {
    pub fn new(interval: Duration) -> Self {
        Self { interval, last: None, pending: None }
    }

    pub fn push(&mut self, now: Instant, event: Value, force: bool) -> Option<Value> {
        let due = self.last.is_none_or(|l| now.saturating_duration_since(l) >= self.interval);
        if force || due {
            self.last = Some(now);
            self.pending = None;
            Some(event)
        } else {
            self.pending = Some(event);
            None
        }
    }

    /// The held-back event once the interval is over (for a timer), or whatever is pending when
    /// `now` is not checked (`force`).
    pub fn take_due(&mut self, now: Instant) -> Option<Value> {
        let due = self.last.is_none_or(|l| now.saturating_duration_since(l) >= self.interval);
        if due && self.pending.is_some() {
            self.last = Some(now);
            self.pending.take()
        } else {
            None
        }
    }

    pub fn take_pending(&mut self) -> Option<Value> {
        self.pending.take()
    }
}

struct SinkState {
    throttle: Throttle,
    phase: String,
}

/// Sends `svn-transfer` events of one operation, at most one per 50 ms. A timer sends a held-back
/// event when svn goes quiet (a big file uploading), so the screen never lags behind by more than
/// one interval. [`Sink::finish`] sends the final event.
pub struct Sink {
    ctx: Ctx,
    state: Arc<Mutex<SinkState>>,
    ticker: tokio::task::JoinHandle<()>,
}

impl Sink {
    pub fn new(ctx: &Ctx) -> Self {
        Self::with_interval(ctx, THROTTLE)
    }

    pub fn with_interval(ctx: &Ctx, interval: Duration) -> Self {
        let state = Arc::new(Mutex::new(SinkState { throttle: Throttle::new(interval), phase: String::new() }));
        let tick_state = state.clone();
        let tick_ctx = ctx.clone();
        let ticker = tokio::spawn(async move {
            let mut timer = tokio::time::interval(interval);
            loop {
                timer.tick().await;
                if let Ok(mut s) = tick_state.lock() {
                    if let Some(event) = s.throttle.take_due(Instant::now()) {
                        tick_ctx.emit(EVENT, event);
                    }
                }
            }
        });
        Sink { ctx: ctx.clone(), state, ticker }
    }

    /// A one-off event (the plan), sent at once.
    pub fn send_now(&self, event: Value) {
        if let Ok(mut s) = self.state.lock() {
            s.throttle.take_pending();
            self.ctx.emit(EVENT, event);
        }
    }

    /// A progress event; a change of `phase` always goes out.
    pub fn send(&self, event: Value) {
        if let Ok(mut s) = self.state.lock() {
            let phase = event["phase"].as_str().unwrap_or("").to_string();
            let force = phase != s.phase;
            s.phase = phase;
            if let Some(out) = s.throttle.push(Instant::now(), event, force) {
                self.ctx.emit(EVENT, out);
            }
        }
    }

    /// Stops the timer, sends what was held back and then `last` (when there is one).
    pub fn finish(self, last: Option<Value>) {
        self.ticker.abort();
        if let Ok(mut s) = self.state.lock() {
            let held = s.throttle.take_pending();
            // The held event is older than `last`; it only matters when there is no `last`.
            if last.is_none() {
                if let Some(event) = held {
                    self.ctx.emit(EVENT, event);
                }
            }
            if let Some(event) = last {
                self.ctx.emit(EVENT, event);
            }
        }
    }
}

// ---- commit -----------------------------------------------------------------------------

/// What a commit of `files` will send: from `svn status` of those paths (and the file system for
/// sizes). None when the status cannot be read; the commit then reports counts only.
pub async fn commit_plan(wc: &str, files: &[String], changelist: Option<&str>) -> Option<Vec<PlanFile>> {
    let entries = ops::status_targets(wc, files).await.ok()?;
    Some(commit_plan_from(wc, files, &entries, changelist))
}

pub fn commit_plan_from(wc: &str, files: &[String], entries: &[SvnStatus], changelist: Option<&str>) -> Vec<PlanFile> {
    let root = Path::new(wc);
    let mut out = Vec::new();
    for file in files {
        let path = norm(file);
        let Some(entry) = entries.iter().find(|e| norm(&e.path) == path) else { continue };
        if changelist.is_some_and(|c| entry.changelist.as_deref() != Some(c)) {
            continue;
        }
        let (action, props_only) = match (entry.status_code.as_str(), entry.prop_status.as_str()) {
            ("added", _) => ("add", false),
            ("deleted", _) | ("missing", _) => ("delete", false),
            ("replaced", _) => ("replace", false),
            ("modified", _) => ("modify", false),
            ("normal", "modified") => ("modify", true),
            ("conflicted", _) => ("modify", false),
            _ => continue,
        };
        let full = root.join(&path);
        let dir = action != "delete" && full.is_dir();
        let content = !dir && action != "delete" && !props_only;
        let size = if content { std::fs::metadata(&full).ok().filter(|m| m.is_file()).map(|m| m.len()) } else { None };
        let bin = (content && matches!(action, "add" | "modify" | "replace")).then(|| ops::file_looks_binary(&full));
        out.push(PlanFile { path, action, bin, size, dir, content });
    }
    out
}

/// The `plan` event of a commit.
pub fn commit_plan_event(plan: &[PlanFile]) -> Value {
    json!({ "op": "commit", "kind": "plan", "files": plan, "bytes_total": sum_sizes(plan) })
}

/// Turns [`CommitProgress`] into `svn-transfer` progress events.
pub struct CommitTransfer {
    plan: Option<Vec<PlanFile>>,
    by_path: HashMap<String, usize>,
    /// The files whose content goes over the wire, in the order svn reported them: (plan index, path, size).
    content: Vec<(Option<usize>, String, Option<u64>)>,
    bytes_total: Option<u64>,
    is_file: Box<dyn Fn(&str) -> bool + Send>,
}

impl CommitTransfer {
    /// `is_file` decides for a path that is not in the plan whether it has content to send.
    pub fn new(plan: Option<Vec<PlanFile>>, is_file: impl Fn(&str) -> bool + Send + 'static) -> Self {
        let by_path = plan
            .iter()
            .flatten()
            .enumerate()
            .map(|(i, f)| (f.path.clone(), i))
            .collect();
        let bytes_total = plan.as_deref().map(sum_sizes);
        Self { plan, by_path, content: Vec::new(), bytes_total, is_file: Box::new(is_file) }
    }

    fn bytes_done(&self, files_sent: usize) -> Option<u64> {
        self.bytes_total?;
        Some(self.content.iter().take(files_sent).filter_map(|(_, _, s)| *s).sum())
    }

    pub fn on_progress(&mut self, p: &CommitProgress) -> Value {
        let base = |phase: &str| json!({ "op": "commit", "kind": "progress", "phase": phase });
        match p.phase {
            "prepare" => {
                let path = norm(&p.line);
                let index = self.by_path.get(&path).copied();
                let (has_content, size) = match (index, self.plan.as_ref()) {
                    (Some(i), Some(plan)) => (plan[i].content, plan[i].size),
                    _ => ((self.is_file)(&path), None),
                };
                if has_content {
                    self.content.push((index, path.clone(), size));
                }
                let mut ev = base("prepare");
                ev["index"] = json!(index);
                ev["path"] = json!(path);
                ev["files_done"] = json!(p.done);
                ev["files_total"] = json!(p.total);
                ev["bytes_done"] = json!(self.bytes_total.map(|_| 0u64));
                ev["bytes_total"] = json!(self.bytes_total);
                ev
            }
            "transmit" => {
                let done = p.done as usize;
                let current = self.content.get(done);
                let mut ev = base("transmit");
                ev["index"] = json!(current.and_then(|c| c.0));
                ev["path"] = json!(current.map(|c| c.1.as_str()).unwrap_or(""));
                ev["files_done"] = json!(p.done);
                ev["files_total"] = json!(self.content.len().max(done));
                ev["bytes_done"] = json!(self.bytes_done(done));
                ev["bytes_total"] = json!(self.bytes_total);
                ev
            }
            _ => {
                let mut ev = base("finalize");
                ev["index"] = Value::Null;
                ev["path"] = json!("");
                ev["files_done"] = json!(self.content.len());
                ev["files_total"] = json!(self.content.len());
                ev["bytes_done"] = json!(self.bytes_done(self.content.len()));
                ev["bytes_total"] = json!(self.bytes_total);
                ev
            }
        }
    }

    /// The last event of a successful commit.
    pub fn done(&self, revision: u64) -> Value {
        json!({
            "op": "commit", "kind": "progress", "phase": "done", "revision": revision,
            "index": null, "path": "",
            "files_done": self.content.len(), "files_total": self.content.len(),
            "bytes_done": self.bytes_total, "bytes_total": self.bytes_total,
        })
    }
}

// ---- update / checkout -----------------------------------------------------------------

/// What an update will bring.
#[derive(Debug, Clone, PartialEq)]
pub struct UpdatePlan {
    pub files: Vec<PlanFile>,
    /// None when sizes are not known (too many files, no time, `svn list` failed).
    pub bytes_total: Option<u64>,
    pub target_revision: Option<u64>,
}

pub fn update_plan_event(plan: &UpdatePlan) -> Value {
    json!({
        "op": "update", "kind": "plan", "files": plan.files,
        "bytes_total": plan.bytes_total, "target_revision": plan.target_revision,
    })
}

/// The revision `svn status -u` compared with (`<against revision="N"/>`).
pub fn parse_against_revision(xml: &str) -> Option<u64> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) if e.name().as_ref() == b"against" => {
                return e
                    .attributes()
                    .flatten()
                    .find(|a| a.key.as_ref() == b"revision")
                    .and_then(|a| String::from_utf8_lossy(&a.value).parse().ok());
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
        buf.clear();
    }
}

fn update_action(item: &str) -> &'static str {
    match item {
        "added" => "add",
        "deleted" => "delete",
        "replaced" => "replace",
        _ => "modify",
    }
}

fn plan_file(path: String, action: &'static str, dir: bool, props_only: bool) -> PlanFile {
    let content = !dir && action != "delete" && !props_only;
    PlanFile { path, action, bin: None, size: None, dir, content }
}

/// The files `svn status -u` says the server changed. Folders are told from the working copy, or
/// by having something below them in the list.
pub(crate) fn plan_from_status_u(wc: &str, entries: &[UEntry]) -> Vec<PlanFile> {
    let root = Path::new(wc);
    let changed: Vec<&UEntry> = entries
        .iter()
        .filter(|e| {
            e.path != "."
                && !e.path.is_empty()
                && (matches!(e.repos_item.as_str(), "modified" | "added" | "deleted" | "replaced")
                    || e.repos_props == "modified")
        })
        .collect();
    let paths: Vec<String> = changed.iter().map(|e| norm(&e.path)).collect();
    let has_children = |p: &str| paths.iter().any(|o| o.len() > p.len() && o.starts_with(p) && o.as_bytes()[p.len()] == b'/');
    changed
        .iter()
        .zip(&paths)
        .map(|(e, path)| {
            let dir = root.join(path).is_dir() || has_children(path);
            let props_only = !matches!(e.repos_item.as_str(), "modified" | "added" | "deleted" | "replaced");
            plan_file(path.clone(), update_action(&e.repos_item), dir, props_only)
        })
        .collect()
}

/// `svn diff --summarize --xml` into plan files (paths relative to the working copy). svn marks a
/// file with only property changes as `modified` here too, so such a file counts as content.
pub fn parse_diff_summary(xml: &str) -> Result<Vec<PlanFile>, SvnError> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    let mut cur: Option<(String, String, bool, String)> = None; // item, props, dir, text
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"path" => {
                let (mut item, mut props, mut dir) = (String::new(), String::new(), false);
                for a in e.attributes().flatten() {
                    let v = String::from_utf8_lossy(&a.value).into_owned();
                    match a.key.as_ref() {
                        b"item" => item = v,
                        b"props" => props = v,
                        b"kind" => dir = v == "dir",
                        _ => {}
                    }
                }
                cur = Some((item, props, dir, String::new()));
            }
            Ok(Event::Text(t)) => {
                if let Some(c) = cur.as_mut() {
                    c.3.push_str(&t.unescape().map_err(|e| SvnError::ParseError(e.to_string()))?);
                }
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"path" => {
                if let Some((item, props, dir, text)) = cur.take() {
                    let path = norm(text.trim());
                    let content_change = matches!(item.as_str(), "modified" | "added" | "deleted" | "replaced");
                    if path.is_empty() || path == "." || (!content_change && props != "modified") {
                        continue;
                    }
                    out.push(plan_file(path, update_action(&item), dir, !content_change));
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::ParseError(e.to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(out)
}

/// What one `<list>` of `svn list --xml` says about its target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Listed {
    /// The target is a file of this size.
    File(u64),
    /// The target is a folder (it lists its children, or is empty).
    Dir,
}

/// One result per `<list>`, in order. A target that is a file lists itself: one `file` entry named
/// like the last part of the target's own path.
pub fn parse_list_sizes(xml: &str) -> Result<Vec<Listed>, SvnError> {
    struct Cur {
        target_name: String,
        entries: Vec<(String, String, u64)>, // kind, name, size
    }
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut lists: Vec<Cur> = Vec::new();
    let mut entry: Option<(String, String, u64)> = None;
    let mut field = String::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"list" => {
                    let path = e
                        .attributes()
                        .flatten()
                        .find(|a| a.key.as_ref() == b"path")
                        .map(|a| String::from_utf8_lossy(&a.value).into_owned())
                        .unwrap_or_default();
                    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
                    lists.push(Cur { target_name: super::branches::percent_decode(name), entries: Vec::new() });
                }
                b"entry" => {
                    let kind = e
                        .attributes()
                        .flatten()
                        .find(|a| a.key.as_ref() == b"kind")
                        .map(|a| String::from_utf8_lossy(&a.value).into_owned())
                        .unwrap_or_default();
                    entry = Some((kind, String::new(), 0));
                }
                b"name" => field = "name".into(),
                b"size" => field = "size".into(),
                _ => field.clear(),
            },
            Ok(Event::Text(t)) => {
                if let Some(en) = entry.as_mut() {
                    let text = t.unescape().map_err(|e| SvnError::ParseError(e.to_string()))?;
                    match field.as_str() {
                        "name" => en.1.push_str(&text),
                        "size" => en.2 = text.trim().parse().unwrap_or(0),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                if e.name().as_ref() == b"entry" {
                    if let (Some(en), Some(list)) = (entry.take(), lists.last_mut()) {
                        list.entries.push(en);
                    }
                }
                field.clear();
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::ParseError(e.to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(lists
        .into_iter()
        .map(|l| match l.entries.as_slice() {
            [(kind, name, size)] if kind == "file" && *name == l.target_name => Listed::File(*size),
            _ => Listed::Dir,
        })
        .collect())
}

/// The sizes of the files in `plan` at `revision`, written into it. Err: sizes stay unknown.
async fn fill_sizes(wc: &str, plan: &mut [PlanFile], revision: u64, net: &NetSession) -> Result<(), SvnError> {
    let base = ops::info(wc).await?.url;
    let wanted: Vec<usize> = plan
        .iter()
        .enumerate()
        .filter(|(_, f)| f.content)
        .map(|(i, _)| i)
        .collect();
    for group in wanted.chunks(LIST_BATCH) {
        let targets: Vec<String> = group.iter().map(|&i| format!("{}@{revision}", join_url(&base, &plan[i].path))).collect();
        let refs: Vec<&str> = targets.iter().map(String::as_str).collect();
        let args = net.build(&["list", "--xml"], &refs);
        let listed = parse_list_sizes(&net.run(&args, Some(wc)).await?)?;
        if listed.len() != group.len() {
            return Err(SvnError::ParseError("svn list 的结果与请求不符".into()));
        }
        for (&i, item) in group.iter().zip(listed) {
            match item {
                Listed::File(size) => plan[i].size = Some(size),
                Listed::Dir => {
                    plan[i].dir = true;
                    plan[i].content = false;
                }
            }
        }
    }
    Ok(())
}

/// The plan of an update to `revision` (None: the newest), within [`PLAN_BUDGET`]. None when even
/// the list of files cannot be had; sizes are left out when they cannot (`bytes_total` None).
pub async fn update_plan(wc: &str, revision: Option<u64>, net: &NetSession) -> Option<UpdatePlan> {
    update_plan_within(wc, revision, net, PLAN_BUDGET).await
}

pub async fn update_plan_within(wc: &str, revision: Option<u64>, net: &NetSession, budget: Duration) -> Option<UpdatePlan> {
    let deadline = tokio::time::Instant::now() + budget;
    let manifest = async {
        match revision {
            None => {
                let args = net.build(&["status", "-u", "--xml"], &[]);
                let xml = net.run(&args, Some(wc)).await.ok()?;
                let files = plan_from_status_u(wc, &parse_status_u(&xml).ok()?);
                Some((files, parse_against_revision(&xml)))
            }
            Some(n) => {
                let range = format!("BASE:{n}");
                let args = net.build(&["diff", "--summarize", "--xml", "-r", &range], &[]);
                let files = parse_diff_summary(&net.run(&args, Some(wc)).await.ok()?).ok()?;
                Some((files, Some(n)))
            }
        }
    };
    let (mut files, target_revision) = tokio::time::timeout_at(deadline, manifest).await.ok()??;
    let to_size = files.iter().filter(|f| f.content).count();
    let mut bytes_total = None;
    if let (Some(rev), true) = (target_revision, to_size <= SIZE_LOOKUP_LIMIT) {
        let mut sized = files.clone();
        if let Ok(Ok(())) = tokio::time::timeout_at(deadline, fill_sizes(wc, &mut sized, rev, net)).await {
            bytes_total = Some(sum_sizes(&sized));
            files = sized;
        }
    }
    Some(UpdatePlan { files, bytes_total, target_revision })
}

/// What a status line's four columns say: `A`, `D`, `U`, `G`, `C`, `E`, `R`, or `tree-conflict`.
pub fn line_action(line: &str) -> &'static str {
    let c: Vec<char> = line.chars().take(4).collect();
    if c.len() < 4 {
        return "U";
    }
    if c[3] == 'C' {
        return "tree-conflict";
    }
    if c[..2].contains(&'C') {
        return "C";
    }
    match c[..2].iter().find(|ch| **ch != ' ') {
        Some('A') => "A",
        Some('D') => "D",
        Some('G') => "G",
        Some('E') => "E",
        Some('R') => "R",
        _ => "U",
    }
}

/// Turns the status lines of `svn update` / `svn checkout` into `svn-transfer` progress events.
pub struct UpdateTransfer {
    op: &'static str,
    plan: Option<UpdatePlan>,
    by_path: HashMap<String, usize>,
    counted: HashSet<usize>,
    files_done: u32,
    bytes_done: u64,
}

impl UpdateTransfer {
    /// `op`: `update` or `checkout`. Without a plan only counts are reported.
    pub fn new(op: &'static str, plan: Option<UpdatePlan>) -> Self {
        let by_path = plan
            .iter()
            .flat_map(|p| p.files.iter())
            .enumerate()
            .map(|(i, f)| (f.path.clone(), i))
            .collect();
        Self { op, plan, by_path, counted: HashSet::new(), files_done: 0, bytes_done: 0 }
    }

    fn bytes_total(&self) -> Option<u64> {
        self.plan.as_ref().and_then(|p| p.bytes_total)
    }

    fn files_total(&self) -> Option<u32> {
        self.plan.as_ref().map(|p| (p.files.len() as u32).max(self.files_done))
    }

    /// An event for one line of svn output; None when the line is not a status line.
    pub fn on_line(&mut self, line: &str) -> Option<Value> {
        if !ops::is_status_line(line) {
            return None;
        }
        let path = norm(line.chars().skip(5).collect::<String>().trim());
        let action = line_action(line);
        self.files_done += 1;
        let index = self.by_path.get(&path).copied();
        if let (Some(i), Some(plan)) = (index, self.plan.as_ref()) {
            if self.counted.insert(i) && action != "D" {
                self.bytes_done += plan.files[i].size.unwrap_or(0);
            }
        }
        Some(json!({
            "op": self.op, "kind": "progress", "phase": "fetch",
            "path": path, "action": action, "index": index,
            "files_done": self.files_done, "files_total": self.files_total(),
            "bytes_done": self.bytes_total().map(|_| self.bytes_done),
            "bytes_total": self.bytes_total(),
        }))
    }

    /// The last event of a finished update / checkout.
    pub fn done(&self, revision: u64, conflicts: &[String]) -> Value {
        json!({
            "op": self.op, "kind": "progress", "phase": "done",
            "revision": revision, "conflicts": conflicts,
            "files_done": self.files_done, "files_total": self.files_total().or(Some(self.files_done)),
            "bytes_done": self.bytes_total().map(|t| t.max(self.bytes_done)),
            "bytes_total": self.bytes_total(),
        })
    }
}
