// Unified diff parser for `svn diff --internal-diff` output.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DiffLine {
    /// "ctx" | "del" | "add"
    pub kind: &'static str,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub text: String,
    /// The line ended with CR LF (the CR is not part of `text`). Only serialized when true.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cr: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Hunk {
    pub header: String,
    pub old_start: u32,
    pub old_len: u32,
    pub new_start: u32,
    pub new_len: u32,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PropChange {
    pub name: String,
    /// "added" | "modified" | "deleted"
    pub action: &'static str,
    pub old: Option<String>,
    pub new: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DiffFile {
    pub path: String,
    pub binary: bool,
    pub too_large: Option<u64>,
    pub added: u32,
    pub removed: u32,
    pub hunks: Vec<Hunk>,
    pub props: Vec<PropChange>,
    /// Binary files only: the size in bytes of the working file, or of the file at the
    /// revision when a revision was asked for. Absent when it cannot be known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Binary files in a revision's diff only: the size before that revision.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_size: Option<u64>,
    /// Asked for with diff options: how many changed lines the options hide (added + removed lines
    /// of the plain diff minus those of the shown one).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden_lines: Option<u32>,
    /// Asked for with diff options: the plain diff has changes, the shown one has none (only whitespace
    /// or line ends differ).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub whitespace_only: bool,
    /// Almost all changed lines are only line-ending changes (at most a tenth stay with
    /// `--ignore-eol-style`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub eol_mostly: bool,
    /// The continuous changes (a "place") of the shown diff, in file order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<super::diffplus::ChangeGroup>,
    /// Working-copy diffs of a text file: what the file looked like when the diff was read; give it
    /// back to `svn_revert_hunk`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
}

impl DiffFile {
    pub fn empty(path: &str) -> Self {
        DiffFile {
            path: path.to_string(),
            binary: false,
            too_large: None,
            added: 0,
            removed: 0,
            hunks: Vec::new(),
            props: Vec::new(),
            size: None,
            base_size: None,
            hidden_lines: None,
            whitespace_only: false,
            eol_mostly: false,
            changes: Vec::new(),
            fingerprint: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DiffStat {
    pub path: String,
    pub added: u32,
    pub removed: u32,
}

const BINARY_MARKER: &str = "Cannot display: file marked as a binary type.";

fn parse_range(text: &str) -> Option<(u32, u32)> {
    let text = text.trim_start_matches(['-', '+']);
    match text.split_once(',') {
        Some((start, len)) => Some((start.parse().ok()?, len.parse().ok()?)),
        None => Some((text.parse().ok()?, 1)),
    }
}

fn parse_hunk_header(line: &str) -> Option<(u32, u32, u32, u32)> {
    let inner = line.strip_prefix("@@ ")?;
    let inner = &inner[..inner.find(" @@")?];
    let (old, new) = inner.split_once(' ')?;
    let (old_start, old_len) = parse_range(old)?;
    let (new_start, new_len) = parse_range(new)?;
    Some((old_start, old_len, new_start, new_len))
}

pub fn parse_unified_diff(text: &str) -> Vec<DiffFile> {
    let mut files: Vec<DiffFile> = Vec::new();
    let mut in_props = false;
    // Remaining old / new lines of the hunk being read. While either is > 0
    // every line belongs to the hunk, even when it looks like a header.
    let (mut old_left, mut new_left) = (0u32, 0u32);
    let (mut old_no, mut new_no) = (0u32, 0u32);
    // Remaining old / new value lines of the property hunk being read.
    let (mut prop_old_left, mut prop_new_left) = (0u32, 0u32);

    for raw in text.split('\n') {
        let cr = raw.ends_with('\r');
        let line = raw.strip_suffix('\r').unwrap_or(raw);

        if prop_old_left > 0 || prop_new_left > 0 {
            let Some(prop) = files.last_mut().and_then(|f| f.props.last_mut()) else { continue };
            if line.starts_with('\\') {
                continue;
            }
            let (kind, body) = match line.chars().next() {
                Some('-') => ('-', &line[1..]),
                Some('+') => ('+', &line[1..]),
                Some(' ') => (' ', &line[1..]),
                None => (' ', ""),
                _ => continue,
            };
            // A space-prefixed line is context only while both sides still
            // expect lines. svn:mergeinfo hunks like `## -0,0 +0,1 ##` carry
            // their value on space-prefixed lines that belong to one side.
            let mergeinfo = prop.name == "svn:mergeinfo";
            let body = if mergeinfo && kind == ' ' { body.trim_start() } else { body };
            let to_old = kind == '-' || (kind == ' ' && prop_old_left > 0);
            let to_new = kind == '+' || (kind == ' ' && prop_new_left > 0);
            if to_old {
                prop_old_left = prop_old_left.saturating_sub(1);
                push_value(&mut prop.old, body);
            }
            if to_new {
                prop_new_left = prop_new_left.saturating_sub(1);
                push_value(&mut prop.new, body);
            }
            continue;
        }
        if in_props && line.starts_with('\\') {
            continue;
        }
        if in_props {
            let action = [("Added: ", "added"), ("Modified: ", "modified"), ("Deleted: ", "deleted")]
                .into_iter()
                .find_map(|(prefix, action)| line.strip_prefix(prefix).map(|name| (name, action)));
            if let (Some((name, action)), Some(file)) = (action, files.last_mut()) {
                file.props.push(PropChange { name: name.to_string(), action, old: None, new: None });
                continue;
            }
            if let Some(inner) = line.strip_prefix("## ").and_then(|l| l.strip_suffix(" ##")) {
                if let Some((old, new)) = inner.split_once(' ') {
                    if let (Some((_, ol)), Some((_, nl))) = (parse_range(old), parse_range(new)) {
                        prop_old_left = ol;
                        prop_new_left = nl;
                    }
                }
                continue;
            }
        }
        let in_hunk = old_left > 0 || new_left > 0;

        if in_hunk || (line.starts_with('\\') && !files.is_empty()) {
            let Some(file) = files.last_mut() else { continue };
            let Some(hunk) = file.hunks.last_mut() else { continue };
            if line.starts_with('\\') {
                // "\ No newline at end of file" is a marker, not content.
                continue;
            }
            let (kind, body) = match line.chars().next() {
                Some('-') => ("del", &line[1..]),
                Some('+') => ("add", &line[1..]),
                Some(' ') => ("ctx", &line[1..]),
                // A blank context line whose leading space was stripped.
                None => ("ctx", ""),
                _ => continue,
            };
            let entry = match kind {
                "del" => {
                    old_left = old_left.saturating_sub(1);
                    file.removed += 1;
                    old_no += 1;
                    DiffLine { kind, old_no: Some(old_no), new_no: None, text: body.to_string(), cr }
                }
                "add" => {
                    new_left = new_left.saturating_sub(1);
                    file.added += 1;
                    new_no += 1;
                    DiffLine { kind, old_no: None, new_no: Some(new_no), text: body.to_string(), cr }
                }
                _ => {
                    old_left = old_left.saturating_sub(1);
                    new_left = new_left.saturating_sub(1);
                    old_no += 1;
                    new_no += 1;
                    DiffLine {
                        kind,
                        old_no: Some(old_no),
                        new_no: Some(new_no),
                        text: body.to_string(),
                        cr,
                    }
                }
            };
            hunk.lines.push(entry);
            continue;
        }

        if let Some(path) = line.strip_prefix("Index: ") {
            files.push(DiffFile::empty(path));
            in_props = false;
        } else if line.starts_with("Property changes on: ") {
            in_props = true;
        } else if line == BINARY_MARKER {
            if let Some(file) = files.last_mut() {
                if !in_props {
                    file.binary = true;
                }
            }
        } else if !in_props && line.starts_with("@@ ") {
            if let (Some(file), Some((os, ol, ns, nl))) = (files.last_mut(), parse_hunk_header(line)) {
                file.hunks.push(Hunk {
                    header: line.to_string(),
                    old_start: os,
                    old_len: ol,
                    new_start: ns,
                    new_len: nl,
                    lines: Vec::new(),
                });
                old_left = ol;
                new_left = nl;
                old_no = os.saturating_sub(1);
                new_no = ns.saturating_sub(1);
                if ol == 0 {
                    old_no = os;
                }
                if nl == 0 {
                    new_no = ns;
                }
            }
        }
    }
    files
}

fn push_value(slot: &mut Option<String>, body: &str) {
    match slot {
        Some(value) => {
            value.push('\n');
            value.push_str(body);
        }
        None => *slot = Some(body.to_string()),
    }
}

/// Parse `svn diff --force` output. A section holding a NUL byte or bytes that
/// are not valid UTF-8 (shown as U+FFFD) is real binary content: it is reported
/// as `binary` with no hunks and no line counts.
pub fn parse_diff_output(text: &str) -> Vec<DiffFile> {
    let mut starts: Vec<usize> = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with("Index: ") {
            starts.push(offset);
        }
        offset += line.len();
    }
    starts.push(text.len());
    let mut files = Vec::new();
    for pair in starts.windows(2) {
        let section = &text[pair[0]..pair[1]];
        if section.contains(['\0', '\u{FFFD}']) {
            let path = section
                .lines()
                .next()
                .and_then(|l| l.strip_prefix("Index: "))
                .unwrap_or("");
            let mut file = DiffFile::empty(path);
            file.binary = true;
            files.push(file);
        } else {
            files.extend(parse_unified_diff(section));
        }
    }
    files
}

pub fn stats(files: &[DiffFile]) -> Vec<DiffStat> {
    files
        .iter()
        .map(|f| DiffStat { path: f.path.clone(), added: f.added, removed: f.removed })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODIFIED: &str = "Index: a.txt\n\
===================================================================\n\
--- a.txt\t(revision 1)\n\
+++ a.txt\t(working copy)\n\
@@ -1,3 +1,3 @@\n one\n-two\n+TWO\n three\n\
@@ -10,2 +10,3 @@\n ten\n+ten-and-a-half\n eleven\n";

    #[test]
    fn modified_file_with_two_hunks() {
        let files = parse_unified_diff(MODIFIED);
        assert_eq!(files.len(), 1);
        let f = &files[0];
        assert_eq!((f.path.as_str(), f.added, f.removed), ("a.txt", 2, 1));
        assert_eq!(f.hunks.len(), 2);
        let h = &f.hunks[0];
        assert_eq!((h.old_start, h.old_len, h.new_start, h.new_len), (1, 3, 1, 3));
        assert_eq!(h.lines[1], DiffLine { kind: "del", old_no: Some(2), new_no: None, text: "two".into(), cr: false });
        assert_eq!(h.lines[2], DiffLine { kind: "add", old_no: None, new_no: Some(2), text: "TWO".into(), cr: false });
        assert_eq!(h.lines[3].old_no, Some(3));
        let h2 = &f.hunks[1];
        assert_eq!(h2.lines[1].new_no, Some(11));
        assert_eq!(h2.lines[2].old_no, Some(11));
        assert_eq!(h2.lines[2].new_no, Some(12));
    }

    #[test]
    fn crlf_lines_keep_the_flag() {
        let text = "Index: a.txt\r\n=====\r\n--- a.txt\t(revision 1)\r\n+++ a.txt\t(working copy)\r\n@@ -1,2 +1,2 @@\r\n one\r\n-two\r\n+TWO\n";
        let f = &parse_unified_diff(text)[0];
        let lines = &f.hunks[0].lines;
        assert!(lines[0].cr && lines[1].cr && !lines[2].cr);
        assert_eq!(lines[1].text, "two");
        let json = serde_json::to_string(&lines[2]).unwrap();
        assert!(!json.contains("\"cr\""));
    }

    #[test]
    fn added_file() {
        let text = "Index: new.txt\n=====\n--- new.txt\t(nonexistent)\n+++ new.txt\t(working copy)\n@@ -0,0 +1,2 @@\n+a\n+b\n";
        let f = &parse_unified_diff(text)[0];
        assert_eq!((f.added, f.removed), (2, 0));
        assert_eq!(f.hunks[0].lines[0].new_no, Some(1));
        assert_eq!(f.hunks[0].lines[1].new_no, Some(2));
    }

    #[test]
    fn deleted_file() {
        let text = "Index: old.txt\n=====\n--- old.txt\t(revision 1)\n+++ old.txt\t(nonexistent)\n@@ -1,2 +0,0 @@\n-a\n-b\n";
        let f = &parse_unified_diff(text)[0];
        assert_eq!((f.added, f.removed), (0, 2));
        assert_eq!(f.hunks[0].lines[1].old_no, Some(2));
    }

    #[test]
    fn binary_file() {
        let text = "Index: img.png\n=====\n--- img.png\t(revision 1)\n+++ img.png\t(working copy)\n\nProperty changes on: img.png\n___________________\nAdded: svn:mime-type\n## -0,0 +1 ##\n+application/octet-stream\n\\ No newline at end of property\n";
        let b = "Index: img.png\n=====\nCannot display: file marked as a binary type.\nsvn:mime-type = application/octet-stream\n";
        let f = &parse_unified_diff(b)[0];
        assert!(f.binary);
        assert!(f.hunks.is_empty());
        // Property sections never create hunks or count as line changes.
        let g = &parse_unified_diff(text)[0];
        assert!(g.hunks.is_empty());
        assert_eq!((g.added, g.removed), (0, 0));
    }

    #[test]
    fn no_newline_marker_is_not_a_line() {
        let text = "Index: a\n=====\n--- a\t(revision 1)\n+++ a\t(working copy)\n@@ -1 +1 @@\n-x\n\\ No newline at end of file\n+y\n\\ No newline at end of file\n";
        let f = &parse_unified_diff(text)[0];
        assert_eq!(f.hunks[0].lines.len(), 2);
        assert_eq!((f.added, f.removed), (1, 1));
        assert_eq!(f.hunks[0].old_len, 1);
    }

    #[test]
    fn chinese_path_and_header_lookalike_content() {
        let text = "Index: 目录/文件.txt\n=====\n--- 目录/文件.txt\t(revision 1)\n+++ 目录/文件.txt\t(working copy)\n@@ -1,2 +1,2 @@\n--- 横线\n+++ 加号\n 保留\n";
        // "--- 横线" is a deleted line "-- 横线"; "+++ 加号" an added "++ 加号".
        let f = &parse_unified_diff(text)[0];
        assert_eq!(f.path, "目录/文件.txt");
        assert_eq!(f.hunks[0].lines[0].text, "-- 横线");
        assert_eq!(f.hunks[0].lines[1].text, "++ 加号");
        assert_eq!((f.added, f.removed), (1, 1));
    }

    #[test]
    fn several_files() {
        let text = format!("{MODIFIED}\nIndex: b.txt\n=====\n--- b.txt\t(revision 1)\n+++ b.txt\t(working copy)\n@@ -1 +1 @@\n-1\n+2\n");
        let files = parse_unified_diff(&text);
        assert_eq!(files.len(), 2);
        assert_eq!(stats(&files)[1], DiffStat { path: "b.txt".into(), added: 1, removed: 1 });
    }

    fn prop(name: &str, action: &'static str, old: Option<&str>, new: Option<&str>) -> PropChange {
        PropChange {
            name: name.into(),
            action,
            old: old.map(String::from),
            new: new.map(String::from),
        }
    }

    const PROPS_ONLY: &str = "Index: .\n\
===================================================================\n\
--- .\t(revision 3)\n\
+++ .\t(working copy)\n\
\n\
Property changes on: .\n\
___________________________________________________________________\n\
Added: svn:ignore\n\
## -0,0 +1,2 ##\n\
+build\n\
+*.log\n";

    #[test]
    fn added_mergeinfo_has_no_old_value() {
        let text = "Index: .\n=====\n--- .\t(revision 4)\n+++ .\t(working copy)\n\nProperty changes on: .\n___________________\nAdded: svn:mergeinfo\n## -0,0 +0,1 ##\n   Merged /branches/f:r3-4\n";
        let files = parse_unified_diff(text);
        assert_eq!(files[0].props, vec![prop("svn:mergeinfo", "added", None, Some("Merged /branches/f:r3-4"))]);
    }

    #[test]
    fn property_only_change() {
        let files = parse_unified_diff(PROPS_ONLY);
        assert_eq!(files.len(), 1);
        let f = &files[0];
        assert_eq!(f.path, ".");
        assert!(f.hunks.is_empty());
        assert_eq!((f.added, f.removed), (0, 0));
        assert_eq!(f.props, vec![prop("svn:ignore", "added", None, Some("build\n*.log"))]);
    }

    #[test]
    fn text_then_properties_added_modified_deleted() {
        let text = format!(
            "{MODIFIED}\nProperty changes on: a.txt\n_____\n\
Added: svn:ignore\n## -0,0 +1 ##\n+x\n\\ No newline at end of property\n\
Modified: svn:eol-style\n## -1 +1 ##\n-CRLF\n+native\n\
Deleted: svn:keywords\n## -1 +0,0 ##\n-Id\n"
        );
        let f = &parse_unified_diff(&text)[0];
        assert_eq!((f.added, f.removed, f.hunks.len()), (2, 1, 2));
        assert_eq!(f.hunks[1].lines.len(), 3);
        assert_eq!(
            f.props,
            vec![
                prop("svn:ignore", "added", None, Some("x")),
                prop("svn:eol-style", "modified", Some("CRLF"), Some("native")),
                prop("svn:keywords", "deleted", Some("Id"), None),
            ]
        );
    }

    #[test]
    fn multiline_and_chinese_values_with_header_lookalikes() {
        let text = "Index: .\n=====\n--- .\t(revision 3)\n+++ .\t(working copy)\n\nProperty changes on: .\n_____\n\
Modified: svn:ignore\n## -1,2 +1,3 ##\n 旧目录\n-临时\n+Index: x\n+构建 产物\n";
        let f = &parse_unified_diff(text)[0];
        assert_eq!(f.props.len(), 1);
        assert_eq!(f.props[0].old.as_deref(), Some("旧目录\n临时"));
        assert_eq!(f.props[0].new.as_deref(), Some("旧目录\nIndex: x\n构建 产物"));
        assert_eq!(parse_unified_diff(text).len(), 1);
    }

    #[test]
    fn history_diff_property_change() {
        // `svn diff -c N` has the same layout, with revision labels.
        let text = "Index: sub\n=====\n--- sub\t(revision 4)\n+++ sub\t(revision 5)\n\nProperty changes on: sub\n_____\nModified: svn:ignore\n## -1 +1 ##\n-a\n+b\n\nIndex: f.txt\n=====\n--- f.txt\t(revision 4)\n+++ f.txt\t(revision 5)\n@@ -1 +1 @@\n-1\n+2\n";
        let files = parse_unified_diff(text);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].props, vec![prop("svn:ignore", "modified", Some("a"), Some("b"))]);
        assert!(files[1].props.is_empty());
        assert_eq!((files[1].added, files[1].removed), (1, 1));
    }
}
