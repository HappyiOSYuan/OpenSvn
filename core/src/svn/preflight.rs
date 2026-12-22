// Before an update: which files with local changes the server changed as well, so the user can
// say per file "keep mine", "take the server's" or "look after the update". Read only; the
// update itself is `snapshot::protect::update_with_choices`.

use std::collections::HashMap;
use std::path::Path;

use quick_xml::events::Event;
use quick_xml::Reader;
use serde::Serialize;

use super::diff::{parse_diff_output, DiffFile};
use super::executor::SvnError;
use super::net::NetSession;
use super::operations::{self as ops, check_targets, file_looks_binary, normalize_diff_target};
use super::parser::{parse_info_xml, parse_log_xml};
use super::store::percent_decode;

/// How many server commits are listed per file (the newest ones; `incoming_total` says how many exist).
const MAX_COMMITS_PER_FILE: usize = 20;
/// Files whose lines are not counted (bigger than this are shown without numbers).
const COUNT_LIMIT: u64 = 2 * 1024 * 1024;

/// One server commit between the file's working revision and the target.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct IncomingCommit {
    pub revision: u64,
    pub author: String,
    pub date: String,
    /// First line of the commit message.
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PreflightFile {
    /// Relative to the working copy root, forward slashes.
    pub path: String,
    /// `modified`, `deleted`, `property` (only properties changed) or `same_name_added`
    /// (the file exists here as a new file and the server adds one with the same name).
    pub local_status: &'static str,
    /// What the server did: `modified`, `deleted`, `added`, `replaced` or `property`.
    pub server_action: &'static str,
    /// `None` when the lines cannot be counted (binary, too big, deleted without a diff).
    pub local_added: Option<u32>,
    pub local_removed: Option<u32>,
    pub binary: bool,
    /// What would probably happen: `text`, `binary`, `property`, or a tree conflict:
    /// `local_edit_server_delete`, `local_delete_server_edit`, `both_added`.
    pub hint: &'static str,
    /// True when the hint is a tree conflict.
    pub tree: bool,
    /// Text files: both sides changed the same place (or lines next to each other), so svn will almost
    /// surely conflict. false: the changes are apart and svn most likely merges them. Binary,
    /// property and tree cases are always true.
    pub overlap: bool,
    /// Server commits after the file's revision, newest first (at most 20).
    pub incoming: Vec<IncomingCommit>,
    pub incoming_total: u32,
    /// What can be chosen for this file: `local`, `server`, `later`.
    pub choices: Vec<&'static str>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Preflight {
    /// The revision an update would go to (the newest on the server now).
    pub target: u64,
    /// The revision the working copy is at.
    pub base: u64,
    pub files: Vec<PreflightFile>,
    /// Other files the update would change (not in `files`); directories are not told apart, so this can be a little high.
    pub other_incoming: u32,
    /// Conflicts that are still open now; the update skips them.
    pub old_conflicts: OldConflicts,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct OldConflicts {
    pub count: u32,
    pub paths: Vec<String>,
}

/// One entry of `svn status -u --xml`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct UEntry {
    pub path: String,
    pub wc_item: String,
    pub wc_props: String,
    pub wc_revision: u64,
    pub repos_item: String,
    pub repos_props: String,
}

pub(crate) fn parse_status_u(xml: &str) -> Result<Vec<UEntry>, SvnError> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut out: Vec<UEntry> = Vec::new();
    let mut cur: Option<UEntry> = None;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                let attrs: HashMap<String, String> = e
                    .attributes()
                    .flatten()
                    .filter_map(|a| {
                        let key = String::from_utf8_lossy(a.key.as_ref()).into_owned();
                        a.unescape_value().ok().map(|v| (key, v.into_owned()))
                    })
                    .collect();
                let get = |k: &str| attrs.get(k).cloned().unwrap_or_default();
                match e.name().as_ref() {
                    b"entry" => {
                        cur = Some(UEntry { path: get("path").replace('\\', "/"), ..UEntry::default() });
                    }
                    b"wc-status" => {
                        if let Some(c) = cur.as_mut() {
                            c.wc_item = get("item");
                            c.wc_props = get("props");
                            c.wc_revision = get("revision").parse().unwrap_or(0);
                        }
                    }
                    b"repos-status" => {
                        if let Some(c) = cur.as_mut() {
                            c.repos_item = get("item");
                            c.repos_props = get("props");
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"entry" => {
                if let Some(c) = cur.take() {
                    out.push(c);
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

/// A file the server and the user both touched: (local status, server action, hint, is a tree conflict).
type Verdict = (&'static str, &'static str, &'static str, bool);

/// Decide whether `e` is a possible conflict. `is_dir` says whether the path is a directory on disk.
pub(crate) fn classify(e: &UEntry, is_dir: bool) -> Option<Verdict> {
    let server_content = matches!(e.repos_item.as_str(), "modified" | "replaced");
    let server_props = e.repos_props == "modified";
    let local_props = e.wc_props == "modified";
    let local_deleted = matches!(e.wc_item.as_str(), "deleted" | "missing");
    let local_content = matches!(e.wc_item.as_str(), "modified" | "replaced");
    let server_action = |props_only: bool| -> &'static str {
        if props_only {
            return "property";
        }
        match e.repos_item.as_str() {
            "deleted" => "deleted",
            "added" => "added",
            "replaced" => "replaced",
            _ => "modified",
        }
    };
    if is_dir {
        // Directories only clash over properties.
        return (local_props && server_props)
            .then(|| ("property", server_action(true), "property", false));
    }
    if e.repos_item == "deleted" {
        if local_deleted {
            return None;
        }
        if local_content || local_props {
            let status = if local_content { "modified" } else { "property" };
            return Some((status, "deleted", "local_edit_server_delete", true));
        }
        return None;
    }
    if e.repos_item == "added" {
        if matches!(e.wc_item.as_str(), "unversioned" | "added") {
            return Some(("same_name_added", "added", "both_added", true));
        }
        return None;
    }
    if server_content {
        if local_deleted {
            return Some(("deleted", server_action(false), "local_delete_server_edit", true));
        }
        if local_content {
            let status = "modified";
            return Some((status, server_action(false), "text", false));
        }
    }
    if local_props && server_props && !local_deleted {
        return Some(("property", server_action(true), "property", false));
    }
    None
}

fn first_line(message: &str) -> String {
    message.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_string()
}

fn norm(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches("./").to_string()
}

/// Lines of a small text file (what a new file would add).
fn count_lines(full: &Path) -> Option<u32> {
    let meta = std::fs::metadata(full).ok()?;
    if !meta.is_file() || meta.len() > COUNT_LIMIT || file_looks_binary(full) {
        return None;
    }
    let text = std::fs::read(full).ok()?;
    let mut n = text.iter().filter(|b| **b == b'\n').count() as u32;
    if !text.is_empty() && text.last() != Some(&b'\n') {
        n += 1;
    }
    Some(n)
}

/// Local diff counts of the candidates, by relative path: (added, removed, binary). One diff per
/// file: a file svn does not know (a new file of the same name) must not spoil the others.
async fn local_counts(wc: &str, files: &[String]) -> HashMap<String, (u32, u32, bool)> {
    let mut out = HashMap::new();
    for file in files {
        let target = normalize_diff_target(file);
        let args = ["diff", "--internal-diff", "--force", "--depth", "empty", "--", target.as_str()];
        let Ok(text) = super::executor::execute_svn(&args, Some(wc)).await else { continue };
        for found in parse_diff_output(&text) {
            out.insert(norm(file), (found.added, found.removed, found.binary));
        }
    }
    out
}

/// Does a log path touch `file` (both repository paths)? The file itself, or a directory above it
/// that was deleted or replaced.
fn log_touches(cp_path: &str, action: &str, file: &str) -> bool {
    cp_path == file
        || (matches!(action, "D" | "R") && file.strip_prefix(cp_path).is_some_and(|r| r.starts_with('/')))
}

pub async fn preflight(wc: &str, net: &NetSession) -> Result<Preflight, SvnError> {
    let info = ops::info(wc).await?;
    let target = ops::head_revision(wc, net).await?;
    let args = net.build(&["status", "-u", "--xml"], &[]);
    let entries = parse_status_u(&net.run(&args, Some(wc)).await?)?;
    let root = Path::new(wc);

    let changed = |e: &UEntry| matches!(e.repos_item.as_str(), "modified" | "added" | "deleted" | "replaced") || e.repos_props == "modified";
    let mut found: Vec<(&UEntry, Verdict)> = Vec::new();
    let mut other = 0u32;
    for e in &entries {
        if e.path == "." || e.path.is_empty() {
            continue;
        }
        let is_dir = root.join(&e.path).is_dir();
        match classify(e, is_dir) {
            Some(v) => found.push((e, v)),
            None if changed(e) && !is_dir => other += 1,
            None => {}
        }
    }

    // Server commits in one log call over the working copy; each file keeps the ones after its own revision.
    let low = found.iter().map(|(e, _)| if e.wc_revision == 0 { info.revision } else { e.wc_revision }).min();
    let mut log = Vec::new();
    let wc_repo_path = percent_decode(info.url.strip_prefix(info.repository_root.as_str()).unwrap_or(""));
    if let Some(low) = low.filter(|l| *l < target) {
        let range = format!("{target}:{}", low + 1);
        let args = net.build(&["log", "--xml", "-v", "-r", &range], &[]);
        log = parse_log_xml(&net.run(&args, Some(wc)).await?)?;
    }

    let names: Vec<String> = found.iter().map(|(e, _)| e.path.clone()).collect();
    let counts = local_counts(wc, &names).await;

    let mut files = Vec::new();
    for (e, (local_status, server_action, hint, tree)) in found {
        let full = root.join(&e.path);
        let own_rev = if e.wc_revision == 0 { info.revision } else { e.wc_revision };
        let mut incoming: Vec<IncomingCommit> = log
            .iter()
            .filter(|entry| {
                entry.revision > own_rev
                    && entry.changed_paths.iter().any(|cp| {
                        let rel = ops::relative_to_wc(&cp.path, &wc_repo_path);
                        log_touches(&rel, &cp.action, &e.path)
                    })
            })
            .map(|entry| IncomingCommit {
                revision: entry.revision,
                author: entry.author.clone(),
                date: entry.date.clone(),
                summary: first_line(&entry.message),
            })
            .collect();
        let incoming_total = incoming.len() as u32;
        incoming.truncate(MAX_COMMITS_PER_FILE);
        let counted = counts.get(&norm(&e.path)).copied();
        let binary = counted.is_some_and(|c| c.2) || file_looks_binary(&full);
        let (added, removed) = match (counted, binary) {
            (_, true) => (None, None),
            (Some((a, r, _)), _) => (Some(a), Some(r)),
            (None, _) if hint == "both_added" => (count_lines(&full), None),
            (None, _) => (None, None),
        };
        let hint = if binary && hint == "text" { "binary" } else { hint };
        let overlap = if hint == "text" { text_overlap(wc, &e.path, target, net).await } else { true };
        files.push(PreflightFile {
            path: e.path.clone(),
            local_status,
            server_action,
            local_added: added,
            local_removed: removed,
            binary,
            hint,
            tree,
            overlap,
            incoming,
            incoming_total,
            choices: vec!["local", "server", "later"],
        });
    }
    files.sort_by(|a, b| b.overlap.cmp(&a.overlap).then_with(|| a.path.cmp(&b.path)));
    let mut paths: Vec<String> = ops::status(wc)
        .await?
        .iter()
        .filter(|s| s.status_code == "conflicted" || s.conflict_kind.is_some())
        .map(|s| norm(&s.path))
        .collect();
    paths.sort();
    let old_conflicts = OldConflicts { count: paths.len() as u32, paths };
    Ok(Preflight { target, base: info.revision, files, other_incoming: other, old_conflicts })
}

/// The diff behind one entry of the list: `local` is the user's change against the base revision,
/// `server` is what the server changed between the file's working revision and `revision`
/// (the newest when None).
pub async fn preflight_diff(
    wc: &str,
    file: &str,
    side: &str,
    revision: Option<u64>,
    net: &NetSession,
) -> Result<DiffFile, SvnError> {
    check_targets(&[file.to_string()])?;
    match side {
        "local" => ops::diff_ext(wc, file, None, false, None).await,
        "server" => {
            let target = match revision {
                Some(r) => r,
                None => ops::head_revision(wc, net).await?,
            };
            let item = normalize_diff_target(file);
            let own = super::executor::execute_svn(&["info", "--xml", "--", item.as_str()], Some(wc))
                .await
                .ok()
                .and_then(|xml| parse_info_xml(&xml).ok());
            let mut result = match own {
                Some(own) => {
                    // The file as the working copy has it against the file at `target`; a file the
                    // server deleted shows as removed.
                    let rev = format!("{}:{target}", own.revision);
                    let url = format!("{}@{}", own.url, own.revision);
                    let args = net.build(&["diff", "--internal-diff", "--force", "-r", rev.as_str()], &[url.as_str()]);
                    let mut files = parse_diff_output(&net.run(&args, Some(wc)).await?);
                    if files.is_empty() { DiffFile::empty(file) } else { files.swap_remove(0) }
                }
                None => {
                    // Not versioned here (the server adds a file of that name): its whole content is new.
                    let base = ops::info(wc).await?;
                    let url = format!("{}@{target}", super::branches::join_url(&base.url, file));
                    let rev = target.to_string();
                    let args = net.build(&["cat", "-r", rev.as_str()], &[url.as_str()]);
                    all_added(file, &net.run(&args, Some(wc)).await?)
                }
            };
            result.path = file.to_string();
            Ok(result)
        }
        other => Err(SvnError::InvalidArguments(tr!("未知的一侧：{other}（只能是 local 或 server）", other))),
    }
}

/// What `svn_update_with_choices` did.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct UpdateChoicesResult {
    pub revision: u64,
    /// Files and directories svn reported as changed (all of them).
    pub changed: u32,
    /// Chosen "local" and in conflict after the update: the local version was kept.
    pub kept_local: Vec<String>,
    /// Chosen "server": the local version went to the trash and the file now equals the server's.
    pub took_server: Vec<String>,
    /// Still in conflict (chosen "later", or a "local" choice svn cannot settle).
    pub still_conflicted: Vec<String>,
    /// Files changed by the update that had no choice.
    pub plain_updated: u32,
    /// Copies of local versions moved to the trash.
    pub trashed: u32,
    /// Things that did not go as chosen, for the user to read.
    pub notes: Vec<ChoiceNote>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ChoiceNote {
    pub path: String,
    pub message: String,
}

/// Check the choices: relative paths, each `local`, `server` or `later`. Paths come back normalized.
pub fn check_choices(
    choices: &std::collections::BTreeMap<String, String>,
) -> Result<std::collections::BTreeMap<String, String>, SvnError> {
    let mut out = std::collections::BTreeMap::new();
    for (file, choice) in choices {
        check_targets(std::slice::from_ref(file))?;
        if !matches!(choice.as_str(), "local" | "server" | "later") {
            return Err(SvnError::InvalidArguments(tr!("未知的选择：{choice}（只能是 local、server 或 later）", choice)));
        }
        out.insert(norm(file), choice.clone());
    }
    Ok(out)
}

pub(crate) fn path_of_status_line(line: &str) -> String {
    norm(line.chars().skip(5).collect::<String>().trim())
}

pub(crate) fn same_path(a: &str, b: &str) -> bool {
    norm(a) == norm(b)
}

/// The diff of a file that is new: every line added.
fn all_added(file: &str, content: &str) -> DiffFile {
    if content.contains(['\0', '\u{FFFD}']) {
        let mut f = DiffFile::empty(file);
        f.binary = true;
        return f;
    }
    let lines: Vec<&str> = content.lines().collect();
    if lines.is_empty() {
        return DiffFile::empty(file);
    }
    let mut text = format!("Index: {file}\n===\n--- {file}\t(nonexistent)\n+++ {file}\t(revision)\n@@ -0,0 +1,{} @@\n", lines.len());
    for l in &lines {
        text.push('+');
        text.push_str(l);
        text.push('\n');
    }
    parse_diff_output(&text).into_iter().next().unwrap_or_else(|| DiffFile::empty(file))
}

/// Changed places of a diff in the base file, in half-lines: deleting line n is `2n`, inserting
/// after line p is `2p + 1`. Each place is (first, last).
fn changed_places(diff: &DiffFile) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for hunk in &diff.hunks {
        let mut last_old = hunk.old_start.saturating_sub(1);
        for line in &hunk.lines {
            match line.kind {
                "del" => {
                    let n = line.old_no.unwrap_or(last_old + 1);
                    last_old = n;
                    out.push((2 * n, 2 * n));
                }
                "add" => out.push((2 * last_old + 1, 2 * last_old + 1)),
                _ => last_old = line.old_no.unwrap_or(last_old + 1),
            }
        }
    }
    out
}

/// Do two lists of places come within one line of each other (svn conflicts on neighbours too)?
fn places_touch(a: &[(u32, u32)], b: &[(u32, u32)]) -> bool {
    a.iter().any(|x| b.iter().any(|y| x.0 <= y.1 + 2 && y.0 <= x.1 + 2))
}

/// Compare what the user changed with what the server changed (both against the file's base).
/// Anything that cannot be compared counts as overlapping.
async fn text_overlap(wc: &str, file: &str, target: u64, net: &NetSession) -> bool {
    let Ok(local) = ops::diff_ext(wc, file, None, false, None).await else { return true };
    let Ok(server) = preflight_diff(wc, file, "server", Some(target), net).await else { return true };
    if local.binary || server.binary || local.too_large.is_some() || local.hunks.is_empty() || server.hunks.is_empty() {
        return true;
    }
    places_touch(&changed_places(&local), &changed_places(&server))
}
