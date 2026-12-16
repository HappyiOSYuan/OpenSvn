// Unified diff parser for `svn diff --internal-diff` output.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DiffLine {
    /// "ctx" | "del" | "add"
    pub kind: &'static str,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub text: String,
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
pub struct DiffFile {
    pub path: String,
    pub binary: bool,
    pub too_large: Option<u64>,
    pub added: u32,
    pub removed: u32,
    pub hunks: Vec<Hunk>,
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

    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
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
                    DiffLine { kind, old_no: Some(old_no), new_no: None, text: body.to_string() }
                }
                "add" => {
                    new_left = new_left.saturating_sub(1);
                    file.added += 1;
                    new_no += 1;
                    DiffLine { kind, old_no: None, new_no: Some(new_no), text: body.to_string() }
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
        assert_eq!(h.lines[1], DiffLine { kind: "del", old_no: Some(2), new_no: None, text: "two".into() });
        assert_eq!(h.lines[2], DiffLine { kind: "add", old_no: None, new_no: Some(2), text: "TWO".into() });
        assert_eq!(h.lines[3].old_no, Some(3));
        let h2 = &f.hunks[1];
        assert_eq!(h2.lines[1].new_no, Some(11));
        assert_eq!(h2.lines[2].old_no, Some(11));
        assert_eq!(h2.lines[2].new_no, Some(12));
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
}
