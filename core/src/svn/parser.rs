// Adapted from OrcaSVN (MIT) src/svn/parser.rs.
// Copyright (c) 2026 VoidOrca. See THIRD_PARTY_NOTICES.md.
// Dropped for M0: property / info-revisions / blame parsers.

use super::types::{SvnInfo, SvnLogEntry, SvnLogPath, SvnStatus};
use quick_xml::events::Event;
use quick_xml::Reader;

use super::executor::SvnError;

/// Conflict kinds of one status entry, primary first (tree, text, property).
fn conflict_kinds(text: bool, property: bool, tree: bool) -> Vec<&'static str> {
    let mut kinds = Vec::new();
    if tree {
        kinds.push("tree");
    }
    if text {
        kinds.push("text");
    }
    if property {
        kinds.push("property");
    }
    kinds
}

/// svn on Windows prints backslashes; inventories use forward slashes.
pub(crate) fn slashes(path: &str) -> String {
    #[cfg(windows)]
    {
        path.replace('\\', "/")
    }
    #[cfg(not(windows))]
    {
        path.to_string()
    }
}

/// A name OpenSvn gave a file for a moment (`.opensvn-<tag>-<pid>-<n>`) while it moved things
/// around. It is never shown to the user and never triggers a refresh.
pub fn is_temp_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix(".opensvn-") else { return false };
    let mut parts = rest.rsplitn(3, '-');
    let (Some(seq), Some(pid), Some(tag)) = (parts.next(), parts.next(), parts.next()) else { return false };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    digits(seq) && digits(pid) && !tag.is_empty() && tag.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Any component of the path (`/` or `\\` separated) is such a name.
pub fn has_temp_component(path: &str) -> bool {
    path.split(['/', '\\']).any(is_temp_name)
}

pub fn parse_status_xml(xml: &str) -> Result<Vec<SvnStatus>, SvnError> {
    let mut statuses = Vec::new();
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();

    let mut in_entry = false;
    let mut current_path = String::new();
    let mut status_code = String::new();
    let mut prop_status = String::new();
    let mut locked = false;
    let mut switched = false;
    let mut history = false;
    let mut changelist: Option<String> = None;
    let mut text_conflicted = false;
    let mut tree_conflicted = false;
    let mut moved_from: Option<String> = None;
    let mut moved_to: Option<String> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"changelist" => {
                changelist = None;
                for attr in e.attributes().flatten() {
                    if attr.key.as_ref() == b"name" {
                        let name = attr
                            .unescape_value()
                            .map_err(|error| SvnError::ParseError(error.to_string()))?
                            .into_owned();
                        if !name.trim().is_empty() {
                            changelist = Some(name);
                        }
                    }
                }
            }
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => match e.name().as_ref() {
                b"entry" => {
                    in_entry = true;
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"path" {
                            current_path = attr
                                .unescape_value()
                                .map_err(|e| SvnError::ParseError(e.to_string()))?
                                .into_owned();
                            // Filesystem inventories use forward slashes. SVN on
                            // Windows emits backslashes even for scoped targets.
                            #[cfg(windows)]
                            {
                                current_path = current_path.replace('\\', "/");
                            }
                        }
                    }
                }
                b"wc-status" if in_entry => {
                    for attr in e.attributes().flatten() {
                        match attr.key.as_ref() {
                            b"item" => {
                                status_code = String::from_utf8_lossy(&attr.value).to_string();
                                text_conflicted = status_code == "conflicted";
                            }
                            b"props" => {
                                prop_status = String::from_utf8_lossy(&attr.value).to_string();
                            }
                            b"locked" => {
                                locked = attr.value.as_ref() == b"true";
                            }
                            b"switched" => {
                                switched = attr.value.as_ref() == b"true";
                            }
                            b"history" | b"copied" => {
                                history = attr.value.as_ref() == b"true";
                            }
                            b"tree-conflicted" => {
                                tree_conflicted = attr.value.as_ref() == b"true";
                            }
                            b"moved-from" => {
                                moved_from = attr.unescape_value().ok().map(|v| slashes(&v));
                            }
                            b"moved-to" => {
                                moved_to = attr.unescape_value().ok().map(|v| slashes(&v));
                            }
                            _ => {}
                        }
                    }
                    // SVN reports a tree conflict beside an otherwise normal item.
                    if tree_conflicted {
                        status_code = "conflicted".to_string();
                    }
                }
                _ => {}
            },
            Ok(Event::End(ref e)) => {
                if e.name().as_ref() == b"entry" && in_entry {
                    let kinds = conflict_kinds(text_conflicted, prop_status == "conflicted", tree_conflicted);
                    statuses.push(SvnStatus {
                        path: current_path.clone(),
                        status: status_code.clone(),
                        status_code: status_code.clone(),
                        prop_status: if prop_status.is_empty() {
                            "none".to_string()
                        } else {
                            prop_status.clone()
                        },
                        locked,
                        switched,
                        history,
                        changelist: changelist.clone(),
                        conflict_files: Vec::new(),
                        conflict_kind: kinds.first().map(|k| k.to_string()),
                        conflict_kinds: kinds.iter().map(|k| k.to_string()).collect(),
                        size: None,
                        kind: None,
                        moved_from: moved_from.take(),
                        moved_to: moved_to.take(),
                    });
                    in_entry = false;
                    text_conflicted = false;
                    tree_conflicted = false;
                    current_path.clear();
                    status_code.clear();
                    prop_status.clear();
                    locked = false;
                    switched = false;
                    history = false;
                } else if e.name().as_ref() == b"changelist" {
                    // 分组只作用于容器内的文件，后续普通文件不继承上一个分组。
                    changelist = None;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::ParseError(e.to_string())),
            _ => {}
        }
        buf.clear();
    }

    statuses.retain(|s| !has_temp_component(&s.path));
    Ok(statuses)
}

/// Result of `svn status -u -v --xml`: what the server changed beyond the
/// working copy, and the lowest BASE revision in the tree.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct StatusUpdates {
    /// `(path, BASE revision of that path)` for items whose repos-status says
    /// modified / added / deleted / replaced.
    pub out_of_date: Vec<(String, u64)>,
    pub min_revision: Option<u64>,
    /// Files changed on the server that have local changes too (same rules as the update preflight).
    pub both_changed: u64,
}

pub fn parse_status_updates_xml(xml: &str) -> Result<StatusUpdates, SvnError> {
    let mut out = StatusUpdates::default();
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut path = String::new();
    let mut revision: u64 = 0;
    let (mut wc_item, mut wc_props) = (String::new(), String::new());
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => match e.name().as_ref() {
                b"entry" => {
                    revision = 0;
                    wc_item.clear();
                    wc_props.clear();
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"path" {
                            path = attr
                                .unescape_value()
                                .map_err(|e| SvnError::ParseError(e.to_string()))?
                                .into_owned();
                            #[cfg(windows)]
                            {
                                path = path.replace('\\', "/");
                            }
                        }
                    }
                }
                b"wc-status" => {
                    for attr in e.attributes().flatten() {
                        match attr.key.as_ref() {
                            b"item" => wc_item = String::from_utf8_lossy(&attr.value).to_string(),
                            b"props" => wc_props = String::from_utf8_lossy(&attr.value).to_string(),
                            _ => {}
                        }
                        if attr.key.as_ref() == b"revision" {
                            if let Ok(r) = String::from_utf8_lossy(&attr.value).parse::<u64>() {
                                revision = r;
                                out.min_revision = Some(out.min_revision.map_or(r, |m| m.min(r)));
                            }
                        }
                    }
                }
                b"repos-status" => {
                    let item = e
                        .attributes()
                        .flatten()
                        .find(|a| a.key.as_ref() == b"item")
                        .map(|a| String::from_utf8_lossy(&a.value).to_string())
                        .unwrap_or_default();
                    let props = e
                        .attributes()
                        .flatten()
                        .find(|a| a.key.as_ref() == b"props")
                        .map(|a| String::from_utf8_lossy(&a.value).to_string())
                        .unwrap_or_default();
                    let changed = matches!(item.as_str(), "modified" | "added" | "deleted" | "replaced")
                        || props == "modified";
                    if changed {
                        out.out_of_date.push((path.clone(), revision));
                        let entry = super::preflight::UEntry {
                            path: path.clone(),
                            wc_item: wc_item.clone(),
                            wc_props: wc_props.clone(),
                            wc_revision: revision,
                            repos_item: item.clone(),
                            repos_props: props.clone(),
                        };
                        if super::preflight::classify(&entry, false).is_some() {
                            out.both_changed += 1;
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::ParseError(e.to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(out)
}

/// The `<size>` of the first entry of `svn list --xml` (a file; directories have none).
pub fn parse_list_size(xml: &str) -> Option<u64> {
    let mut reader = Reader::from_str(xml);
    let mut in_size = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"size" => in_size = true,
            Ok(Event::Text(ref e)) if in_size => return e.unescape().ok()?.trim().parse().ok(),
            Ok(Event::End(_)) => in_size = false,
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

pub fn parse_log_xml(xml: &str) -> Result<Vec<SvnLogEntry>, SvnError> {
    let mut entries = Vec::new();
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();

    let mut in_logentry = false;
    let mut in_author = false;
    let mut in_date = false;
    let mut in_msg = false;
    let mut in_path = false;

    let mut revision: u64 = 0;
    let mut author = String::new();
    let mut date = String::new();
    let mut message = String::new();
    let mut changed_paths: Vec<SvnLogPath> = Vec::new();
    let mut path_action = String::new();
    let mut path_kind = String::new();
    let mut path_copy: (Option<String>, Option<u64>) = (None, None);

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"logentry" => {
                    in_logentry = true;
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"revision" {
                            revision = String::from_utf8_lossy(&attr.value).parse().unwrap_or(0);
                        }
                    }
                }
                b"author" if in_logentry => in_author = true,
                b"date" if in_logentry => in_date = true,
                b"msg" if in_logentry => in_msg = true,
                b"path" if in_logentry => {
                    in_path = true;
                    path_action.clear();
                    path_kind.clear();
                    path_copy = (None, None);
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"action" {
                            path_action = String::from_utf8_lossy(&attr.value).to_string();
                        } else if attr.key.as_ref() == b"kind" {
                            path_kind = String::from_utf8_lossy(&attr.value).to_string();
                        } else if attr.key.as_ref() == b"copyfrom-path" {
                            path_copy.0 = Some(String::from_utf8_lossy(&attr.value).to_string());
                        } else if attr.key.as_ref() == b"copyfrom-rev" {
                            path_copy.1 = String::from_utf8_lossy(&attr.value).parse().ok();
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::Text(ref e)) => {
                let text = e.unescape().unwrap_or_default().to_string();
                if in_author {
                    author.push_str(&text);
                } else if in_date {
                    date.push_str(&text);
                } else if in_msg {
                    message.push_str(&text);
                } else if in_path {
                    changed_paths.push(SvnLogPath {
                        path: text,
                        action: path_action.clone(),
                        kind: path_kind.clone(),
                        copyfrom_path: path_copy.0.take(),
                        copyfrom_rev: path_copy.1.take(),
                    });
                }
            }
            Ok(Event::End(ref e)) => match e.name().as_ref() {
                b"author" => in_author = false,
                b"date" => in_date = false,
                b"msg" => in_msg = false,
                b"path" => {
                    in_path = false;
                    path_action.clear();
                }
                b"logentry" => {
                    entries.push(SvnLogEntry {
                        revision,
                        author: std::mem::take(&mut author),
                        date: std::mem::take(&mut date),
                        message: std::mem::take(&mut message),
                        changed_paths: std::mem::take(&mut changed_paths),
                    });
                    revision = 0;
                    in_logentry = false;
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::ParseError(e.to_string())),
            _ => {}
        }
        buf.clear();
    }

    Ok(entries)
}

/// One line of `svn blame --xml`. Lines without a `<commit>` (local changes)
/// have no revision, author or date; imported lines have no author.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlameEntry {
    pub line: u32,
    pub revision: Option<u64>,
    pub author: Option<String>,
    pub date: Option<String>,
}

pub fn parse_blame_xml(xml: &str) -> Result<Vec<BlameEntry>, SvnError> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut entries = Vec::new();
    let mut current: Option<BlameEntry> = None;
    let mut in_commit = false;
    let mut field = 0u8; // 1 author, 2 date
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"entry" => {
                    let mut line = 0;
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"line-number" {
                            line = String::from_utf8_lossy(&attr.value).parse().unwrap_or(0);
                        }
                    }
                    current = Some(BlameEntry { line, revision: None, author: None, date: None });
                }
                b"commit" if current.is_some() => {
                    in_commit = true;
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"revision" {
                            if let Some(entry) = current.as_mut() {
                                entry.revision = String::from_utf8_lossy(&attr.value).parse().ok();
                            }
                        }
                    }
                }
                b"author" if in_commit => field = 1,
                b"date" if in_commit => field = 2,
                _ => {}
            },
            Ok(Event::Text(ref e)) => {
                let text = e.unescape().unwrap_or_default().to_string();
                if let Some(entry) = current.as_mut() {
                    match field {
                        1 => entry.author = Some(text),
                        2 => entry.date = Some(text),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(ref e)) => match e.name().as_ref() {
                b"author" | b"date" => field = 0,
                b"commit" => in_commit = false,
                b"entry" => {
                    if let Some(entry) = current.take() {
                        entries.push(entry);
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::ParseError(e.to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(entries)
}

pub fn parse_info_xml(xml: &str) -> Result<SvnInfo, SvnError> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();

    let mut path_val = String::new();
    let mut url = String::new();
    let mut repository_root = String::new();
    let mut revision: u64 = 0;
    let mut node_kind = String::new();
    let mut schedule = String::new();
    let mut uuid = String::new();

    let mut in_entry = false;
    let mut in_wc_info = false;
    let mut current_tag = String::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                match tag.as_str() {
                    "entry" => {
                        in_entry = true;
                        for attr in e.attributes().flatten() {
                            match String::from_utf8_lossy(attr.key.as_ref()).as_ref() {
                                "path" => {
                                    path_val = attr
                                        .unescape_value()
                                        .map_err(|e| SvnError::ParseError(e.to_string()))?
                                        .into_owned()
                                }
                                "kind" => {
                                    node_kind = String::from_utf8_lossy(&attr.value).to_string()
                                }
                                "revision" => {
                                    revision =
                                        String::from_utf8_lossy(&attr.value).parse().unwrap_or(0)
                                }
                                _ => {}
                            }
                        }
                    }
                    "wc-info" if in_entry => in_wc_info = true,
                    "commit" if in_entry => {
                        for attr in e.attributes().flatten() {
                            if attr.key.as_ref() == b"revision" && revision == 0 {
                                revision =
                                    String::from_utf8_lossy(&attr.value).parse().unwrap_or(0);
                            }
                        }
                    }
                    "url" | "root" | "schedule" | "uuid" => {
                        current_tag = tag;
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(ref e)) => {
                let text = e.unescape().unwrap_or_default().to_string();
                match current_tag.as_str() {
                    "url" => url = text,
                    "root" => repository_root = text,
                    "uuid" => uuid = text,
                    "schedule" if in_wc_info => schedule = text,
                    _ => {}
                }
                current_tag.clear();
            }
            Ok(Event::End(ref e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                match tag.as_str() {
                    "wc-info" => in_wc_info = false,
                    "entry" => in_entry = false,
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::ParseError(e.to_string())),
            _ => {}
        }
        buf.clear();
    }

    if schedule.is_empty() {
        schedule = "normal".to_string();
    }

    Ok(SvnInfo {
        path: path_val,
        url,
        repository_root,
        revision,
        node_kind,
        schedule,
        uuid,
        pinned_revision: None,
    })
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn status_paths_normalize_windows_separators() {
        let xml = r#"<status><target path="."><entry path="src\sub\file@name.txt"><wc-status item="modified" props="none" /></entry></target></status>"#;
        let entries = super::parse_status_xml(xml).unwrap();
        assert_eq!(entries[0].path, "src/sub/file@name.txt");
    }

    use super::*;

    #[test]
    fn status_changelists_decode_names_and_do_not_leak_to_ungrouped_files() {
        let xml = r#"<status>
<target path="."><entry path="plain.txt"><wc-status item="modified" props="none"/></entry></target>
<changelist name="临时代码&amp;修复">
<entry path="src/a.rs"><wc-status item="modified" props="none"/></entry>
<entry path="src/b.rs"><wc-status item="added" props="none"/></entry>
</changelist>
<changelist name="next"><entry path="src/c.rs"><wc-status item="missing" props="none"/></entry></changelist>
<target path="."><entry path="after.txt"><wc-status item="unversioned" props="none"/></entry></target>
</status>"#;
        let entries = parse_status_xml(xml).unwrap();
        assert_eq!(entries.len(), 5);
        assert_eq!(entries[0].changelist, None);
        assert_eq!(entries[1].changelist.as_deref(), Some("临时代码&修复"));
        assert_eq!(entries[2].changelist.as_deref(), Some("临时代码&修复"));
        assert_eq!(entries[3].changelist.as_deref(), Some("next"));
        assert_eq!(entries[4].changelist, None);
    }

    #[test]
    fn status_changelists_ignore_empty_groups_and_empty_names() {
        let xml = r#"<status>
<changelist name="empty"/>
<target path="."><entry path="plain.txt"><wc-status item="modified" props="none"/></entry></target>
<changelist name=""></changelist>
<changelist name=" "><entry path="unnamed.txt"><wc-status item="modified" props="none"/></entry></changelist>
</status>"#;
        let entries = parse_status_xml(xml).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|entry| entry.changelist.is_none()));
        let previous = r#"{"path":"old.txt","status":"modified","status_code":"modified","prop_status":"none","locked":false,"history":false,"switched":false}"#;
        let entry: SvnStatus = serde_json::from_str(previous).unwrap();
        assert!(entry.changelist.is_none());
    }

    #[test]
    fn test_parse_status_xml_single_file() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<status>
<target path=".">
<entry path="src/main.rs">
<wc-status item="modified" props="none" revision="42"/>
</entry>
</target>
</status>"#;

        let result = parse_status_xml(xml).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].path, "src/main.rs");
        assert_eq!(result[0].status_code, "modified");
        assert!(!result[0].locked);
    }

    #[test]
    fn test_parse_status_xml_multiple_files() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<status>
<target path=".">
<entry path="a.rs"><wc-status item="modified" props="none"/></entry>
<entry path="b.txt"><wc-status item="unversioned" props="none"/></entry>
<entry path="c.txt"><wc-status item="deleted" props="none"/></entry>
</target>
</status>"#;

        let result = parse_status_xml(xml).unwrap();
        assert_eq!(result.len(), 3);
        assert_eq!(result[0].status_code, "modified");
        assert_eq!(result[1].status_code, "unversioned");
        assert_eq!(result[2].status_code, "deleted");
    }

    #[test]
    fn test_parse_status_xml_empty() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<status><target path="."></target></status>"#;
        let result = parse_status_xml(xml).unwrap();
        assert_eq!(result.len(), 0);
    }

    #[test]
    fn status_paths_decode_xml_entities() {
        let xml = r#"<status><target path="."><entry path="a&amp;b&lt;c&gt;.txt"><wc-status item="modified" props="none"/></entry></target></status>"#;
        let result = parse_status_xml(xml).unwrap();
        assert_eq!(result[0].path, "a&b<c>.txt");
    }

    #[test]
    fn parse_blame_xml_handles_missing_commit_and_author() {
        let xml = r#"<?xml version="1.0"?><blame><target path="a.txt">
<entry line-number="1"><commit revision="3"><author>张三</author><date>2026-01-02T03:04:05.000000Z</date></commit></entry>
<entry line-number="2"><commit revision="1"><date>2026-01-01T00:00:00.000000Z</date></commit></entry>
<entry line-number="3"></entry>
</target></blame>"#;
        let entries = parse_blame_xml(xml).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].revision, Some(3));
        assert_eq!(entries[0].author.as_deref(), Some("张三"));
        assert_eq!(entries[1].author, None);
        assert_eq!(entries[1].date.as_deref(), Some("2026-01-01T00:00:00.000000Z"));
        assert_eq!((entries[2].line, entries[2].revision), (3, None));
    }

    #[test]
    fn test_parse_log_xml_single_entry() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<log>
<logentry revision="100">
<author>john</author>
<date>2024-01-15T10:30:00Z</date>
<paths><path action="M">/trunk/src/main.rs</path></paths>
<msg>Fix bug</msg>
</logentry>
</log>"#;

        let result = parse_log_xml(xml).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].revision, 100);
        assert_eq!(result[0].author, "john");
        assert_eq!(result[0].message, "Fix bug");
        assert_eq!(result[0].changed_paths.len(), 1);
        assert_eq!(result[0].changed_paths[0].action, "M");
        assert_eq!(result[0].changed_paths[0].path, "/trunk/src/main.rs");
    }

    #[test]
    fn parse_list_size_reads_the_file_size() {
        let xml = r#"<lists><list path="x"><entry kind="file"><name>a.png</name><size>4821</size><commit revision="3"><author>a</author></commit></entry></list></lists>"#;
        assert_eq!(parse_list_size(xml), Some(4821));
        assert_eq!(parse_list_size(r#"<lists><list path="x"><entry kind="dir"><name>d</name></entry></list></lists>"#), None);
        assert_eq!(parse_list_size("<lists></lists>"), None);
    }

    #[test]
    fn parse_log_xml_reads_copyfrom() {
        let xml = r#"<log><logentry revision="9"><author>a</author><date>d</date>
<paths><path action="A" copyfrom-path="/trunk" copyfrom-rev="8" kind="dir">/tags/v1</path><path action="M" kind="file">/trunk/x</path></paths>
<msg>tag</msg></logentry></log>"#;
        let paths = &parse_log_xml(xml).unwrap()[0].changed_paths;
        assert_eq!((paths[0].copyfrom_path.as_deref(), paths[0].copyfrom_rev), (Some("/trunk"), Some(8)));
        assert_eq!(paths[0].path, "/tags/v1");
        assert_eq!((paths[1].copyfrom_path.as_deref(), paths[1].copyfrom_rev), (None, None));
    }

    #[test]
    fn test_parse_log_xml_multiple_entries() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<log>
<logentry revision="100"><author>john</author><date>2024-01-15Z</date><msg>Fix</msg></logentry>
<logentry revision="99"><author>jane</author><date>2024-01-14Z</date><msg>Add</msg></logentry>
</log>"#;

        let result = parse_log_xml(xml).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].revision, 100);
        assert_eq!(result[1].revision, 99);
    }

    #[test]
    fn test_parse_info_xml() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<info>
<entry path="." kind="dir">
<url>https://svn.example.com/repo/trunk</url>
<repository><root>https://svn.example.com/repo</root></repository>
<wc-info><schedule>normal</schedule></wc-info>
<commit revision="42"><author>john</author></commit>
</entry>
</info>"#;

        let result = parse_info_xml(xml).unwrap();
        assert_eq!(result.url, "https://svn.example.com/repo/trunk");
        assert_eq!(result.repository_root, "https://svn.example.com/repo");
        assert_eq!(result.revision, 42);
        assert_eq!(result.node_kind, "dir");
        assert_eq!(result.schedule, "normal");
    }
}
