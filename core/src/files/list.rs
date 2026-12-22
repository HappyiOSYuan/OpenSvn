// One directory of the working copy, and the details of one item.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde::Serialize;

use super::{attr_of, clean_rel, join_rel, name_of, walk, Ev, LockBuilder, LockData};
use crate::snapshot::capture::proplist;
use crate::svn::executor::{execute_svn, SvnError};
use crate::svn::operations::{normalize_diff_target, resolve_relative};
use crate::svn::parser::slashes;
use crate::svn::types::SvnStatus;

/// One direct child of a directory, as the "all files" view shows it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DirItem {
    pub name: String,
    /// Relative to the working copy root, `/` separated.
    pub path: String,
    /// `file`, `dir` or `symlink`.
    pub kind: String,
    /// svn's item status: `normal`, `modified`, `added`, `deleted`, `replaced`, `missing`,
    /// `unversioned`, `ignored`, `conflicted`, `external`, `incomplete`, `obstructed`, `merged`.
    pub status: String,
    /// `none`, `normal`, `modified` or `conflicted`.
    pub prop_status: String,
    /// The working copy revision of the item (None for untracked items).
    pub revision: Option<u64>,
    pub commit_revision: Option<u64>,
    pub commit_author: Option<String>,
    pub commit_date: Option<String>,
    /// This working copy holds the item's lock token.
    pub locked: bool,
    /// The lock this working copy holds (the server's lock is `svn_lock_info`).
    pub lock: Option<LockData>,
    pub switched: bool,
    /// An external definition's checkout, or an item below one.
    pub external: bool,
    /// The item has `svn:needs-lock`.
    pub needs_lock: bool,
    pub has_props: bool,
    /// Names of the item's properties.
    pub props: Vec<String>,
    pub moved_from: Option<String>,
    pub moved_to: Option<String>,
    /// Added with history (a copy or the target of a move).
    pub copied: bool,
    /// Modification time on disk, milliseconds since the epoch; None when it is not on disk.
    pub mtime: Option<u64>,
    /// Size on disk in bytes (files only).
    pub size: Option<u64>,
    pub readonly: bool,
    /// Directories: how many items below it have changes (from the last full status); None when
    /// no status is known yet.
    pub child_changes: Option<u32>,
    /// Directories: the checkout depth (`empty`, `files`, `immediates`, `infinity`) or `exclude`
    /// for a directory taken out of the working copy (status `excluded`, not on disk). None when
    /// svn did not say.
    pub depth: Option<String>,
}

#[derive(Default)]
struct Raw {
    path: String,
    item: String,
    props: String,
    revision: Option<u64>,
    copied: bool,
    switched: bool,
    tree_conflicted: bool,
    moved_from: Option<String>,
    moved_to: Option<String>,
    commit_revision: Option<u64>,
    author: Option<String>,
    date: Option<String>,
    lock: Option<LockData>,
}

fn parse_list_status(xml: &str) -> Result<Vec<Raw>, SvnError> {
    let mut out = Vec::new();
    let mut cur: Option<Raw> = None;
    let mut lock = LockBuilder::default();
    walk(xml, |ev| match ev {
        Ev::Start { stack, name, attrs } => match name {
            "entry" if stack.last().map(String::as_str) == Some("target") => {
                cur = Some(Raw { path: slashes(attr_of(attrs, "path").unwrap_or("")), ..Raw::default() });
            }
            "wc-status" => {
                if let Some(c) = cur.as_mut() {
                    c.item = attr_of(attrs, "item").unwrap_or("").to_string();
                    c.props = attr_of(attrs, "props").unwrap_or("").to_string();
                    c.revision = attr_of(attrs, "revision").and_then(|v| v.parse().ok());
                    c.copied = attr_of(attrs, "copied") == Some("true");
                    c.switched = attr_of(attrs, "switched") == Some("true");
                    c.tree_conflicted = attr_of(attrs, "tree-conflicted") == Some("true");
                    c.moved_from = attr_of(attrs, "moved-from").map(slashes);
                    c.moved_to = attr_of(attrs, "moved-to").map(slashes);
                }
            }
            "commit" if stack.last().map(String::as_str) == Some("wc-status") => {
                if let Some(c) = cur.as_mut() {
                    c.commit_revision = attr_of(attrs, "revision").and_then(|v| v.parse().ok());
                }
            }
            "lock" if stack.last().map(String::as_str) == Some("wc-status") => lock.start(),
            _ => {}
        },
        Ev::Text { stack, text } => {
            let [.., parent, field] = stack else { return };
            match (parent.as_str(), field.as_str()) {
                ("lock", f) => lock.text(f, text),
                ("commit", "author") => {
                    if let Some(c) = cur.as_mut() {
                        c.author.get_or_insert_with(String::new).push_str(text);
                    }
                }
                ("commit", "date") => {
                    if let Some(c) = cur.as_mut() {
                        c.date.get_or_insert_with(String::new).push_str(text);
                    }
                }
                _ => {}
            }
        }
        Ev::End { name, .. } => match name {
            "lock" => {
                if let (Some(l), Some(c)) = (lock.finish(), cur.as_mut()) {
                    c.lock = Some(l);
                }
            }
            "entry" => out.extend(cur.take()),
            _ => {}
        },
    })?;
    out.retain(|r| !crate::svn::parser::has_temp_component(&r.path));
    Ok(out)
}

/// `(path, [property names])` of every target of `svn proplist --xml`.
fn parse_prop_names(xml: &str) -> Result<HashMap<String, Vec<String>>, SvnError> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    let mut target = String::new();
    walk(xml, |ev| {
        if let Ev::Start { name, attrs, .. } = ev {
            match name {
                "target" => target = slashes(attr_of(attrs, "path").unwrap_or("")),
                "property" => {
                    if let Some(n) = attr_of(attrs, "name") {
                        out.entry(target.clone()).or_default().push(n.to_string());
                    }
                }
                _ => {}
            }
        }
    })?;
    Ok(out)
}

/// `(path, kind)` of each entry of `svn info --xml`.
pub(crate) fn parse_info_kinds(xml: &str) -> Result<Vec<(String, String)>, SvnError> {
    let mut out = Vec::new();
    walk(xml, |ev| {
        if let Ev::Start { name: "entry", attrs, .. } = ev {
            if let (Some(p), Some(k)) = (attr_of(attrs, "path"), attr_of(attrs, "kind")) {
                out.push((slashes(p), k.to_string()));
            }
        }
    })?;
    Ok(out)
}

/// The directory names an `svn:externals` value defines (the first path component of each local
/// directory), for both the pre-1.5 (`dir URL`) and the current (`URL dir`) layouts.
pub fn externals_dirs(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in value.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut tokens = line.split_whitespace();
        let mut local: Option<&str> = None;
        while let Some(token) = tokens.next() {
            if token == "-r" {
                tokens.next();
                continue;
            }
            let is_rev = token.len() > 2 && token.starts_with("-r") && token[2..].bytes().all(|b| b.is_ascii_digit());
            let is_url = token.contains("://")
                || token.starts_with("^/")
                || token.starts_with("//")
                || token.starts_with('/')
                || token.starts_with("../");
            if !is_rev && !is_url {
                local = Some(token);
            }
        }
        if let Some(dir) = local {
            let first = dir.trim_matches('/').split('/').next().unwrap_or("");
            if !first.is_empty() && !out.iter().any(|d| d == first) {
                out.push(first.to_string());
            }
        }
    }
    out
}

/// Millisecond modification time of a file system entry.
fn mtime_ms(meta: &std::fs::Metadata) -> Option<u64> {
    meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_millis() as u64)
}

struct Disk {
    kind: &'static str,
    mtime: Option<u64>,
    size: Option<u64>,
    readonly: bool,
}

fn disk_of(full: &Path) -> Option<Disk> {
    let meta = std::fs::symlink_metadata(full).ok()?;
    let kind = if meta.file_type().is_symlink() {
        "symlink"
    } else if meta.is_dir() {
        "dir"
    } else {
        "file"
    };
    Some(Disk {
        kind,
        mtime: mtime_ms(&meta),
        size: (kind == "file").then_some(meta.len()),
        readonly: meta.permissions().readonly(),
    })
}

/// For each directory directly below `dir`, how many of `paths` lie inside it.
pub fn child_counts<'a>(paths: impl Iterator<Item = &'a str>, dir: &str) -> HashMap<String, u32> {
    let prefix = if dir == "." { String::new() } else { format!("{dir}/") };
    let mut counts: HashMap<String, u32> = HashMap::new();
    for path in paths {
        let Some(rest) = path.strip_prefix(prefix.as_str()) else { continue };
        if let Some((first, _)) = rest.split_once('/') {
            *counts.entry(format!("{prefix}{first}")).or_default() += 1;
        }
    }
    counts
}

/// The counts a list of statuses gives (the cached full status).
pub fn counts_from_status(items: &[SvnStatus], dir: &str) -> HashMap<String, u32> {
    child_counts(items.iter().map(|s| s.path.as_str()), dir)
}

fn to_item(
    raw: Raw,
    disk: Option<Disk>,
    names: &HashMap<String, Vec<String>>,
    external_names: &[String],
    counts: Option<&HashMap<String, u32>>,
) -> DirItem {
    let status = if raw.tree_conflicted { "conflicted".to_string() } else { raw.item.clone() };
    let name = name_of(&raw.path).to_string();
    let props = names.get(&raw.path).cloned().unwrap_or_default();
    let kind = disk.as_ref().map(|d| d.kind).unwrap_or("file").to_string();
    let is_dir = kind == "dir";
    DirItem {
        name: name.clone(),
        needs_lock: props.iter().any(|p| p == "svn:needs-lock"),
        has_props: !props.is_empty(),
        props,
        external: raw.item == "external" || external_names.contains(&name),
        kind,
        status,
        prop_status: if raw.props.is_empty() { "none".into() } else { raw.props.clone() },
        revision: raw.revision,
        commit_revision: raw.commit_revision,
        commit_author: raw.author.clone(),
        commit_date: raw.date.clone(),
        locked: raw.lock.is_some(),
        lock: raw.lock.clone(),
        switched: raw.switched,
        moved_from: raw.moved_from.as_deref().map(|m| resolve_relative(&raw.path, m)),
        moved_to: raw.moved_to.as_deref().map(|m| resolve_relative(&raw.path, m)),
        copied: raw.copied,
        mtime: disk.as_ref().and_then(|d| d.mtime),
        size: disk.as_ref().and_then(|d| d.size),
        readonly: disk.as_ref().is_some_and(|d| d.readonly),
        child_changes: if is_dir { counts.map(|c| c.get(&raw.path).copied().unwrap_or(0)) } else { None },
        depth: None,
        path: raw.path,
    }
}

/// A directory svn does not track: every entry on disk, all of them with the directory's own
/// status (`unversioned` or `ignored`).
fn list_untracked(wc: &Path, dir: &str, status: &str) -> Vec<DirItem> {
    let Ok(read) = std::fs::read_dir(wc.join(dir)) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".svn" || crate::svn::parser::is_temp_name(&name) {
            continue;
        }
        let raw = Raw { path: join_rel(dir, &name), item: status.to_string(), props: "none".into(), ..Raw::default() };
        out.push(to_item(raw, disk_of(&entry.path()), &HashMap::new(), &[], None));
    }
    out
}

/// Directories with more entries than this skip the depth / excluded lookup.
const DEPTH_LOOKUP_LIMIT: usize = 5000;

/// The direct children of `dir` (relative to the working copy root, `""` for the root): svn's
/// status for the versioned and untracked ones, plus what is on disk. Ignored items only with
/// `show_ignored`. The result is not sorted. `counts` are the per-directory change counts (see
/// [`counts_from_status`]).
pub async fn list_dir(
    wc: &str,
    dir: &str,
    show_ignored: bool,
    counts: Option<&HashMap<String, u32>>,
) -> Result<Vec<DirItem>, SvnError> {
    let dir = clean_rel(dir)?;
    let root = Path::new(wc);
    let target = normalize_diff_target(&dir);
    let mut args = vec!["status", "-v", "--depth", "immediates", "--xml"];
    if show_ignored {
        args.push("--no-ignore");
    }
    args.extend(["--", target.as_str()]);
    let status_xml = execute_svn(&args, Some(wc)).await;
    let xml = status_xml?;
    let raws = parse_list_status(&xml)?;

    // A directory svn does not track only reports itself: list the disk.
    let untracked_own = raws
        .iter()
        .find(|r| r.path == dir)
        .filter(|r| matches!(r.item.as_str(), "unversioned" | "ignored"))
        .map(|r| r.item.clone());
    if raws.is_empty() && !root.join(&dir).is_dir() {
        return Err(SvnError::PathNotFound(tr!("目录不存在：{dir}", dir)));
    }
    if let Some(status) = untracked_own {
        return Ok(list_untracked(root, &dir, &status));
    }

    // Property names of the children and the directory's own external definitions.
    let names = match execute_svn(&["proplist", "--xml", "--depth", "immediates", "--", target.as_str()], Some(wc)).await
    {
        Ok(xml) => parse_prop_names(&xml).unwrap_or_default(),
        Err(_) => HashMap::new(),
    };
    let external_names = if names.get(dir.as_str()).is_some_and(|n| n.iter().any(|p| p == "svn:externals")) {
        proplist(wc, &dir, None).await.get("svn:externals").map(|v| externals_dirs(v)).unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut items = Vec::new();
    let mut gone: Vec<usize> = Vec::new();
    for raw in raws {
        if raw.path == dir {
            continue;
        }
        let disk = disk_of(&root.join(&raw.path));
        if disk.is_none() {
            gone.push(items.len());
        }
        items.push(to_item(raw, disk, &names, &external_names, counts));
    }

    // Depths and excluded items are not shown in huge directories: the extra `svn info` over
    // every entry would make listing them several times slower.
    if items.len() <= DEPTH_LOOKUP_LIMIT {
        let entries = crate::repo::depth::immediate_depths(wc, &dir).await.unwrap_or_default();
        add_depths(&dir, &mut items, entries);
    }

    // Missing and deleted items are not on disk: ask svn what kind they were.
    if !gone.is_empty() {
        let mut kinds: HashMap<String, String> = HashMap::new();
        let paths: Vec<String> = gone.iter().map(|&i| normalize_diff_target(&items[i].path)).collect();
        for chunk in paths.chunks(100) {
            let mut args: Vec<&str> = vec!["info", "--xml", "--"];
            args.extend(chunk.iter().map(String::as_str));
            if let Ok(xml) = execute_svn(&args, Some(wc)).await {
                kinds.extend(parse_info_kinds(&xml).unwrap_or_default());
            }
        }
        for &i in &gone {
            if let Some(kind) = kinds.get(&items[i].path) {
                items[i].kind = kind.clone();
                if kind == "dir" {
                    items[i].child_changes = counts.map(|c| c.get(&items[i].path).copied().unwrap_or(0));
                }
            }
        }
    }
    Ok(items)
}

/// The checkout depth of the directories in `items`, and the items svn has excluded from the
/// working copy (`svn status` does not list them; `svn info` does, with depth `exclude`), added as
/// items with status `excluded`. `entries` come from `svn info`; when it failed the list stays as is.
fn add_depths(dir: &str, items: &mut Vec<DirItem>, entries: Vec<crate::repo::depth::DepthEntry>) {
    let index: HashMap<String, usize> = items.iter().enumerate().map(|(i, it)| (it.path.clone(), i)).collect();
    let mut extra = Vec::new();
    for entry in entries {
        let path = if entry.path == "." { dir.to_string() } else { entry.path.clone() };
        if let Some(&i) = index.get(&path) {
            let item = &mut items[i];
            if item.kind == "dir" && !entry.depth.is_empty() {
                item.depth = Some(entry.depth);
            }
            continue;
        }
        if entry.depth == "exclude" && path != dir {
            let raw = Raw { path: path.clone(), item: "excluded".into(), props: "none".into(), ..Raw::default() };
            let mut item = to_item(raw, None, &HashMap::new(), &[], None);
            item.kind = if entry.kind == "dir" { "dir".into() } else { "file".into() };
            item.depth = Some("exclude".into());
            extra.push(item);
        }
    }
    items.extend(extra);
}

// ---- one item ------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PropEntry {
    pub name: String,
    pub value: String,
}

/// Everything about one item: svn's info, all properties, and the last commit's message.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ItemDetail {
    pub path: String,
    pub name: String,
    /// `file`, `dir` or `symlink` (svn's kind when the item is not on disk).
    pub kind: Option<String>,
    /// svn knows the item.
    pub versioned: bool,
    pub exists_on_disk: bool,
    pub size: Option<u64>,
    pub mtime: Option<u64>,
    pub url: Option<String>,
    pub relative_url: Option<String>,
    pub repository_root: Option<String>,
    pub revision: Option<u64>,
    pub last_changed_revision: Option<u64>,
    pub last_changed_author: Option<String>,
    pub last_changed_date: Option<String>,
    /// The message of the last commit that changed the item.
    pub last_message: Option<String>,
    /// `normal`, `add`, `delete`, `replace`.
    pub schedule: Option<String>,
    /// The lock this working copy holds.
    pub lock: Option<LockData>,
    pub props: Vec<PropEntry>,
}

#[derive(Default)]
pub(crate) struct InfoFields {
    pub(crate) kind: Option<String>,
    pub(crate) revision: Option<u64>,
    pub(crate) url: Option<String>,
    pub(crate) relative_url: Option<String>,
    pub(crate) root: Option<String>,
    pub(crate) schedule: Option<String>,
    pub(crate) commit_revision: Option<u64>,
    pub(crate) author: Option<String>,
    pub(crate) date: Option<String>,
    pub(crate) lock: Option<LockData>,
}

pub(crate) fn parse_info_fields(xml: &str) -> Result<InfoFields, SvnError> {
    let mut f = InfoFields::default();
    let mut lock = LockBuilder::default();
    walk(xml, |ev| match ev {
        Ev::Start { stack, name, attrs } => match (name, stack.last().map(String::as_str)) {
            ("entry", Some("info")) => {
                f.kind = attr_of(attrs, "kind").map(str::to_string);
                f.revision = attr_of(attrs, "revision").and_then(|v| v.parse().ok());
            }
            ("commit", Some("entry")) => f.commit_revision = attr_of(attrs, "revision").and_then(|v| v.parse().ok()),
            ("lock", Some("entry")) => lock.start(),
            _ => {}
        },
        Ev::Text { stack, text } => {
            let [.., parent, field] = stack else { return };
            match (parent.as_str(), field.as_str()) {
                ("entry", "url") => f.url.get_or_insert_with(String::new).push_str(text),
                ("entry", "relative-url") => f.relative_url.get_or_insert_with(String::new).push_str(text),
                ("repository", "root") => f.root.get_or_insert_with(String::new).push_str(text),
                ("wc-info", "schedule") => f.schedule.get_or_insert_with(String::new).push_str(text),
                ("commit", "author") => f.author.get_or_insert_with(String::new).push_str(text),
                ("commit", "date") => f.date.get_or_insert_with(String::new).push_str(text),
                ("lock", field) => lock.text(field, text),
                _ => {}
            }
        }
        Ev::End { name: "lock", .. } => f.lock = lock.finish(),
        Ev::End { .. } => {}
    })?;
    Ok(f)
}

/// The message of the newest commit in a `svn log --xml` answer.
fn parse_log_message(xml: &str) -> Option<String> {
    let mut msg: Option<String> = None;
    walk(xml, |ev| {
        if let Ev::Text { stack, text } = ev {
            if stack.last().map(String::as_str) == Some("msg") {
                msg.get_or_insert_with(String::new).push_str(text);
            }
        }
    })
    .ok()?;
    msg
}

pub async fn item_detail(wc: &str, target: &str) -> Result<ItemDetail, SvnError> {
    let rel = clean_rel(target)?;
    let full = Path::new(wc).join(&rel);
    let disk = disk_of(&full);
    let t = normalize_diff_target(&rel);
    let info = match execute_svn(&["info", "--xml", "--", t.as_str()], Some(wc)).await {
        Ok(xml) => Some(parse_info_fields(&xml)?),
        // An untracked item: svn says it is not a working copy path.
        Err(SvnError::CommandFailed(text)) if text.contains("W155010") || text.contains("E200009") || text.contains("not a working copy") => None,
        Err(e) => return Err(e),
    };
    let props: BTreeMap<String, String> =
        if info.is_some() { proplist(wc, &rel, None).await } else { BTreeMap::new() };
    let last_message = if info.as_ref().is_some_and(|i| i.commit_revision.is_some()) {
        match execute_svn(&["log", "-l", "1", "--xml", "-r", "COMMITTED", "--", t.as_str()], Some(wc)).await {
            Ok(xml) => parse_log_message(&xml),
            Err(_) => None,
        }
    } else {
        None
    };
    let f = info.unwrap_or_default();
    Ok(ItemDetail {
        name: name_of(&rel).to_string(),
        path: rel,
        kind: disk.as_ref().map(|d| d.kind.to_string()).or(f.kind.clone()),
        versioned: f.revision.is_some() || f.url.is_some(),
        exists_on_disk: disk.is_some(),
        size: disk.as_ref().and_then(|d| d.size),
        mtime: disk.as_ref().and_then(|d| d.mtime),
        url: f.url,
        relative_url: f.relative_url,
        repository_root: f.root,
        revision: f.revision,
        last_changed_revision: f.commit_revision,
        last_changed_author: f.author,
        last_changed_date: f.date,
        last_message: last_message.map(|m| m.trim().to_string()),
        schedule: f.schedule,
        lock: f.lock,
        props: props.into_iter().map(|(name, value)| PropEntry { name, value }).collect(),
    })
}
