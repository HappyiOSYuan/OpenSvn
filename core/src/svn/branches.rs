// Branches, tags, switching and merging: the plain svn side (no snapshots; see
// `snapshot/branch_ops.rs` for the protected versions). OpenSvn original code.
//
// Everything goes through the executor with `--xml` where svn offers it. `svn merge` and
// `svn switch` have no xml output, so their text output is parsed (the same way as update's).

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::Mutex;

use quick_xml::events::Event;
use quick_xml::Reader;
use serde::Serialize;

use super::executor::{execute_svn, CancelHandle, SvnError};
use super::net::NetSession;
use super::operations::{self as ops, is_status_line, parse_update_output};
use super::postcommit::{self, PostCommit};
use super::parser::{parse_info_xml, parse_log_xml, parse_status_xml};
use super::types::{SvnInfo, SvnLogEntry, SvnStatus};

// ---- URLs -------------------------------------------------------------------------

/// Index where the path of `url` starts (after `scheme://authority`).
fn path_start(url: &str) -> usize {
    match url.find("://") {
        Some(i) => url[i + 3..].find('/').map(|p| i + 3 + p).unwrap_or(url.len()),
        None => 0,
    }
}

pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(v) = hex {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Percent-encode one URL path segment (everything but unreserved characters).
pub fn encode_segment(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `base` + one or more (decoded) names, each segment encoded.
pub fn join_url(base: &str, name: &str) -> String {
    let mut url = base.trim_end_matches('/').to_string();
    for part in name.split('/').filter(|p| !p.is_empty()) {
        url.push('/');
        url.push_str(&encode_segment(part));
    }
    url
}

/// A URL as an svn target: a trailing `@` keeps an `@` in the path from being read as a peg revision.
pub fn peg_safe(url: &str) -> String {
    if url[path_start(url)..].contains('@') {
        format!("{url}@")
    } else {
        url.to_string()
    }
}

// ---- layout -------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CurrentRef {
    /// `trunk`, `branch`, `tag` or `other`.
    pub kind: String,
    /// `trunk`, the branch / tag name, or (other) the path inside the repository.
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RepoLayout {
    pub repo_root: String,
    pub project_root: Option<String>,
    pub current: CurrentRef,
    pub branches_url: Option<String>,
    pub tags_url: Option<String>,
}

/// Find the last `trunk` / `branches/<name>` / `tags/<name>` segment of the working copy URL; what
/// comes before it is the project root. Nothing found: only the path inside the repository.
pub fn infer_layout(url: &str, repo_root: &str) -> RepoLayout {
    let url = url.trim_end_matches('/');
    let repo_root = repo_root.trim_end_matches('/');
    let start = path_start(url);
    // (start, end) of every path segment.
    let mut segments: Vec<(usize, usize)> = Vec::new();
    let mut pos = start;
    for part in url[start..].split('/') {
        if !part.is_empty() {
            segments.push((pos, pos + part.len()));
        }
        pos += part.len() + 1;
    }
    let found = (0..segments.len()).rev().find_map(|i| {
        let seg = &url[segments[i].0..segments[i].1];
        let project = url[..segments[i].0 - 1].to_string();
        if project.len() < repo_root.len() {
            return None;
        }
        match seg {
            "trunk" => Some(("trunk", "trunk".to_string(), project)),
            "branches" | "tags" if i + 1 < segments.len() => {
                let name = percent_decode(&url[segments[i + 1].0..segments[i + 1].1]);
                Some((if seg == "branches" { "branch" } else { "tag" }, name, project))
            }
            _ => None,
        }
    });
    match found {
        Some((kind, name, project)) => RepoLayout {
            repo_root: repo_root.to_string(),
            branches_url: Some(format!("{project}/branches")),
            tags_url: Some(format!("{project}/tags")),
            project_root: Some(project),
            current: CurrentRef { kind: kind.to_string(), name, url: url.to_string() },
        },
        None => {
            let inside = url.strip_prefix(repo_root).unwrap_or(&url[start..]).trim_matches('/');
            let name = if inside.is_empty() { "/".to_string() } else { percent_decode(inside) };
            RepoLayout {
                repo_root: repo_root.to_string(),
                project_root: None,
                current: CurrentRef { kind: "other".to_string(), name, url: url.to_string() },
                branches_url: None,
                tags_url: None,
            }
        }
    }
}

/// A short name for a URL: `trunk`, `branches/x`, `tags/v1`, else its last segment.
pub fn label_of(url: &str) -> String {
    let layout = infer_layout(url, "");
    match layout.current.kind.as_str() {
        "trunk" => "trunk".to_string(),
        "branch" => format!("branches/{}", layout.current.name),
        "tag" => format!("tags/{}", layout.current.name),
        _ => percent_decode(url.trim_end_matches('/').rsplit('/').next().unwrap_or(url)),
    }
}

pub async fn repo_layout(path: &str) -> Result<RepoLayout, SvnError> {
    let info = ops::info(path).await?;
    Ok(infer_layout(&info.url, &info.repository_root))
}

// ---- listing ----------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ListEntry {
    pub name: String,
    /// `dir` or `file`.
    pub kind: String,
    pub url: String,
    pub size: Option<u64>,
    pub rev: u64,
    pub author: String,
    pub date: String,
    /// The repository lock on the item (`svn list` reports it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock: Option<crate::files::LockData>,
}

/// Parse `svn list --xml`; `base` is the URL that was listed.
pub fn parse_list_xml(xml: &str, base: &str) -> Result<Vec<ListEntry>, SvnError> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut out: Vec<ListEntry> = Vec::new();
    let mut current: Option<ListEntry> = None;
    let mut field = String::new();
    let mut lock: Option<crate::files::LockData> = None;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                match tag.as_str() {
                    "entry" => {
                        let mut kind = String::new();
                        for attr in e.attributes().flatten() {
                            if attr.key.as_ref() == b"kind" {
                                kind = String::from_utf8_lossy(&attr.value).to_string();
                            }
                        }
                        current = Some(ListEntry {
                            name: String::new(),
                            kind,
                            url: String::new(),
                            size: None,
                            rev: 0,
                            author: String::new(),
                            date: String::new(),
                            lock: None,
                        });
                    }
                    "lock" => {
                        if current.is_some() {
                            lock = Some(crate::files::LockData::default());
                        }
                    }
                    "commit" => {
                        if let Some(entry) = current.as_mut() {
                            for attr in e.attributes().flatten() {
                                if attr.key.as_ref() == b"revision" {
                                    entry.rev = String::from_utf8_lossy(&attr.value).parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                    "name" | "size" | "author" | "date" | "owner" | "comment" | "created" | "expires" | "token" => {
                        field = tag
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(ref e)) => {
                if let Some(entry) = current.as_mut() {
                    let text = e.unescape().unwrap_or_default().to_string();
                    match (field.as_str(), lock.as_mut()) {
                        ("name", _) => entry.name.push_str(&text),
                        ("size", _) => entry.size = text.trim().parse().ok(),
                        ("author", _) => entry.author.push_str(&text),
                        ("date", _) => entry.date.push_str(&text),
                        ("owner", Some(l)) => l.owner.push_str(&text),
                        ("comment", Some(l)) => l.comment.get_or_insert_with(String::new).push_str(&text),
                        ("created", Some(l)) => l.created.get_or_insert_with(String::new).push_str(&text),
                        ("expires", Some(l)) => l.expires.get_or_insert_with(String::new).push_str(&text),
                        ("token", Some(l)) => l.token.push_str(&text),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                field.clear();
                if tag == "lock" {
                    if let (Some(entry), Some(mut l)) = (current.as_mut(), lock.take()) {
                        l.comment = l.comment.filter(|c| !c.is_empty());
                        entry.lock = Some(l);
                    }
                }
                if tag == "entry" {
                    if let Some(mut entry) = current.take() {
                        entry.url = join_url(base, &entry.name);
                        out.push(entry);
                    }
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

/// One level of a repository URL.
pub async fn list(url: &str, net: &NetSession) -> Result<Vec<ListEntry>, SvnError> {
    list_at(url, None, net).await
}

/// `url` as an svn target at `revision` (peg revision), or at HEAD without one.
pub fn target_at(url: &str, revision: Option<u64>) -> String {
    match revision {
        Some(rev) => format!("{}@{rev}", url.trim_end_matches('/')),
        None => peg_safe(url),
    }
}

/// One level of a repository URL as it was at `revision`.
pub async fn list_at(url: &str, revision: Option<u64>, net: &NetSession) -> Result<Vec<ListEntry>, SvnError> {
    let target = target_at(url, revision);
    let args = net.build(&["list", "--xml"], &[target.as_str()]);
    let xml = net.run(&args, None).await?;
    parse_list_xml(&xml, url)
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct BranchItem {
    /// `trunk`, `branch` or `tag`.
    pub kind: String,
    pub name: String,
    pub url: String,
    pub rev: u64,
    pub author: String,
    pub date: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RepoBranches {
    pub project_root: Option<String>,
    pub has_trunk: bool,
    pub has_branches_dir: bool,
    pub has_tags_dir: bool,
    /// The repository's HEAD revision (read fresh on every call; None when it could not be read).
    pub head: Option<u64>,
    pub items: Vec<BranchItem>,
}

/// `svn info --xml` of a repository URL, at `revision` when given. Fails when the revision or the
/// path in it does not exist.
pub async fn info_url(url: &str, revision: Option<u64>, net: &NetSession) -> Result<SvnInfo, SvnError> {
    let target = peg_safe(url);
    let rev = revision.map(|r| r.to_string());
    let mut verb = vec!["info", "--xml"];
    if let Some(rev) = rev.as_deref() {
        verb.extend(["-r", rev]);
    }
    let args = net.build(&verb, &[target.as_str()]);
    parse_info_xml(&net.run(&args, None).await?)
}

/// HEAD of the repository `url` lies in (the revision `svn info` resolves a bare URL to).
pub async fn head_revision(url: &str, net: &NetSession) -> Option<u64> {
    info_url(url, None, net).await.ok().map(|i| i.revision).filter(|r| *r > 0)
}

/// Does `url` exist at `revision`? false for a revision beyond HEAD and for a path that is not
/// there yet at that revision; other failures (network, authorization) stay errors.
pub async fn rev_exists(url: &str, revision: u64, net: &NetSession) -> Result<bool, SvnError> {
    match info_url(url, Some(revision), net).await {
        Ok(_) => Ok(true),
        Err(SvnError::CommandFailed(text))
            if is_not_found(&text)
                || super::error::all_codes(&text).iter().any(|c| matches!(c.as_str(), "E160006" | "E195012"))
                || text.contains("No such revision")
                || text.contains("Unable to find repository location") =>
        {
            Ok(false)
        }
        Err(e) => Err(e),
    }
}

static BRANCH_CACHE: Mutex<Option<HashMap<String, RepoBranches>>> = Mutex::new(None);

fn cache_get(project: &str) -> Option<RepoBranches> {
    BRANCH_CACHE.lock().ok()?.as_ref()?.get(project).cloned()
}

fn cache_put(project: &str, value: &RepoBranches) {
    if let Ok(mut guard) = BRANCH_CACHE.lock() {
        guard.get_or_insert_with(HashMap::new).insert(project.to_string(), value.clone());
    }
}

/// Forget the cached lists of every project `url` lies in (after creating a branch or tag).
pub fn cache_forget(url: &str) {
    if let Ok(mut guard) = BRANCH_CACHE.lock() {
        if let Some(map) = guard.as_mut() {
            map.retain(|project, _| !url.starts_with(project.as_str()));
        }
    }
}

fn item_of(kind: &str, entry: &ListEntry) -> BranchItem {
    BranchItem {
        kind: kind.to_string(),
        name: if kind == "trunk" { "trunk".to_string() } else { entry.name.clone() },
        url: entry.url.clone(),
        rev: entry.rev,
        author: entry.author.clone(),
        date: entry.date.clone(),
    }
}

/// trunk, branches/* and tags/* of the project the working copy belongs to. Cached per project
/// until `refresh`.
pub async fn branches(path: &str, refresh: bool, net: &NetSession) -> Result<RepoBranches, SvnError> {
    let layout = repo_layout(path).await?;
    let Some(project) = layout.project_root.clone() else {
        return Ok(RepoBranches {
            project_root: None,
            has_trunk: false,
            has_branches_dir: false,
            has_tags_dir: false,
            head: None,
            items: Vec::new(),
        });
    };
    if !refresh {
        if let Some(mut cached) = cache_get(&project) {
            cached.head = head_revision(&project, net).await.or(cached.head);
            return Ok(cached);
        }
    }
    let top = list(&project, net).await?;
    let dir = |name: &str| top.iter().find(|e| e.kind == "dir" && e.name == name);
    let mut result = RepoBranches {
        project_root: Some(project.clone()),
        has_trunk: dir("trunk").is_some(),
        has_branches_dir: dir("branches").is_some(),
        has_tags_dir: dir("tags").is_some(),
        head: head_revision(&project, net).await,
        items: Vec::new(),
    };
    if let Some(trunk) = dir("trunk") {
        result.items.push(item_of("trunk", trunk));
    }
    for (kind, name, present) in [("branch", "branches", result.has_branches_dir), ("tag", "tags", result.has_tags_dir)] {
        if present {
            let url = join_url(&project, name);
            for entry in list(&url, net).await?.iter().filter(|e| e.kind == "dir") {
                result.items.push(item_of(kind, entry));
            }
        }
    }
    cache_put(&project, &result);
    Ok(result)
}

// ---- create -----------------------------------------------------------------------

const FORBIDDEN_NAME_CHARS: &[char] = &['\\', ':', '*', '?', '"', '<', '>', '|'];

/// Check a branch / tag name (`/` allowed: it makes sub-directories).
pub fn validate_name(name: &str) -> Result<(), SvnError> {
    let bad = |why: &str| Err(SvnError::InvalidName(tr!("名称无效：{why}", why)));
    if name.trim().is_empty() {
        return bad(&tr!("不能为空"));
    }
    if name.chars().any(|c| c.is_whitespace()) {
        return bad(&tr!("不能包含空格"));
    }
    if let Some(c) = name.chars().find(|c| FORBIDDEN_NAME_CHARS.contains(c) || c.is_control()) {
        return bad(&tr!("不能包含 {c}", c));
    }
    if name.starts_with('/') || name.ends_with('/') || name.contains("//") {
        return bad(&tr!("不能以 / 开头或结尾，也不能有连续的 /"));
    }
    if name.split('/').any(|p| p == "." || p == "..") {
        return bad(&tr!("不能包含 . 或 .. 目录"));
    }
    Ok(())
}

/// The last path segment (decoded) of a URL.
fn last_name(url: &str) -> String {
    percent_decode(url.trim_end_matches('/').rsplit('/').next().unwrap_or(""))
}

/// Does svn's failure text say the path does not exist?
pub fn is_not_found(text: &str) -> bool {
    let codes = super::error::all_codes(text);
    codes.iter().any(|c| matches!(c.as_str(), "E160013" | "E170000" | "E200009"))
        || text.contains("doesn't exist")
        || text.contains("non-existent")
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CreateResult {
    pub revision: u64,
    pub url: String,
    #[serde(flatten)]
    pub post_commit: PostCommit,
}

/// `svn copy from_url@rev to_url` on the server. `name` (when given) is what gets validated,
/// otherwise the last segment of `to_url`.
#[allow(clippy::too_many_arguments)]
pub async fn create(
    net: &NetSession,
    name: Option<&str>,
    from_url: &str,
    from_rev: &str,
    to_url: &str,
    message: &str,
    parents: bool,
) -> Result<CreateResult, SvnError> {
    match name {
        Some(n) => validate_name(n)?,
        None => validate_name(&last_name(to_url))?,
    }
    if message.trim().is_empty() {
        return Err(SvnError::InvalidArguments(tr!("说明不能为空")));
    }
    let rev = from_rev.trim();
    let rev = if rev.eq_ignore_ascii_case("head") || rev.is_empty() {
        "HEAD".to_string()
    } else if rev.chars().all(|c| c.is_ascii_digit()) {
        rev.to_string()
    } else {
        return Err(SvnError::InvalidArguments(tr!("无效的版本：{from_rev}", from_rev)));
    };
    // Already there? Only a clean "does not exist" lets the copy go on.
    let existing = net.build(&["info", "--xml"], &[peg_safe(to_url).as_str()]);
    match net.run(&existing, None).await {
        Ok(_) => {
            return Err(SvnError::DuplicateName(tr!("已经有叫 {value} 的分支或标签", value = name.map(str::to_string).unwrap_or_else(|| last_name(to_url)))))
        }
        Err(SvnError::CommandFailed(text)) if is_not_found(&text) => {}
        Err(other) => return Err(other),
    }
    let mut file = tempfile::NamedTempFile::new()
        .map_err(|e| SvnError::CommandFailed(tr!("无法创建临时文件：{e}", e)))?;
    file.write_all(message.as_bytes())
        .and_then(|_| file.flush())
        .map_err(|e| SvnError::CommandFailed(tr!("无法写入临时文件：{e}", e)))?;
    let message_path = file.path().to_string_lossy().into_owned();
    let mut verb = vec!["copy", "--encoding", "UTF-8", "-F", message_path.as_str()];
    if parents {
        verb.push("--parents");
    }
    let source = format!("{}@{rev}", from_url.trim_end_matches('/'));
    let args = net.build(&verb, &[source.as_str(), to_url]);
    let output = match net.run(&args, None).await {
        Ok(output) => output,
        Err(SvnError::CommandFailed(text)) if is_not_found(&text) => return Err(SvnError::PathNotFound(text)),
        Err(other) => return Err(other),
    };
    let revision = output
        .lines()
        .find_map(|l| l.trim().strip_prefix("Committed revision "))
        .and_then(|r| r.trim_end_matches('.').parse::<u64>().ok())
        .ok_or_else(|| SvnError::CommandFailed(tr!("svn 没有报告新版本号")))?;
    cache_forget(to_url);
    Ok(CreateResult { revision, url: to_url.trim_end_matches('/').to_string(), post_commit: postcommit::parse(&output) })
}

// ---- switch -----------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SwitchResult {
    pub revision: u64,
    pub changed: u32,
    pub conflicts: Vec<String>,
}

/// Open conflicts of the working copy (any kind).
pub fn conflict_count(entries: &[SvnStatus]) -> usize {
    entries.iter().filter(|e| e.status_code == "conflicted" || e.conflict_kind.is_some()).count()
}

/// `svn switch [-r rev] url` into the working copy root.
pub async fn switch(
    wc: &str,
    url: &str,
    rev: Option<u64>,
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    on_line: impl FnMut(&str),
) -> Result<SwitchResult, SvnError> {
    let rev_text = rev.map(|r| r.to_string());
    let mut verb = vec!["switch"];
    if let Some(r) = rev_text.as_deref() {
        verb.extend(["-r", r]);
    }
    let target = peg_safe(url);
    let args = net.build(&verb, &[target.as_str()]);
    let output = net.stream(&args, Some(wc), cancel, on_line).await?;
    let parsed = parse_update_output(&output);
    let revision = if parsed.revision == 0 { ops::info(wc).await?.revision } else { parsed.revision };
    Ok(SwitchResult { revision, changed: parsed.changed, conflicts: parsed.conflicts })
}

// ---- merge ------------------------------------------------------------------------

/// Is this status entry a local change that blocks a merge (untracked files do not)?
pub(crate) fn blocks_merge(e: &SvnStatus) -> bool {
    if e.conflict_kind.is_some() {
        return true;
    }
    if !matches!(e.prop_status.as_str(), "" | "none" | "normal") {
        return true;
    }
    !matches!(e.status_code.as_str(), "normal" | "unversioned" | "ignored" | "none" | "external")
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MergePrecheck {
    /// Items with local changes (untracked and ignored ones do not count).
    pub local_changes: u32,
    pub conflicts: u32,
    pub mixed_revisions: bool,
    /// Lowest and highest revision in the working copy (0 when none could be read).
    pub min_rev: u64,
    pub max_rev: u64,
}

/// Lowest and highest revision of the versioned items (`svn status -v`).
pub async fn revision_span(wc: &str) -> Result<(u64, u64), SvnError> {
    revision_span_of(wc, None).await
}

/// [`revision_span`] of one item (a directory) of the working copy.
pub async fn revision_span_of(wc: &str, sub: Option<&str>) -> Result<(u64, u64), SvnError> {
    let mut args = vec!["status", "-v", "-q", "--xml"];
    if let Some(sub) = sub {
        args.extend(["--", sub]);
    }
    let xml = execute_svn(&args, Some(wc)).await?;
    let mut reader = Reader::from_str(&xml);
    let mut buf = Vec::new();
    let (mut min, mut max) = (u64::MAX, 0u64);
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) if e.name().as_ref() == b"wc-status" => {
                let mut item = String::new();
                let mut revision = 0u64;
                for attr in e.attributes().flatten() {
                    match attr.key.as_ref() {
                        b"item" => item = String::from_utf8_lossy(&attr.value).to_string(),
                        b"revision" => revision = String::from_utf8_lossy(&attr.value).parse().unwrap_or(0),
                        _ => {}
                    }
                }
                if revision > 0 && !matches!(item.as_str(), "added" | "unversioned" | "ignored" | "external") {
                    min = min.min(revision);
                    max = max.max(revision);
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::ParseError(e.to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(if max == 0 { (0, 0) } else { (min, max) })
}

pub async fn merge_precheck(wc: &str) -> Result<MergePrecheck, SvnError> {
    let entries = ops::status(wc).await?;
    let (min_rev, max_rev) = revision_span(wc).await?;
    Ok(MergePrecheck {
        local_changes: entries.iter().filter(|e| blocks_merge(e)).count() as u32,
        conflicts: conflict_count(&entries) as u32,
        mixed_revisions: min_rev != max_rev,
        min_rev,
        max_rev,
    })
}

/// Refuse a merge into a working copy that is not clean or mixes revisions.
pub fn check_mergeable(check: &MergePrecheck) -> Result<(), SvnError> {
    if check.local_changes > 0 {
        return Err(SvnError::NotClean(tr!("工作副本有 {local_changes} 个本地改动，提交或贮藏后才能合并", local_changes = check.local_changes)));
    }
    if check.mixed_revisions {
        return Err(SvnError::MixedRevisions(tr!("工作副本里的版本不一致（r{min_rev} 到 r{max_rev}），先更新再合并", min_rev = check.min_rev, max_rev = check.max_rev)));
    }
    Ok(())
}

/// The revisions of `source_url` not merged into the working copy yet, oldest first, with their
/// author, date and message.
pub async fn merge_eligible(wc: &str, source_url: &str, net: &NetSession) -> Result<Vec<SvnLogEntry>, SvnError> {
    let source = peg_safe(source_url);
    let args = net.build(&["mergeinfo", "--show-revs", "eligible"], &[source.as_str(), "."]);
    let output = net.run(&args, Some(wc)).await?;
    let mut revs: Vec<u64> = output
        .lines()
        .filter_map(|l| l.trim().strip_prefix('r').and_then(|n| n.trim().parse().ok()))
        .collect();
    revs.sort_unstable();
    revs.dedup();
    let (Some(first), Some(last)) = (revs.first().copied(), revs.last().copied()) else {
        return Ok(Vec::new());
    };
    let range = format!("{first}:{last}");
    let args = net.build(&["log", "--xml", "-r", range.as_str()], &[source.as_str()]);
    let wanted: HashSet<u64> = revs.iter().copied().collect();
    let mut entries: Vec<SvnLogEntry> =
        parse_log_xml(&net.run(&args, Some(wc)).await?)?.into_iter().filter(|e| wanted.contains(&e.revision)).collect();
    // A revision the log did not return (path moved away, say) still shows up, without a message.
    for rev in &revs {
        if !entries.iter().any(|e| e.revision == *rev) {
            entries.push(SvnLogEntry {
                revision: *rev,
                author: String::new(),
                date: String::new(),
                message: String::new(),
                changed_paths: Vec::new(),
            });
        }
    }
    entries.sort_by_key(|e| e.revision);
    for e in &mut entries {
        e.changed_paths.clear();
    }
    Ok(entries)
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MergeFile {
    pub path: String,
    /// Content column: `A` added, `D` deleted, `U` updated, `G` merged, `C` conflicted,
    /// `E` existed, `R` replaced; empty when only properties change.
    pub status: String,
    /// Property column: `U`, `G`, `C` or empty.
    pub prop_status: String,
    pub conflict: bool,
    /// The item's properties change (including a conflict on them).
    pub prop: bool,
    /// The line came from the "Recording mergeinfo" section: only `svn:mergeinfo` changes.
    pub mergeinfo: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct ParsedMerge {
    pub files: Vec<MergeFile>,
    pub skipped: Vec<String>,
}

/// Parse the text of `svn merge` (also with `--dry-run`).
pub fn parse_merge_output(output: &str) -> ParsedMerge {
    let mut parsed = ParsedMerge::default();
    let mut recording = false;
    for raw in output.lines() {
        let line = raw.trim_end();
        if line.starts_with("--- ") {
            recording = line.starts_with("--- Recording mergeinfo");
            continue;
        }
        if let Some(rest) = line.strip_prefix("Skipped") {
            parsed.skipped.push(rest.trim_start_matches(" missing target:").trim().trim_matches('\'').to_string());
            continue;
        }
        if !is_status_line(line) {
            continue;
        }
        let chars: Vec<char> = line.chars().take(4).collect();
        let path: String = line.chars().skip(5).collect::<String>().trim_start().to_string();
        if path.is_empty() {
            continue;
        }
        let letter = |c: char| if c == ' ' { String::new() } else { c.to_string() };
        let file = MergeFile {
            path,
            status: letter(chars[0]),
            prop_status: letter(chars[1]),
            conflict: chars[0] == 'C' || chars[1] == 'C' || chars[3] == 'C',
            prop: chars[1] != ' ',
            mergeinfo: recording,
        };
        // The same item can be reported twice (content, then the mergeinfo it records).
        match parsed.files.iter_mut().find(|f| f.path == file.path) {
            Some(existing) => {
                existing.mergeinfo = existing.mergeinfo && file.mergeinfo;
                existing.prop |= file.prop;
                existing.conflict |= file.conflict;
                if existing.status.is_empty() {
                    existing.status = file.status;
                }
                if existing.prop_status.is_empty() {
                    existing.prop_status = file.prop_status;
                }
            }
            None => parsed.files.push(file),
        }
    }
    parsed
}

fn rev_list(revs: &[u64]) -> String {
    revs.iter().map(u64::to_string).collect::<Vec<_>>().join(",")
}

async fn run_merge(
    wc: &str,
    source_url: &str,
    revs: &[u64],
    dry_run: bool,
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    on_line: impl FnMut(&str),
) -> Result<String, SvnError> {
    let list = rev_list(revs);
    let mut verb = vec!["merge"];
    if dry_run {
        verb.push("--dry-run");
    }
    if !revs.is_empty() {
        verb.extend(["-c", list.as_str()]);
    }
    let source = peg_safe(source_url);
    let args = net.build(&verb, &[source.as_str(), "."]);
    net.stream(&args, Some(wc), cancel, on_line).await
}

pub async fn merge_preview(wc: &str, source_url: &str, revs: &[u64], net: &NetSession) -> Result<ParsedMerge, SvnError> {
    let output = run_merge(wc, source_url, revs, true, net, None, |_| {}).await?;
    Ok(parse_merge_output(&output))
}

/// The real merge. Returns the parsed output.
pub async fn merge_run(
    wc: &str,
    source_url: &str,
    revs: &[u64],
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    on_line: impl FnMut(&str),
) -> Result<ParsedMerge, SvnError> {
    let output = run_merge(wc, source_url, revs, false, net, cancel, on_line).await?;
    Ok(parse_merge_output(&output))
}

/// First line of the commit message for a merge: `合并 branches/x 的 r1、r2`.
pub fn merge_message(source_url: &str, revs: &[SvnLogEntry]) -> String {
    let label = label_of(source_url);
    let first_line = |m: &str| m.lines().next().unwrap_or("").trim().to_string();
    let head = match revs.len() {
        0 => tr!("合并 {label}", label),
        1..=5 => tr!("合并 {label} 的 {names}", label, names = crate::i18n::list(&revs.iter().map(|r| format!("r{}", r.revision)).collect::<Vec<_>>())),
        n => tr!("合并 {label} 的 {n} 个版本（r{revision} 到 r{revision2}）", label, n, revision = revs[0].revision, revision2 = revs[n - 1].revision),
    };
    if revs.is_empty() {
        return head;
    }
    let lines: Vec<String> = revs.iter().map(|r| format!("r{} {}", r.revision, first_line(&r.message)).trim_end().to_string()).collect();
    format!("{head}\n\n{}", lines.join("\n"))
}

/// Status of the working copy as the set of its paths (everything `svn status` lists).
pub async fn status_paths(wc: &str) -> Result<Vec<String>, SvnError> {
    let xml = execute_svn(&["status", "--xml"], Some(wc)).await?;
    Ok(parse_status_xml(&xml)?.into_iter().map(|e| e.path).collect())
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn layout_trunk_branch_tag_and_other() {
        let root = "svn://h/repo";
        let t = infer_layout("svn://h/repo/trunk", root);
        assert_eq!((t.current.kind.as_str(), t.current.name.as_str()), ("trunk", "trunk"));
        assert_eq!(t.project_root.as_deref(), Some("svn://h/repo"));
        assert_eq!(t.branches_url.as_deref(), Some("svn://h/repo/branches"));
        let b = infer_layout("svn://h/repo/proj/branches/release%201", root);
        assert_eq!((b.current.kind.as_str(), b.current.name.as_str()), ("branch", "release 1"));
        assert_eq!(b.project_root.as_deref(), Some("svn://h/repo/proj"));
        let g = infer_layout("svn://h/repo/tags/v1", root);
        assert_eq!((g.current.kind.as_str(), g.current.name.as_str()), ("tag", "v1"));
        let o = infer_layout("svn://h/repo/misc/stuff", root);
        assert_eq!((o.current.kind.as_str(), o.current.name.as_str()), ("other", "misc/stuff"));
        assert!(o.project_root.is_none() && o.branches_url.is_none() && o.tags_url.is_none());
        // `branches` itself is not a branch.
        assert_eq!(infer_layout("svn://h/repo/branches", root).current.kind, "other");
        assert_eq!(label_of("svn://h/repo/branches/x"), "branches/x");
    }

    #[test]
    fn names_are_validated() {
        for ok in ["feature-x", "v1.2.3", "feature/x", "发布-3.9"] {
            assert!(validate_name(ok).is_ok(), "{ok}");
        }
        for bad in ["", "  ", "a b", "a:b", "a\\b", "a*b", "a?b", "a\"b", "a<b", "a>b", "a|b", "/x", "x/", "a//b", "../x"] {
            assert!(matches!(validate_name(bad), Err(SvnError::InvalidName(_))), "{bad}");
        }
    }

    #[test]
    fn urls_encode_and_decode() {
        assert_eq!(join_url("file:///r/", "a b/中"), "file:///r/a%20b/%E4%B8%AD");
        assert_eq!(percent_decode("a%20b%E4%B8%AD"), "a b中");
        assert_eq!(percent_decode("100%"), "100%");
    }

    #[test]
    fn merge_output_is_parsed() {
        let text = "--- Merging r3291 through r3308 into '.':\nU    src/a.rs\nA    src/new.rs\nC    src/c.rs\n C   props.txt\n   C x.txt\nSkipped missing target: 'gone.txt'\n--- Recording mergeinfo for merge of r3291 through r3308 into '.':\n U   .\n";
        let p = parse_merge_output(text);
        assert_eq!(p.files.len(), 6);
        assert!(p.files[2].conflict && p.files[3].conflict && p.files[4].conflict);
        assert!(p.files[3].prop && p.files[3].status.is_empty());
        assert_eq!(p.skipped, vec!["gone.txt".to_string()]);
        let root = p.files.last().unwrap();
        assert!(root.mergeinfo && root.prop && root.path == ".");
    }

    #[test]
    fn merge_message_lists_revisions() {
        let rev = |r: u64, m: &str| SvnLogEntry {
            revision: r,
            author: String::new(),
            date: String::new(),
            message: m.into(),
            changed_paths: vec![],
        };
        let text = merge_message("svn://h/r/branches/x", &[rev(3, "改 A\n细节"), rev(5, "改 B")]);
        assert_eq!(text, "合并 branches/x 的 r3、r5\n\nr3 改 A\nr5 改 B");
    }
}
