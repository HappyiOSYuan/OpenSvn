// The "all files" side of a working copy: directory listing, item details, locks, ignore rules,
// rename / move / delete (with undo) and properties. OpenSvn original code.
//
// svn stays the authority: every change is an ordinary svn command through the executor, parsed
// from `--xml`; nothing here touches wc.db. Operations that can lose content store a time
// machine snapshot first (kinds `move`, `delete`, `ignore`, `prop`).

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use crate::svn::executor::SvnError;

pub mod ignore;
pub mod list;
pub mod locks;
pub mod moves;
pub mod props;
#[cfg(test)]
mod tests;

/// A path relative to the working copy: `/` separated, no `..`, not absolute. `""` and `.` are
/// the working copy root and come back as `.`.
pub(crate) fn clean_rel(path: &str) -> Result<String, SvnError> {
    let text = path.trim().replace('\\', "/");
    let text = text.trim_end_matches('/');
    let text = text.strip_prefix("./").unwrap_or(text);
    if text.is_empty() || text == "." {
        return Ok(".".to_string());
    }
    let bad = text.starts_with('/')
        || text.split('/').any(|p| p == ".." || p.is_empty())
        || text.contains(':') && text.as_bytes().get(1) == Some(&b':');
    if bad {
        return Err(SvnError::InvalidArguments(format!("无效的文件路径：{path}")));
    }
    Ok(text.to_string())
}

/// Like [`clean_rel`], but the working copy root is not allowed (an item, not the root).
pub(crate) fn clean_item(path: &str) -> Result<String, SvnError> {
    let rel = clean_rel(path)?;
    if rel == "." {
        return Err(SvnError::InvalidArguments("不能对工作副本的根目录执行这个操作".into()));
    }
    Ok(rel)
}

/// The directory part of a relative item path (`.` for an item in the root).
pub(crate) fn parent_of(rel: &str) -> String {
    match rel.rsplit_once('/') {
        Some((parent, _)) => parent.to_string(),
        None => ".".to_string(),
    }
}

pub(crate) fn name_of(rel: &str) -> &str {
    rel.rsplit_once('/').map(|(_, n)| n).unwrap_or(rel)
}

pub(crate) fn join_rel(dir: &str, name: &str) -> String {
    if dir == "." || dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

// ---- a small streaming XML walker -------------------------------------------------

pub(crate) enum Ev<'a> {
    /// `stack` holds the parents (not the element itself).
    Start { stack: &'a [String], name: &'a str, attrs: &'a [(String, String)] },
    /// `stack` ends with the element the text belongs to.
    Text { stack: &'a [String], text: &'a str },
    End { name: &'a str },
}

pub(crate) fn attr_of<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn read_attrs(e: &BytesStart) -> Result<Vec<(String, String)>, SvnError> {
    let mut out = Vec::new();
    for attr in e.attributes().flatten() {
        let key = String::from_utf8_lossy(attr.key.as_ref()).into_owned();
        let value = attr.unescape_value().map_err(|x| SvnError::ParseError(x.to_string()))?.into_owned();
        out.push((key, value));
    }
    Ok(out)
}

/// Walk the events of `xml`, handing each element start, text and end to `f`.
pub(crate) fn walk(xml: &str, mut f: impl FnMut(Ev<'_>)) -> Result<(), SvnError> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let attrs = read_attrs(e)?;
                f(Ev::Start { stack: &stack, name: &name, attrs: &attrs });
                stack.push(name);
            }
            Ok(Event::Empty(ref e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let attrs = read_attrs(e)?;
                f(Ev::Start { stack: &stack, name: &name, attrs: &attrs });
                f(Ev::End { name: &name });
            }
            Ok(Event::Text(ref t)) => {
                let text = t.unescape().map_err(|x| SvnError::ParseError(x.to_string()))?;
                f(Ev::Text { stack: &stack, text: &text });
            }
            Ok(Event::CData(ref c)) => {
                let text = String::from_utf8_lossy(c).into_owned();
                f(Ev::Text { stack: &stack, text: &text });
            }
            Ok(Event::End(_)) => {
                if let Some(name) = stack.pop() {
                    f(Ev::End { name: &name });
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::ParseError(e.to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

/// A lock as svn reports it (`<lock>` in status, info and the repository status).
#[derive(Debug, Clone, Default, serde::Serialize, PartialEq, Eq)]
pub struct LockData {
    pub owner: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// ISO time the lock was taken.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    /// ISO time the lock expires; most locks do not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires: Option<String>,
    /// The lock token (kept for comparing a local lock with the server's; not sent to the UI).
    #[serde(skip)]
    pub token: String,
}

/// Collects the children of one `<lock>` element.
#[derive(Default)]
pub(crate) struct LockBuilder {
    lock: LockData,
    active: bool,
}

impl LockBuilder {
    pub(crate) fn start(&mut self) {
        self.lock = LockData::default();
        self.active = true;
    }

    pub(crate) fn text(&mut self, field: &str, text: &str) {
        if !self.active {
            return;
        }
        let value = text.to_string();
        match field {
            "token" => self.lock.token.push_str(&value),
            "owner" => self.lock.owner.push_str(&value),
            "comment" => self.lock.comment.get_or_insert_with(String::new).push_str(&value),
            "created" => self.lock.created.get_or_insert_with(String::new).push_str(&value),
            "expires" => self.lock.expires.get_or_insert_with(String::new).push_str(&value),
            _ => {}
        }
    }

    pub(crate) fn finish(&mut self) -> Option<LockData> {
        if !self.active {
            return None;
        }
        self.active = false;
        let mut lock = std::mem::take(&mut self.lock);
        lock.comment = lock.comment.filter(|c| !c.is_empty());
        Some(lock)
    }
}

/// Write `text` to a temporary file (`propset -F`): multi-line values and values svn would read
/// as options go through safely.
pub(crate) fn temp_file_with(text: &str) -> Result<tempfile::NamedTempFile, SvnError> {
    use std::io::Write;
    let mut temp =
        tempfile::NamedTempFile::new().map_err(|e| SvnError::CommandFailed(format!("无法创建临时文件：{e}")))?;
    temp.write_all(text.as_bytes())
        .and_then(|_| temp.flush())
        .map_err(|e| SvnError::CommandFailed(format!("无法写入临时文件：{e}")))?;
    Ok(temp)
}
