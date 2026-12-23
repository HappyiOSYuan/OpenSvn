// Repository bookmarks: the ones the user added (stored in the config directory) and the ones
// taken from the registered working copies, one per repository root.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::browse;
use crate::svn::branches::{join_url, percent_decode};
use crate::svn::executor::SvnError;
use crate::svn::net::NetSession;
use crate::svn::operations as ops;
use crate::svn::store;

pub const BOOKMARKS_FILE: &str = "repo_bookmarks.json";

/// One lock for the file: two calls at once must not lose each other's change.
static FILE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Manual {
    /// The repository root.
    url: String,
    /// Where the bookmark opens: the path below the root, decoded (`/trunk`; empty for the root).
    start: String,
    name: String,
    #[serde(default)]
    uuid: String,
    #[serde(default)]
    hidden: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
struct Override {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default)]
    hidden: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    manual: Vec<Manual>,
    /// Name and visibility of the bookmarks taken from working copies, by repository root.
    #[serde(default)]
    overrides: BTreeMap<String, Override>,
}

fn load(dir: &Path) -> Stored {
    std::fs::read_to_string(dir.join(BOOKMARKS_FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save(dir: &Path, stored: &Stored) -> Result<(), SvnError> {
    let fail = |e: &dyn std::fmt::Display| SvnError::CommandFailed(tr!("无法保存仓库书签：{e}", e));
    std::fs::create_dir_all(dir).map_err(|e| fail(&e))?;
    let text = serde_json::to_string_pretty(stored).map_err(|e| fail(&e))?;
    let tmp = dir.join(format!("{BOOKMARKS_FILE}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| fail(&e))?;
    std::fs::rename(&tmp, dir.join(BOOKMARKS_FILE)).map_err(|e| fail(&e))
}

/// A working copy a bookmark was taken from.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct BookmarkWorkspace {
    pub path: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Bookmark {
    /// The repository root (the key of a bookmark: one per repository).
    pub id: String,
    pub url: String,
    /// Where it opens, below the root, decoded (`/trunk`; empty for the root).
    pub start: String,
    /// The URL of `start`.
    pub start_url: String,
    pub name: String,
    /// `manual` or `workspace`.
    pub source: String,
    pub hidden: bool,
    pub uuid: String,
    /// The working copies of this repository (only for `workspace` bookmarks and manual ones that
    /// a working copy also uses).
    pub workspaces: Vec<BookmarkWorkspace>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AddResult {
    pub bookmark: Bookmark,
    /// The repository already had a bookmark; nothing new was added.
    pub existed: bool,
}

/// Compare repository roots: no trailing slash, case-insensitive scheme and host.
fn same_root(a: &str, b: &str) -> bool {
    a.trim_end_matches('/').eq_ignore_ascii_case(b.trim_end_matches('/'))
}

/// The default name: the last segment of the root, or the host when the root has no path.
pub fn default_name(root: &str) -> String {
    let trimmed = root.trim_end_matches('/');
    let after_scheme = trimmed.split_once("://").map(|(_, r)| r).unwrap_or(trimmed);
    match after_scheme.split_once('/') {
        Some((_, path)) if !path.is_empty() => percent_decode(path.rsplit('/').next().unwrap_or(path)),
        _ => after_scheme.rsplit('@').next().unwrap_or(after_scheme).to_string(),
    }
}

fn start_of(url: &str, root: &str) -> String {
    percent_decode(url.trim_end_matches('/').strip_prefix(root.trim_end_matches('/')).unwrap_or("")).to_string()
}

fn make(root: &str, start: &str, name: String, source: &str, hidden: bool, uuid: &str, ws: Vec<BookmarkWorkspace>) -> Bookmark {
    Bookmark {
        id: root.to_string(),
        url: root.to_string(),
        start: start.to_string(),
        start_url: join_url(root, start),
        name,
        source: source.to_string(),
        hidden,
        uuid: uuid.to_string(),
        workspaces: ws,
    }
}

struct WcRepo {
    path: String,
    name: String,
    root: String,
    start: String,
    uuid: String,
}

async fn workspace_repos(dir: &Path) -> Vec<WcRepo> {
    let tasks: Vec<_> = store::workspaces(dir)
        .into_iter()
        .map(|w| {
            tokio::spawn(async move {
                let info = ops::info(&w.path).await.ok()?;
                (!info.repository_root.is_empty()).then(|| WcRepo {
                    start: start_of(&info.url, &info.repository_root),
                    root: info.repository_root,
                    uuid: info.uuid,
                    path: w.path,
                    name: w.name,
                })
            })
        })
        .collect();
    let mut out = Vec::new();
    for task in tasks {
        if let Ok(Some(repo)) = task.await {
            out.push(repo);
        }
    }
    out
}

/// Every bookmark: the manual ones first (in the order they were added), then one per repository
/// root of the registered working copies that has no manual bookmark. Hidden ones are included
/// (`hidden: true`).
pub async fn list(dir: &Path) -> Vec<Bookmark> {
    let stored = { let _guard = FILE_LOCK.lock(); load(dir) };
    let repos = workspace_repos(dir).await;
    let workspaces_of = |root: &str| -> Vec<BookmarkWorkspace> {
        repos
            .iter()
            .filter(|r| same_root(&r.root, root))
            .map(|r| BookmarkWorkspace { path: r.path.clone(), name: r.name.clone() })
            .collect()
    };
    let mut out: Vec<Bookmark> = stored
        .manual
        .iter()
        .map(|m| make(&m.url, &m.start, m.name.clone(), "manual", m.hidden, &m.uuid, workspaces_of(&m.url)))
        .collect();
    let mut seen: Vec<String> = Vec::new();
    for repo in &repos {
        if stored.manual.iter().any(|m| same_root(&m.url, &repo.root)) || seen.iter().any(|s| same_root(s, &repo.root)) {
            continue;
        }
        seen.push(repo.root.clone());
        let over = stored.overrides.get(repo.root.trim_end_matches('/')).cloned().unwrap_or_default();
        let name = over.name.unwrap_or_else(|| default_name(&repo.root));
        out.push(make(&repo.root, &repo.start, name, "workspace", over.hidden, &repo.uuid, workspaces_of(&repo.root)));
    }
    out
}

fn find<'a>(list: &'a [Bookmark], id: &str) -> Option<&'a Bookmark> {
    list.iter().find(|b| same_root(&b.id, id))
}

fn not_found(id: &str) -> SvnError {
    SvnError::PathNotFound(tr!("没有这个书签：{id}", id))
}

/// Add a bookmark for the repository `url` lies in (checked with `svn info`). A repository that
/// already has one (manual or from a working copy) gets no second bookmark: the existing one comes
/// back, shown again when it was hidden.
pub async fn add(dir: &Path, net: &NetSession, url: &str, name: Option<&str>) -> Result<AddResult, SvnError> {
    let info = browse::info(net, url, None).await?;
    if info.root.is_empty() {
        return Err(SvnError::ParseError(tr!("svn 没有报告仓库根")));
    }
    let existing = list(dir).await;
    if let Some(found) = find(&existing, &info.root) {
        let mut bookmark = found.clone();
        if bookmark.hidden {
            set_hidden(dir, &bookmark.id, false).await?;
            bookmark.hidden = false;
        }
        return Ok(AddResult { bookmark, existed: true });
    }
    // A file's bookmark opens at its directory.
    let mut start = start_of(&info.url, &info.root);
    if info.kind == "file" {
        start = start.rsplit_once('/').map(|(p, _)| p.to_string()).unwrap_or_default();
    }
    let name = name.map(str::trim).filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| default_name(&info.root));
    let entry = Manual { url: info.root.clone(), start, name, uuid: info.uuid.clone(), hidden: false };
    {
        let _guard = FILE_LOCK.lock();
        let mut stored = load(dir);
        stored.manual.push(entry.clone());
        save(dir, &stored)?;
    }
    let bookmark = make(&entry.url, &entry.start, entry.name, "manual", false, &entry.uuid, Vec::new());
    Ok(AddResult { bookmark, existed: false })
}

pub async fn rename(dir: &Path, id: &str, name: &str) -> Result<(), SvnError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(SvnError::InvalidName(tr!("书签名不能为空")));
    }
    let all = list(dir).await;
    let found = find(&all, id).ok_or_else(|| not_found(id))?.clone();
    let _guard = FILE_LOCK.lock();
    let mut stored = load(dir);
    if found.source == "manual" {
        if let Some(m) = stored.manual.iter_mut().find(|m| same_root(&m.url, id)) {
            m.name = name.to_string();
        }
    } else {
        stored.overrides.entry(found.id.trim_end_matches('/').to_string()).or_default().name = Some(name.to_string());
    }
    save(dir, &stored)
}

/// Point a bookmark at another address of the same repository (checked with `svn info`). Name and
/// visibility stay. Working copies are not touched.
pub async fn set_url(dir: &Path, net: &NetSession, id: &str, url: &str) -> Result<Bookmark, SvnError> {
    let info = browse::info(net, url, None).await?;
    if info.root.is_empty() {
        return Err(SvnError::ParseError(tr!("svn 没有报告仓库根")));
    }
    let all = list(dir).await;
    let found = find(&all, id).ok_or_else(|| not_found(id))?.clone();
    if !found.uuid.is_empty() && found.uuid != info.uuid {
        return Err(SvnError::Refused(tr!("这个地址上是另一个仓库，没有修改。要看它请新添加一个书签。")));
    }
    if let Some(other) = find(&all, &info.root) {
        return Err(SvnError::Refused(tr!("这个地址已经有书签「{name}」，没有修改。", name = other.name)));
    }
    let mut start = start_of(&info.url, &info.root);
    if info.kind == "file" {
        start = start.rsplit_once('/').map(|(p, _)| p.to_string()).unwrap_or_default();
    }
    if start.is_empty() {
        start = found.start.clone();
    }
    let entry = Manual { url: info.root.clone(), start, name: found.name.clone(), uuid: info.uuid.clone(), hidden: found.hidden };
    let _guard = FILE_LOCK.lock();
    let mut stored = load(dir);
    match stored.manual.iter_mut().find(|m| same_root(&m.url, id)) {
        Some(m) => *m = entry.clone(),
        None => stored.manual.push(entry.clone()),
    }
    // A working copy still on the old address would bring a second bookmark back: keep that one hidden.
    if !found.workspaces.is_empty() {
        stored.overrides.entry(found.id.trim_end_matches('/').to_string()).or_default().hidden = true;
    }
    save(dir, &stored)?;
    Ok(make(&entry.url, &entry.start, entry.name, "manual", entry.hidden, &entry.uuid, Vec::new()))
}

/// Delete a manual bookmark (the server and working copies are untouched). A bookmark taken from a
/// working copy cannot be deleted: it is hidden instead.
pub async fn remove(dir: &Path, id: &str) -> Result<(), SvnError> {
    let all = list(dir).await;
    let found = find(&all, id).ok_or_else(|| not_found(id))?;
    if found.source != "manual" {
        return Err(SvnError::Refused(tr!("这个书签是从工作副本带出的，不能删除，只能隐藏")));
    }
    let _guard = FILE_LOCK.lock();
    let mut stored = load(dir);
    stored.manual.retain(|m| !same_root(&m.url, id));
    save(dir, &stored)
}

pub async fn set_hidden(dir: &Path, id: &str, hidden: bool) -> Result<(), SvnError> {
    let all = list(dir).await;
    let found = find(&all, id).ok_or_else(|| not_found(id))?.clone();
    let _guard = FILE_LOCK.lock();
    let mut stored = load(dir);
    if found.source == "manual" {
        if let Some(m) = stored.manual.iter_mut().find(|m| same_root(&m.url, id)) {
            m.hidden = hidden;
        }
    } else {
        stored.overrides.entry(found.id.trim_end_matches('/').to_string()).or_default().hidden = hidden;
    }
    save(dir, &stored)
}
