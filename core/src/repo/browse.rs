// Reading a repository URL: one level, info, a file's content, properties, history and blame.
// Every read can name a revision (peg revision), so a past state is browsed the same way.

use serde::Serialize;

use super::{base64_encode, check_url};
use crate::files::{attr_of, walk, Ev, LockBuilder, LockData};
use crate::svn::branches::{self, is_not_found, target_at, ListEntry};
use crate::svn::executor::{execute_svn_head, SvnError};
use crate::svn::net::NetSession;
use crate::svn::operations::{split_lines, BlameLine};
use crate::svn::parser::{parse_blame_xml, parse_log_xml};
use crate::svn::types::SvnLogEntry;

/// A read of a path or revision that is not there says so (`not_found`).
fn read_error(error: SvnError) -> SvnError {
    match error {
        SvnError::CommandFailed(text) if is_not_found(&text) || text.contains("E160006") || text.contains("No such revision") => {
            SvnError::PathNotFound(text)
        }
        other => other,
    }
}

/// One level of `url` (at `revision` or HEAD): name, kind, size, last change and lock.
pub async fn list(net: &NetSession, url: &str, revision: Option<u64>) -> Result<Vec<ListEntry>, SvnError> {
    check_url(url)?;
    match branches::list_at(url, revision, net).await {
        // With anonymous read on, svnserve answers `list` of a directory the account may not read
        // with "Malformed network data"; `info` on it says what is really wrong.
        Err(SvnError::CommandFailed(text)) if text.contains("E210004") => match info(net, url, revision).await {
            Err(SvnError::CommandFailed(why)) if why.contains("Authorization failed") => {
                Err(SvnError::CommandFailed(why))
            }
            _ => Err(SvnError::CommandFailed(text)),
        },
        other => other.map_err(read_error),
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct RepoInfo {
    pub url: String,
    pub root: String,
    pub uuid: String,
    /// `file` or `dir`.
    pub kind: String,
    pub relative_url: String,
    /// The revision looked at (HEAD without one).
    pub revision: u64,
    pub last_changed_revision: Option<u64>,
    pub last_changed_author: Option<String>,
    pub last_changed_date: Option<String>,
    pub size: Option<u64>,
    pub lock: Option<LockData>,
}

pub fn parse_repo_info(xml: &str) -> Result<RepoInfo, SvnError> {
    let mut info = RepoInfo::default();
    let mut lock = LockBuilder::default();
    let mut seen = false;
    walk(xml, |ev| match ev {
        Ev::Start { stack, name, attrs } => match (name, stack.last().map(String::as_str)) {
            ("entry", Some("info")) if !seen => {
                seen = true;
                info.kind = attr_of(attrs, "kind").unwrap_or("").to_string();
                info.revision = attr_of(attrs, "revision").and_then(|v| v.parse().ok()).unwrap_or(0);
            }
            ("commit", Some("entry")) => {
                info.last_changed_revision = attr_of(attrs, "revision").and_then(|v| v.parse().ok());
            }
            ("lock", Some("entry")) => lock.start(),
            _ => {}
        },
        Ev::Text { stack, text } => {
            let [.., parent, field] = stack else { return };
            match (parent.as_str(), field.as_str()) {
                ("entry", "url") => info.url.push_str(text),
                ("entry", "relative-url") => info.relative_url.push_str(text),
                ("repository", "root") => info.root.push_str(text),
                ("repository", "uuid") => info.uuid.push_str(text),
                ("commit", "author") => info.last_changed_author.get_or_insert_with(String::new).push_str(text),
                ("commit", "date") => info.last_changed_date.get_or_insert_with(String::new).push_str(text),
                ("lock", f) => lock.text(f, text),
                _ => {}
            }
        }
        Ev::End { name: "lock" } => info.lock = lock.finish(),
        Ev::End { .. } => {}
    })?;
    if !seen {
        return Err(SvnError::ParseError("svn info 没有返回内容".into()));
    }
    Ok(info)
}

/// `svn info --xml URL@REV`, with the repository root, UUID, last change and lock.
pub async fn info(net: &NetSession, url: &str, revision: Option<u64>) -> Result<RepoInfo, SvnError> {
    check_url(url)?;
    let target = target_at(url, revision);
    let args = net.build(&["info", "--xml"], &[target.as_str()]);
    let mut info = parse_repo_info(&net.run(&args, None).await.map_err(read_error)?)?;
    if info.kind == "file" {
        // The size of a file is only in `svn list`.
        let args = net.build(&["list", "--xml"], &[target.as_str()]);
        if let Ok(xml) = net.run(&args, None).await {
            info.size = branches::parse_list_xml(&xml, url).ok().and_then(|l| l.into_iter().next()).and_then(|e| e.size);
        }
    }
    Ok(info)
}

/// Does `url` exist at `revision` (HEAD without one)? Other failures stay errors.
pub async fn exists(net: &NetSession, url: &str, revision: Option<u64>) -> Result<bool, SvnError> {
    let target = target_at(url, revision);
    let args = net.build(&["info", "--xml"], &[target.as_str()]);
    match net.run(&args, None).await {
        Ok(_) => Ok(true),
        Err(SvnError::CommandFailed(text)) if is_not_found(&text) || text.contains("E160006") => Ok(false),
        Err(e) => Err(e),
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RepoProp {
    pub name: String,
    pub value: String,
}

/// `svn proplist -v --xml URL@REV`, sorted by name.
pub async fn props(net: &NetSession, url: &str, revision: Option<u64>) -> Result<Vec<RepoProp>, SvnError> {
    check_url(url)?;
    let target = target_at(url, revision);
    let args = net.build(&["proplist", "-v", "--xml"], &[target.as_str()]);
    let xml = net.run(&args, None).await.map_err(read_error)?;
    parse_props(&xml)
}

pub fn parse_props(xml: &str) -> Result<Vec<RepoProp>, SvnError> {
    let mut out: Vec<RepoProp> = Vec::new();
    walk(xml, |ev| match ev {
        Ev::Start { name: "property", attrs, .. } => {
            out.push(RepoProp { name: attr_of(attrs, "name").unwrap_or("").to_string(), value: String::new() });
        }
        Ev::Text { stack, text } if stack.last().map(String::as_str) == Some("property") => {
            if let Some(last) = out.last_mut() {
                last.value.push_str(text);
            }
        }
        _ => {}
    })?;
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RepoCat {
    /// `text`, `image` or `binary`.
    pub kind: String,
    /// `svn:mime-type`, when the file has one.
    pub mime: Option<String>,
    /// The file's size in bytes (when svn could say).
    pub size: Option<u64>,
    /// How many bytes were read (at most `max_bytes`).
    pub bytes_read: u64,
    /// The file is longer than what was read.
    pub truncated: bool,
    /// The content of a text file (the read part; invalid UTF-8 becomes U+FFFD).
    pub text: Option<String>,
    /// The content of an image, base64; absent when the image is longer than `max_bytes`.
    pub base64: Option<String>,
}

fn image_mime_of(url: &str) -> Option<&'static str> {
    let name = url.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "svg" => Some("image/svg+xml"),
        "bmp" => Some("image/bmp"),
        "ico" => Some("image/x-icon"),
        _ => None,
    }
}

/// Is `data` valid UTF-8 apart from a character cut off at the end (`truncated`)?
fn valid_utf8(data: &[u8], truncated: bool) -> bool {
    match std::str::from_utf8(data) {
        Ok(_) => true,
        Err(e) => truncated && e.error_len().is_none() && e.valid_up_to() + 4 > data.len(),
    }
}

/// Decide text, image or binary from the bytes read, the `svn:mime-type` and the name. A file with
/// a zero byte is binary; a file whose mime type is neither text nor an image is binary unless it
/// reads as UTF-8 (svn labels some UTF-8 text `application/octet-stream`).
pub fn classify_content(data: &[u8], truncated: bool, mime: Option<&str>, url: &str) -> &'static str {
    let mime_l = mime.map(str::to_ascii_lowercase);
    // svn labels most images it cannot name `application/octet-stream`: the extension decides then.
    let unnamed = mime_l.as_deref().is_none_or(|m| m == "application/octet-stream");
    if mime_l.as_deref().is_some_and(|m| m.starts_with("image/")) || (unnamed && image_mime_of(url).is_some()) {
        return "image";
    }
    if data.contains(&0) {
        return "binary";
    }
    let text_mime = mime_l.as_deref().is_none_or(|m| m.starts_with("text/"));
    if text_mime || valid_utf8(data, truncated) {
        "text"
    } else {
        "binary"
    }
}

/// `svn cat URL@REV`, at most `max_bytes` of it.
pub async fn cat(net: &NetSession, url: &str, revision: Option<u64>, max_bytes: u64) -> Result<RepoCat, SvnError> {
    check_url(url)?;
    let target = target_at(url, revision);
    let max = usize::try_from(max_bytes.clamp(1, 64 * 1024 * 1024)).unwrap_or(usize::MAX);
    let args = net.build(&["cat"], &[target.as_str()]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (data, truncated) = execute_svn_head(&refs, None, net.stdin.as_deref(), max).await.map_err(read_error)?;
    let mime = {
        let args = net.build(&["propget", "svn:mime-type"], &[target.as_str()]);
        net.run(&args, None).await.ok().map(|m| m.trim().to_string()).filter(|m| !m.is_empty())
    };
    let size = if truncated {
        let args = net.build(&["list", "--xml"], &[target.as_str()]);
        match net.run(&args, None).await {
            Ok(xml) => branches::parse_list_xml(&xml, url).ok().and_then(|l| l.into_iter().next()).and_then(|e| e.size),
            Err(_) => None,
        }
    } else {
        Some(data.len() as u64)
    };
    let kind = classify_content(&data, truncated, mime.as_deref(), url);
    let (text, b64) = match kind {
        "text" => (Some(String::from_utf8_lossy(&data).into_owned()), None),
        "image" if !truncated => (None, Some(base64_encode(&data))),
        _ => (None, None),
    };
    let mime = if kind == "image" && !mime.as_deref().is_some_and(|m| m.to_ascii_lowercase().starts_with("image/")) {
        Some(image_mime_of(url).unwrap_or("image/*").to_string())
    } else {
        mime
    };
    Ok(RepoCat { kind: kind.to_string(), mime, size, bytes_read: data.len() as u64, truncated, text, base64: b64 })
}

/// One page of history of a URL, newest first. `rev` is the peg revision (what the browser shows);
/// `before` is the last revision of the previous page.
pub async fn log(
    net: &NetSession,
    url: &str,
    revision: Option<u64>,
    limit: u32,
    before: Option<u64>,
) -> Result<Vec<SvnLogEntry>, SvnError> {
    check_url(url)?;
    let top = match (before, revision) {
        (Some(0) | Some(1), _) => return Ok(Vec::new()),
        (Some(b), _) => (b - 1).to_string(),
        (None, Some(r)) => r.to_string(),
        (None, None) => "HEAD".to_string(),
    };
    let target = target_at(url, revision);
    let count = limit.clamp(1, 500).to_string();
    let range = format!("{top}:1");
    let args = net.build(&["log", "--xml", "-l", count.as_str(), "-r", range.as_str()], &[target.as_str()]);
    parse_log_xml(&net.run(&args, None).await.map_err(read_error)?)
}

/// `svn blame` of a file URL (at `revision` or HEAD), with the lines of the file.
pub async fn blame(net: &NetSession, url: &str, revision: Option<u64>) -> Result<Vec<BlameLine>, SvnError> {
    check_url(url)?;
    let target = target_at(url, revision);
    let name = url.trim_end_matches('/').rsplit('/').next().unwrap_or(url);
    let binary = || SvnError::Binary(format!("{name} 是二进制文件，无法逐行追溯"));
    let args = net.build(&["cat"], &[target.as_str()]);
    let text = net.run(&args, None).await.map_err(|e| match &e {
        SvnError::CommandFailed(t) if t.to_ascii_lowercase().contains("binary file") => binary(),
        _ => read_error(e),
    })?;
    if text.contains('\0') {
        return Err(binary());
    }
    // `--force`: svn would skip a UTF-8 file it labelled application/octet-stream.
    let args = net.build(&["blame", "--xml", "--force"], &[target.as_str()]);
    let xml = net.run(&args, None).await?;
    let lines = split_lines(&text);
    Ok(parse_blame_xml(&xml)?
        .into_iter()
        .map(|entry| BlameLine {
            text: lines.get((entry.line as usize).wrapping_sub(1)).cloned().unwrap_or_default(),
            line: entry.line,
            revision: entry.revision,
            author: entry.author,
            date: entry.date,
        })
        .collect())
}
