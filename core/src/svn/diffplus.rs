// Diff options (ignore whitespace / line ends), the "places" of a diff, the file fingerprint,
// and the single-change patch used to revert one place. OpenSvn original code.
//
// A place is a run of changed lines with no unchanged line in between (not an svn hunk, which carries
// context and often wraps several unrelated places). Its four numbers say where it is: the first
// old / new line it covers, and how many old / new lines it has. A pure insertion has
// `old_count == 0` and `old_start` is the old line the inserted text goes before.

use std::future::Future;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::conflict::sha256_hex;
use super::diff::DiffFile;
use super::executor::SvnError;

/// The two switches of the diff view. Stored globally in the settings as `diff_options`.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiffOptions {
    /// Ignore all whitespace (`-x -w`).
    #[serde(default, alias = "ignoreSpace")]
    pub ignore_space: bool,
    /// Ignore line-ending differences (`-x --ignore-eol-style`).
    #[serde(default, alias = "ignoreEol")]
    pub ignore_eol: bool,
}

impl DiffOptions {
    pub fn is_off(&self) -> bool {
        !self.ignore_space && !self.ignore_eol
    }

    /// The one argument for `-x` (svn's `-x` takes a single argument; two switches are one string).
    pub fn extension(&self) -> Option<String> {
        match (self.ignore_space, self.ignore_eol) {
            (false, false) => None,
            (true, false) => Some("-w".into()),
            (false, true) => Some("--ignore-eol-style".into()),
            (true, true) => Some("-w --ignore-eol-style".into()),
        }
    }
}

/// How many changed lines (added + removed) stay when the changes are seen with line ends ignored,
/// out of how many, before the diff counts as "mostly line ends".
const EOL_MOSTLY_MIN_LINES: u32 = 10;

/// One place of a diff (see the top of this file).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChangeGroup {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
}

/// The places of one hunk: header numbers and the kinds (`ctx` / `del` / `add`) of its lines, in
/// order. Returns each place with the index of its first and one past its last line.
pub fn groups_in_hunk<'a>(
    old_start: u32,
    old_len: u32,
    new_start: u32,
    new_len: u32,
    kinds: impl IntoIterator<Item = &'a str>,
) -> Vec<(ChangeGroup, usize, usize)> {
    // With an empty range the header number is the line before it.
    let mut old_next = if old_len == 0 { old_start + 1 } else { old_start };
    let mut new_next = if new_len == 0 { new_start + 1 } else { new_start };
    let mut out: Vec<(ChangeGroup, usize, usize)> = Vec::new();
    let mut open: Option<(ChangeGroup, usize)> = None;
    let mut index = 0;
    for kind in kinds {
        match kind {
            "del" | "add" => {
                let (group, _) = open.get_or_insert((
                    ChangeGroup { old_start: old_next, old_count: 0, new_start: new_next, new_count: 0 },
                    index,
                ));
                if kind == "del" {
                    group.old_count += 1;
                    old_next += 1;
                } else {
                    group.new_count += 1;
                    new_next += 1;
                }
            }
            _ => {
                if let Some((group, first)) = open.take() {
                    out.push((group, first, index));
                }
                old_next += 1;
                new_next += 1;
            }
        }
        index += 1;
    }
    if let Some((group, first)) = open.take() {
        out.push((group, first, index));
    }
    out
}

/// The places of a parsed diff, in file order.
pub fn change_groups(file: &DiffFile) -> Vec<ChangeGroup> {
    file.hunks
        .iter()
        .flat_map(|h| groups_in_hunk(h.old_start, h.old_len, h.new_start, h.new_len, h.lines.iter().map(|l| l.kind)))
        .map(|(group, _, _)| group)
        .collect()
}

fn changed_lines(file: &DiffFile) -> u32 {
    file.added + file.removed
}

/// What a working-copy file looked like: its size and a digest of its content. None when it cannot
/// be read. Compared before a single change is reverted.
pub fn fingerprint_of(full: &Path) -> Option<String> {
    let meta = std::fs::metadata(full).ok().filter(|m| m.is_file())?;
    let data = std::fs::read(full).ok()?;
    Some(format!("{}-{}", meta.len(), &sha256_hex(&data)[..16]))
}

/// Run a diff (`run(None)` is the plain one, `run(Some(ext))` the one with `-x ext`) and put the
/// view facts on the result: the places, the hidden line count and whether only whitespace changed
/// (when `options` are on), and whether the changes are mostly line ends. A binary or too-large file
/// is returned as the plain diff gives it.
pub async fn with_options<F, Fut>(options: DiffOptions, run: F) -> Result<DiffFile, SvnError>
where
    F: Fn(Option<String>) -> Fut,
    Fut: Future<Output = Result<DiffFile, SvnError>>,
{
    let plain = run(None).await?;
    if plain.binary || plain.too_large.is_some() {
        return Ok(plain);
    }
    let ext = options.extension();
    let mut shown = match &ext {
        Some(e) => run(Some(e.clone())).await?,
        None => plain.clone(),
    };
    if ext.is_some() {
        shown.hidden_lines = Some(changed_lines(&plain).saturating_sub(changed_lines(&shown)));
        shown.whitespace_only = !plain.hunks.is_empty() && shown.hunks.is_empty();
    }
    if changed_lines(&plain) >= EOL_MOSTLY_MIN_LINES {
        let kept = if options.ignore_eol && !options.ignore_space {
            changed_lines(&shown)
        } else {
            changed_lines(&run(Some("--ignore-eol-style".to_string())).await?)
        };
        shown.eol_mostly = kept * 10 <= changed_lines(&plain);
    }
    shown.changes = change_groups(&shown);
    Ok(shown)
}

// ---- one place as a patch -------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct RawLine {
    /// `' '`, `'-'` or `'+'`.
    pub tag: char,
    /// The line without its tag and without the final newline (a carriage return stays).
    pub text: String,
    /// A "\ No newline at end of file" marker follows the line.
    pub no_eol: bool,
}

impl RawLine {
    fn kind(&self) -> &'static str {
        match self.tag {
            '-' => "del",
            '+' => "add",
            _ => "ctx",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RawHunk {
    pub old_start: u32,
    pub old_len: u32,
    pub new_start: u32,
    pub new_len: u32,
    pub lines: Vec<RawLine>,
}

fn range_of(text: &str) -> Option<(u32, u32)> {
    let text = text.trim_start_matches(['-', '+']);
    match text.split_once(',') {
        Some((start, len)) => Some((start.parse().ok()?, len.parse().ok()?)),
        None => Some((text.parse().ok()?, 1)),
    }
}

/// `@@ -a,b +c,d @@` numbers, or None.
pub fn hunk_numbers(header: &str) -> Option<(u32, u32, u32, u32)> {
    let inner = header.strip_prefix("@@ ")?;
    let inner = &inner[..inner.find(" @@")?];
    let (old, new) = inner.split_once(' ')?;
    let (os, ol) = range_of(old)?;
    let (ns, nl) = range_of(new)?;
    Some((os, ol, ns, nl))
}

/// The hunks of the first file in `svn diff` text, with the original line text (carriage returns and
/// no-newline markers kept). Property sections are not read.
pub fn raw_hunks(text: &str) -> Vec<RawHunk> {
    let mut hunks: Vec<RawHunk> = Vec::new();
    let (mut old_left, mut new_left) = (0u32, 0u32);
    let mut seen_index = false;
    for line in text.split('\n') {
        if old_left > 0 || new_left > 0 {
            let Some(hunk) = hunks.last_mut() else { break };
            let (tag, body) = match line.chars().next() {
                Some(c @ ('-' | '+' | ' ')) => (c, &line[1..]),
                None => (' ', ""),
                Some('\\') => {
                    if let Some(last) = hunk.lines.last_mut() {
                        last.no_eol = true;
                    }
                    continue;
                }
                _ => continue,
            };
            match tag {
                '-' => old_left = old_left.saturating_sub(1),
                '+' => new_left = new_left.saturating_sub(1),
                _ => {
                    old_left = old_left.saturating_sub(1);
                    new_left = new_left.saturating_sub(1);
                }
            }
            hunk.lines.push(RawLine { tag, text: body.to_string(), no_eol: false });
            continue;
        }
        if line.starts_with('\\') {
            if let Some(last) = hunks.last_mut().and_then(|h| h.lines.last_mut()) {
                last.no_eol = true;
            }
            continue;
        }
        if line.starts_with("Index: ") {
            if seen_index {
                break;
            }
            seen_index = true;
        } else if line.starts_with("Property changes on: ") {
            break;
        } else if let Some((os, ol, ns, nl)) = hunk_numbers(line) {
            hunks.push(RawHunk { old_start: os, old_len: ol, new_start: ns, new_len: nl, lines: Vec::new() });
            old_left = ol;
            new_left = nl;
        }
    }
    hunks
}

/// The places of raw hunks: each with the hunk it is in and the first / one-past-last line index there.
pub fn raw_groups(hunks: &[RawHunk]) -> Vec<(ChangeGroup, usize, usize, usize)> {
    let mut out = Vec::new();
    for (h, hunk) in hunks.iter().enumerate() {
        for (group, first, end) in
            groups_in_hunk(hunk.old_start, hunk.old_len, hunk.new_start, hunk.new_len, hunk.lines.iter().map(RawLine::kind))
        {
            out.push((group, h, first, end));
        }
    }
    out
}

/// Context lines kept on each side of a single-place patch (svn's default).
const PATCH_CONTEXT: usize = 3;

/// A patch holding only `group` of `file`, with up to 3 lines of context each side. `base_label` and
/// `new_label` are what svn prints in the `---` / `+++` lines after the file name. None when the
/// text has no such place.
pub fn single_place_patch(
    diff_text: &str,
    file: &str,
    group: ChangeGroup,
    base_label: &str,
    new_label: &str,
) -> Option<String> {
    let hunks = raw_hunks(diff_text);
    let (_, h, first, end) = raw_groups(&hunks).into_iter().find(|(g, ..)| *g == group)?;
    let lines = &hunks[h].lines;
    let before = lines[..first].iter().rev().take(PATCH_CONTEXT).take_while(|l| l.tag == ' ').count();
    let after = lines[end..].iter().take(PATCH_CONTEXT).take_while(|l| l.tag == ' ').count();
    let old_len = before as u32 + group.old_count + after as u32;
    let new_len = before as u32 + group.new_count + after as u32;
    let old_start = if old_len == 0 { group.old_start.saturating_sub(1) } else { group.old_start - before as u32 };
    let new_start = if new_len == 0 { group.new_start.saturating_sub(1) } else { group.new_start - before as u32 };
    let mut out = format!(
        "Index: {file}\n===================================================================\n--- {file}\t({base_label})\n+++ {file}\t({new_label})\n@@ -{old_start},{old_len} +{new_start},{new_len} @@\n"
    );
    for line in &lines[first - before..end + after] {
        out.push(line.tag);
        out.push_str(&line.text);
        out.push('\n');
        if line.no_eol {
            out.push_str("\\ No newline at end of file\n");
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_is_one_argument() {
        assert_eq!(DiffOptions::default().extension(), None);
        assert_eq!(DiffOptions { ignore_space: true, ignore_eol: false }.extension().as_deref(), Some("-w"));
        assert_eq!(DiffOptions { ignore_space: false, ignore_eol: true }.extension().as_deref(), Some("--ignore-eol-style"));
        assert_eq!(
            DiffOptions { ignore_space: true, ignore_eol: true }.extension().as_deref(),
            Some("-w --ignore-eol-style")
        );
        let camel: DiffOptions = serde_json::from_str(r#"{"ignoreSpace":true}"#).unwrap();
        assert!(camel.ignore_space && !camel.ignore_eol);
    }

    const TEXT: &str = "Index: a.txt\n===================================================================\n--- a.txt\t(revision 1)\n+++ a.txt\t(working copy)\n@@ -1,9 +1,9 @@\n l1\n-l2\n+L2\n l3\n l4\n l5\n l6\n-l7\n+L7\n+L7b\n l8\n l9\n";

    #[test]
    fn places_are_runs_of_changed_lines() {
        let hunks = raw_hunks(TEXT);
        assert_eq!(hunks.len(), 1);
        let groups: Vec<ChangeGroup> = raw_groups(&hunks).into_iter().map(|(g, ..)| g).collect();
        assert_eq!(
            groups,
            vec![
                ChangeGroup { old_start: 2, old_count: 1, new_start: 2, new_count: 1 },
                ChangeGroup { old_start: 7, old_count: 1, new_start: 7, new_count: 2 },
            ]
        );
        // The parsed diff finds the same places.
        let parsed = super::super::diff::parse_unified_diff(TEXT).remove(0);
        assert_eq!(change_groups(&parsed), groups);
    }

    #[test]
    fn pure_insertion_and_empty_ranges() {
        let text = "Index: a\n===\n--- a\t(revision 1)\n+++ a\t(working copy)\n@@ -1,2 +1,3 @@\n x\n+ins\n y\n";
        let groups: Vec<ChangeGroup> = raw_groups(&raw_hunks(text)).into_iter().map(|(g, ..)| g).collect();
        assert_eq!(groups, vec![ChangeGroup { old_start: 2, old_count: 0, new_start: 2, new_count: 1 }]);
        let added = "Index: n\n===\n--- n\t(nonexistent)\n+++ n\t(working copy)\n@@ -0,0 +1,2 @@\n+a\n+b\n";
        let groups: Vec<ChangeGroup> = raw_groups(&raw_hunks(added)).into_iter().map(|(g, ..)| g).collect();
        assert_eq!(groups, vec![ChangeGroup { old_start: 1, old_count: 0, new_start: 1, new_count: 2 }]);
    }

    #[test]
    fn single_place_patch_has_three_lines_of_context() {
        let second = ChangeGroup { old_start: 7, old_count: 1, new_start: 7, new_count: 2 };
        let patch = single_place_patch(TEXT, "a.txt", second, "revision 1", "working copy").unwrap();
        assert!(patch.contains("@@ -4,6 +4,7 @@\n l4\n l5\n l6\n-l7\n+L7\n+L7b\n l8\n l9\n"), "{patch}");
        let first = ChangeGroup { old_start: 2, old_count: 1, new_start: 2, new_count: 1 };
        let patch = single_place_patch(TEXT, "a.txt", first, "revision 1", "working copy").unwrap();
        assert!(patch.contains("@@ -1,5 +1,5 @@\n l1\n-l2\n+L2\n l3\n l4\n l5\n"), "{patch}");
        let none = ChangeGroup { old_start: 99, old_count: 1, new_start: 99, new_count: 1 };
        assert!(single_place_patch(TEXT, "a.txt", none, "r", "w").is_none());
    }

    #[test]
    fn carriage_returns_and_no_newline_markers_are_kept() {
        let text = "Index: a\n===\n--- a\t(revision 1)\n+++ a\t(working copy)\n@@ -1,2 +1,2 @@\n x\r\n-y\r\n\\ No newline at end of file\n+z\r\n\\ No newline at end of file\n";
        let hunks = raw_hunks(text);
        assert_eq!(hunks[0].lines.len(), 3);
        assert_eq!(hunks[0].lines[0].text, "x\r");
        assert!(hunks[0].lines[1].no_eol && hunks[0].lines[2].no_eol);
        let group = raw_groups(&hunks)[0].0;
        let patch = single_place_patch(text, "a", group, "r", "w").unwrap();
        assert!(patch.ends_with(" x\r\n-y\r\n\\ No newline at end of file\n+z\r\n\\ No newline at end of file\n"), "{patch:?}");
    }

    #[test]
    fn fingerprint_changes_with_content_and_size() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("f.txt");
        std::fs::write(&f, "one\n").unwrap();
        let a = fingerprint_of(&f).unwrap();
        assert_eq!(fingerprint_of(&f).unwrap(), a);
        std::fs::write(&f, "one!\n").unwrap();
        assert_ne!(fingerprint_of(&f).unwrap(), a);
        assert!(fingerprint_of(&dir.path().join("none")).is_none());
        assert!(fingerprint_of(dir.path()).is_none());
    }
}
