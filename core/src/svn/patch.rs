// Patches: write local changes / a commit / a comparison as a patch, and check a patch with
// `svn patch --dry-run`. OpenSvn original code. Applying and undoing live in `snapshot::patch_ops`
// because they save a snapshot first.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::diff::parse_diff_output;
use super::executor::{execute_svn, SvnError};
use super::net::NetSession;
use super::operations::{self as ops, check_targets, file_looks_binary, normalize_diff_target};
use super::precommit::{self, PrecommitFinding};
use super::rev_ops::{compare_base, Side};
use super::types::SvnStatus;

const BINARY_MARKER: &str = "Cannot display: file marked as a binary type.";
/// The most strip levels tried to match a patch's paths to the working copy.
pub const MAX_STRIP: u32 = 2;

fn norm(path: &str) -> String {
    path.trim_start_matches("./").replace('\\', "/").trim_end_matches('/').to_string()
}

// ---- reading a patch -------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    Modify,
    Add,
    Delete,
}

impl TargetKind {
    fn flipped(self) -> Self {
        match self {
            TargetKind::Add => TargetKind::Delete,
            TargetKind::Delete => TargetKind::Add,
            TargetKind::Modify => TargetKind::Modify,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PatchHunk {
    /// `@@ -1,5 +1,5 @@`.
    pub header: String,
    pub old_start: u32,
    /// The hunk's lines as written (with their `+` / `-` / space).
    pub lines: Vec<String>,
}

/// One file section of a patch.
#[derive(Debug, Clone)]
pub struct PatchTarget {
    /// As the patch writes it (git `a/` `b/` prefixes removed).
    pub path: String,
    pub kind: TargetKind,
    pub hunks: Vec<PatchHunk>,
    pub added_lines: u32,
    pub removed_lines: u32,
}

#[derive(Default)]
struct Section {
    index: Option<String>,
    git_old: Option<String>,
    git_new: Option<String>,
    minus: Option<String>,
    plus: Option<String>,
    minus_nonexistent: bool,
    plus_nonexistent: bool,
    new_file: bool,
    deleted_file: bool,
    hunks: Vec<PatchHunk>,
    added: u32,
    removed: u32,
}

fn label_path(rest: &str) -> (String, bool) {
    let (path, label) = match rest.split_once('\t') {
        Some((p, l)) => (p, l),
        None => (rest, ""),
    };
    let none = path == "/dev/null" || label.contains("nonexistent");
    (path.trim().to_string(), none)
}

fn strip_git_prefix(path: &str) -> String {
    path.strip_prefix("a/").or_else(|| path.strip_prefix("b/")).unwrap_or(path).to_string()
}

impl Section {
    fn is_empty(&self) -> bool {
        self.index.is_none() && self.git_new.is_none() && self.minus.is_none() && self.plus.is_none() && self.hunks.is_empty()
    }

    fn finish(self) -> Option<PatchTarget> {
        let path = if let Some(new) = self.git_new.as_ref() {
            if self.deleted_file { self.git_old.clone().unwrap_or_else(|| new.clone()) } else { new.clone() }
        } else if let Some(p) = self.plus.as_ref().filter(|_| !self.plus_nonexistent) {
            p.clone()
        } else if let Some(p) = self.minus.as_ref() {
            p.clone()
        } else if let Some(p) = self.plus.as_ref() {
            p.clone()
        } else {
            self.index.clone()?
        };
        let empty_old = self.hunks.first().is_some_and(|h| h.header.starts_with("@@ -0,0 "));
        let kind = if self.new_file || self.minus_nonexistent || empty_old {
            TargetKind::Add
        } else if self.deleted_file || self.plus_nonexistent {
            TargetKind::Delete
        } else {
            TargetKind::Modify
        };
        Some(PatchTarget {
            path: norm(&path),
            kind,
            hunks: self.hunks,
            added_lines: self.added,
            removed_lines: self.removed,
        })
    }
}

/// The file sections of a patch (svn or git format, with or without `Index:` lines).
pub fn parse_patch(text: &str) -> Vec<PatchTarget> {
    let mut targets: Vec<PatchTarget> = Vec::new();
    let mut cur = Section::default();
    let (mut old_left, mut new_left) = (0u32, 0u32);
    let flush = |cur: &mut Section, targets: &mut Vec<PatchTarget>| {
        let done = std::mem::take(cur);
        if !done.is_empty() {
            targets.extend(done.finish());
        }
    };
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if old_left > 0 || new_left > 0 {
            let Some(hunk) = cur.hunks.last_mut() else { old_left = 0; new_left = 0; continue };
            match line.chars().next() {
                Some('-') => {
                    old_left = old_left.saturating_sub(1);
                    cur.removed += 1;
                }
                Some('+') => {
                    new_left = new_left.saturating_sub(1);
                    cur.added += 1;
                }
                Some('\\') => {
                    continue;
                }
                _ => {
                    old_left = old_left.saturating_sub(1);
                    new_left = new_left.saturating_sub(1);
                }
            }
            hunk.lines.push(line.to_string());
            continue;
        }
        if line.starts_with('\\') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("Index: ") {
            flush(&mut cur, &mut targets);
            cur.index = Some(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("diff --git ") {
            if cur.git_new.is_some() || !cur.hunks.is_empty() || cur.minus.is_some() {
                flush(&mut cur, &mut targets);
            }
            if let Some((old, new)) = rest.split_once(" b/") {
                cur.git_old = Some(strip_git_prefix(old));
                cur.git_new = Some(new.to_string());
            } else {
                let mut parts = rest.split(' ');
                cur.git_old = parts.next().map(strip_git_prefix);
                cur.git_new = parts.next().map(strip_git_prefix);
            }
        } else if line.starts_with("new file mode") {
            cur.new_file = true;
        } else if line.starts_with("deleted file mode") {
            cur.deleted_file = true;
        } else if let Some(rest) = line.strip_prefix("--- ") {
            if cur.minus.is_some() || !cur.hunks.is_empty() {
                flush(&mut cur, &mut targets);
            }
            let (path, none) = label_path(rest);
            cur.minus = Some(if cur.git_new.is_some() { strip_git_prefix(&path) } else { path });
            cur.minus_nonexistent = none;
        } else if let Some(rest) = line.strip_prefix("+++ ") {
            let (path, none) = label_path(rest);
            cur.plus = Some(if cur.git_new.is_some() { strip_git_prefix(&path) } else { path });
            cur.plus_nonexistent = none;
        } else if line.starts_with("@@ ") {
            if let Some((os, ol, _, nl)) = super::diffplus::hunk_numbers(line) {
                cur.hunks.push(PatchHunk { header: header_of(line), old_start: os, lines: Vec::new() });
                old_left = ol;
                new_left = nl;
            }
        }
    }
    flush(&mut cur, &mut targets);
    targets
}

/// `@@ -1,5 +1,5 @@` without what follows it.
fn header_of(line: &str) -> String {
    match line.strip_prefix("@@ ").and_then(|r| r.find(" @@")) {
        Some(end) => line[..3 + end + 3].to_string(),
        None => line.to_string(),
    }
}

/// `path` without its first `strip` components; None when nothing is left.
pub fn strip_components(path: &str, strip: u32) -> Option<String> {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
    if parts.len() <= strip as usize {
        return None;
    }
    Some(parts[strip as usize..].join("/"))
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct StripCandidate {
    pub strip: u32,
    /// Files the patch changes that exist in the working copy (and files it adds).
    pub found: u32,
    /// Files the patch changes that the working copy does not have.
    pub missing: u32,
}

fn target_found(wc: &Path, target: &PatchTarget, strip: u32, reverse: bool) -> bool {
    let Some(path) = strip_components(&target.path, strip) else { return false };
    let kind = if reverse { target.kind.flipped() } else { target.kind };
    kind == TargetKind::Add || wc.join(path).exists()
}

/// How many of the patch's files line up with the working copy at each strip level (0 to 2).
pub fn strip_candidates(wc: &str, targets: &[PatchTarget], reverse: bool) -> Vec<StripCandidate> {
    (0..=MAX_STRIP)
        .map(|strip| {
            let found = targets.iter().filter(|t| target_found(Path::new(wc), t, strip, reverse)).count() as u32;
            StripCandidate { strip, found, missing: targets.len() as u32 - found }
        })
        .collect()
}

/// The level to use when the caller did not choose: 0 unless nothing fits there and a higher level
/// fits every file.
pub fn auto_strip(candidates: &[StripCandidate]) -> u32 {
    if candidates.first().is_some_and(|c| c.found > 0 || c.missing == 0) {
        return 0;
    }
    candidates.iter().find(|c| c.strip > 0 && c.missing == 0).map(|c| c.strip).unwrap_or(0)
}

// ---- reading `svn patch --dry-run` --------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HunkNote {
    pub header: String,
    /// Lines the hunk moved (`applied hunk ... with offset N`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<i64>,
    /// Context lines svn had to ignore (`with fuzz N`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fuzz: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct DryEntry {
    pub code: char,
    pub path: String,
    pub applied: Vec<HunkNote>,
    pub rejected: Vec<String>,
    pub already: Vec<String>,
}

fn number_after(text: &str, word: &str) -> Option<i64> {
    let at = text.find(word)? + word.len();
    let rest = text[at..].trim_start();
    let digits: String = rest.chars().enumerate().take_while(|(i, c)| c.is_ascii_digit() || (*i == 0 && *c == '-')).map(|(_, c)| c).collect();
    digits.parse().ok()
}

fn hunk_header_in(text: &str) -> String {
    for (open, close) in [("@@ ", " @@"), ("## ", " ##")] {
        if let Some(start) = text.find(open) {
            if let Some(end) = text[start + 3..].find(close) {
                return text[start..start + 3 + end + 3].to_string();
            }
        }
    }
    text.trim().to_string()
}

/// The entries of `svn patch` output and the lines that are neither (notes, summary).
pub fn parse_dry_run(output: &str) -> (Vec<DryEntry>, Vec<String>) {
    let mut entries: Vec<DryEntry> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    for line in output.lines() {
        if let Some(detail) = line.strip_prefix('>') {
            let detail = detail.trim();
            let Some(entry) = entries.last_mut() else { continue };
            if detail.starts_with("rejected hunk") {
                entry.rejected.push(hunk_header_in(detail));
            } else if detail.contains("already applied") {
                entry.already.push(hunk_header_in(detail));
            } else if detail.starts_with("applied hunk") {
                entry.applied.push(HunkNote {
                    header: hunk_header_in(detail),
                    offset: number_after(detail, "offset"),
                    fuzz: number_after(detail, "fuzz").and_then(|f| u32::try_from(f).ok()),
                });
            }
            continue;
        }
        let code = line.chars().next();
        let status_like = matches!(code, Some('U' | 'A' | 'D' | 'C' | 'G' | 'E' | 'M' | 'R'))
            && line.len() > 10
            && line.is_char_boundary(10)
            && line[1..10].chars().all(|c| c == ' ' || matches!(c, 'U' | 'C' | 'G' | 'M' | 'E' | 'B'))
            && line[1..10].ends_with(' ');
        if status_like {
            entries.push(DryEntry { code: code.unwrap_or(' '), path: norm(line[10..].trim()), ..DryEntry::default() });
        } else if !line.trim().is_empty() {
            notes.push(line.trim().to_string());
        }
    }
    (entries, notes)
}

// ---- the preview ------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RejectedHunk {
    pub header: String,
    /// The old line the hunk starts at.
    pub old_start: u32,
    /// The hunk as the patch wrote it (at most 60 lines).
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PatchFilePreview {
    /// Relative to the working copy, after stripping.
    pub path: String,
    /// As the patch wrote it.
    pub patch_path: String,
    /// What the patch does to the file (reversed when `reverse`): `modify`, `add` or `delete`.
    pub kind: TargetKind,
    /// `update`, `add`, `delete`, `conflict` (a hunk does not fit), `merged` (already in), `missing`
    /// (the working copy has no such file) or `other`.
    pub action: String,
    /// Hunks in the patch for this file.
    pub hunks: u32,
    pub rejected: u32,
    pub already_applied: u32,
    pub offsets: Vec<HunkNote>,
    pub fuzzy: Vec<HunkNote>,
    pub rejected_hunks: Vec<RejectedHunk>,
    pub added_lines: u32,
    pub removed_lines: u32,
    /// The file has local changes the patch would go on top of.
    pub local_changes: bool,
    pub missing: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PatchPreview {
    /// False when the file has no patch content at all.
    pub is_patch: bool,
    pub reverse: bool,
    /// The strip level the check used.
    pub strip: u32,
    /// The level was chosen by looking at the paths (the caller gave none and 0 did not fit).
    pub auto_strip: bool,
    pub strips: Vec<StripCandidate>,
    pub files: Vec<PatchFilePreview>,
    /// Files svn can change (found, not all hunks rejected).
    pub applicable: u32,
    pub missing: u32,
    pub rejected_hunks: u32,
    pub local_change_files: u32,
    /// Directories `svn patch` would create.
    pub added_dirs: Vec<String>,
    /// svn's own lines that are not file results.
    pub notes: Vec<String>,
    /// svn's output as it came.
    pub raw: String,
    /// What was run, for showing.
    pub command: String,
}

fn local_change(entries: &[SvnStatus], path: &str) -> bool {
    entries.iter().find(|e| norm(&e.path) == path).is_some_and(|e| {
        matches!(e.status_code.as_str(), "modified" | "added" | "deleted" | "replaced" | "conflicted")
            || matches!(e.prop_status.as_str(), "modified" | "conflicted")
    })
}

fn read_patch(patch_file: &str) -> Result<String, SvnError> {
    let data = std::fs::read(patch_file).map_err(|e| SvnError::Refused(tr!("无法读取补丁文件：{e}", e)))?;
    Ok(String::from_utf8_lossy(&data).into_owned())
}

pub fn patch_command(strip: u32, reverse: bool, dry_run: bool, patch_file: &str) -> Vec<String> {
    let mut args: Vec<String> = vec!["patch".into()];
    if dry_run {
        args.push("--dry-run".into());
    }
    if strip > 0 {
        args.push("--strip".into());
        args.push(strip.to_string());
    }
    if reverse {
        args.push("--reverse-diff".into());
    }
    args.push(patch_file.to_string());
    args
}

/// `svn patch --dry-run`: what applying the patch would do. `strip` None: try 0, then 1 and 2.
pub async fn preview(wc: &str, patch_file: &str, strip: Option<u32>, reverse: bool) -> Result<PatchPreview, SvnError> {
    let text = read_patch(patch_file)?;
    let targets = parse_patch(&text);
    let strips = strip_candidates(wc, &targets, reverse);
    let used = strip.map(|s| s.min(MAX_STRIP)).unwrap_or_else(|| auto_strip(&strips));
    let args = patch_command(used, reverse, true, patch_file);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let raw = execute_svn(&refs, Some(wc)).await?;
    let (entries, notes) = parse_dry_run(&raw);
    let status = ops::status(wc).await?;
    let command = format!("svn {}", args.join(" "));
    Ok(build_preview(wc, &targets, &entries, notes, raw, &status, used, strip.is_none() && used > 0, strips, reverse, command))
}

#[allow(clippy::too_many_arguments)]
fn build_preview(
    wc: &str,
    targets: &[PatchTarget],
    entries: &[DryEntry],
    notes: Vec<String>,
    raw: String,
    status: &[SvnStatus],
    strip: u32,
    auto: bool,
    strips: Vec<StripCandidate>,
    reverse: bool,
    command: String,
) -> PatchPreview {
    let mut files = Vec::new();
    let mut known: BTreeSet<String> = BTreeSet::new();
    for target in targets {
        let Some(path) = strip_components(&target.path, strip) else {
            files.push(missing_file(target, &target.path, reverse));
            continue;
        };
        known.insert(path.clone());
        let kind = if reverse { target.kind.flipped() } else { target.kind };
        let missing = kind != TargetKind::Add && !Path::new(wc).join(&path).exists();
        let entry = entries.iter().find(|e| e.path == path);
        let hunks = target.hunks.len() as u32;
        let (action, rejected, already) = match entry {
            _ if missing => ("missing".to_string(), 0, 0),
            Some(e) => {
                let action = match e.code {
                    'U' | 'M' => "update",
                    'A' => "add",
                    'D' => "delete",
                    'C' => "conflict",
                    'G' => "merged",
                    _ => "other",
                };
                (action.to_string(), e.rejected.len() as u32, e.already.len() as u32)
            }
            None => ("other".to_string(), 0, 0),
        };
        let rejected_hunks = entry
            .map(|e| {
                e.rejected
                    .iter()
                    .filter_map(|header| {
                        target.hunks.iter().find(|h| h.header == *header).map(|h| RejectedHunk {
                            header: h.header.clone(),
                            old_start: h.old_start,
                            lines: h.lines.iter().take(60).cloned().collect(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let (offsets, fuzzy) = match entry {
            Some(e) if !missing => (
                e.applied.iter().filter(|n| n.offset.is_some_and(|o| o != 0)).cloned().collect(),
                e.applied.iter().filter(|n| n.fuzz.is_some_and(|f| f > 0)).cloned().collect(),
            ),
            _ => (Vec::new(), Vec::new()),
        };
        files.push(PatchFilePreview {
            local_changes: local_change(status, &path),
            path,
            patch_path: target.path.clone(),
            kind,
            action,
            hunks,
            rejected,
            already_applied: already,
            offsets,
            fuzzy,
            rejected_hunks,
            added_lines: target.added_lines,
            removed_lines: target.removed_lines,
            missing,
        });
    }
    let applicable = files.iter().filter(|f| !f.missing && (f.hunks == 0 || f.rejected < f.hunks)).count() as u32;
    let missing = files.iter().filter(|f| f.missing).count() as u32;
    let added_dirs = entries
        .iter()
        .filter(|e| e.code == 'A' && !known.contains(&e.path))
        .map(|e| e.path.clone())
        .collect();
    PatchPreview {
        is_patch: !targets.is_empty() || !raw.trim().is_empty(),
        reverse,
        strip,
        auto_strip: auto,
        strips,
        rejected_hunks: files.iter().map(|f| f.rejected).sum(),
        local_change_files: files.iter().filter(|f| f.local_changes).count() as u32,
        files,
        applicable,
        missing,
        added_dirs,
        notes,
        raw,
        command,
    }
}

fn missing_file(target: &PatchTarget, path: &str, reverse: bool) -> PatchFilePreview {
    PatchFilePreview {
        path: path.to_string(),
        patch_path: target.path.clone(),
        kind: if reverse { target.kind.flipped() } else { target.kind },
        action: "missing".into(),
        hunks: target.hunks.len() as u32,
        rejected: 0,
        already_applied: 0,
        offsets: Vec::new(),
        fuzzy: Vec::new(),
        rejected_hunks: Vec::new(),
        added_lines: target.added_lines,
        removed_lines: target.removed_lines,
        local_changes: false,
        missing: true,
    }
}

/// Same as `preview`, but returns the parsed pieces `apply` needs.
pub struct Checked {
    pub preview: PatchPreview,
    pub strip: u32,
    pub targets: Vec<PatchTarget>,
}

pub async fn check(wc: &str, patch_file: &str, strip: Option<u32>, reverse: bool) -> Result<Checked, SvnError> {
    let preview = preview(wc, patch_file, strip, reverse).await?;
    let targets = parse_patch(&read_patch(patch_file)?);
    Ok(Checked { strip: preview.strip, preview, targets })
}

// ---- writing a patch ---------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct PatchCompare {
    pub rev_a: u64,
    pub rev_b: Side,
    pub target: Option<String>,
}

/// What to write: the local changes (`targets`, all when absent), one commit (`revision`, with
/// `targets` to narrow it) or a comparison (`compare`). Exactly one of `revision` and `compare`, or
/// neither for local changes.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PatchSource {
    #[serde(default)]
    pub targets: Option<Vec<String>>,
    #[serde(default)]
    pub revision: Option<u64>,
    #[serde(default)]
    pub compare: Option<PatchCompare>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PatchSkip {
    pub path: String,
    /// `conflict`, `binary`, `unversioned`, `missing` or `unchanged`.
    pub reason: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PatchFileStat {
    pub path: String,
    /// `modified`, `added` or `deleted`.
    pub status: String,
    pub added: u32,
    pub removed: u32,
    /// Properties change too.
    pub props: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PatchCreated {
    pub text: String,
    pub files: Vec<PatchFileStat>,
    pub skipped: Vec<PatchSkip>,
    /// Added lines that look like secrets (the pre-commit rules); the patch is plain text.
    pub secrets: Vec<PrecommitFinding>,
    pub added: u32,
    pub removed: u32,
    pub git: bool,
    /// What was run, for showing.
    pub command: String,
}

fn skip(path: &str, reason: &str, message: &str) -> PatchSkip {
    PatchSkip { path: path.to_string(), reason: reason.to_string(), message: message.to_string() }
}

fn msg_conflict() -> String {
    tr!("有冲突，先解决")
}
fn msg_binary() -> String {
    tr!("二进制文件写不进补丁，要单独发")
}
fn msg_unversioned() -> String {
    tr!("还没加入版本控制")
}
fn msg_missing() -> String {
    tr!("磁盘上没有")
}
fn msg_unchanged() -> String {
    tr!("没有改动")
}

/// The `Index:` sections of diff text as (path, text).
fn sections(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.split_inclusive('\n') {
        if let Some(path) = line.strip_prefix("Index: ") {
            out.push((path.trim_end().to_string(), String::new()));
        }
        if let Some(last) = out.last_mut() {
            last.1.push_str(line);
        }
    }
    out
}

fn is_conflicted(e: &SvnStatus) -> bool {
    e.status_code == "conflicted" || e.conflict_kind.is_some()
}

/// Which workspace items go into the patch and which cannot.
fn plan_local(wc: &str, status: &[SvnStatus], targets: Option<&[String]>) -> (Vec<(String, bool)>, Vec<PatchSkip>) {
    let mut include: Vec<(String, bool)> = Vec::new();
    let mut skipped: Vec<PatchSkip> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let consider = |entry: &SvnStatus, explicit: bool, seen: &mut BTreeSet<String>, include: &mut Vec<(String, bool)>, skipped: &mut Vec<PatchSkip>| {
        let path = norm(&entry.path);
        if !seen.insert(path.clone()) {
            return;
        }
        let full = Path::new(wc).join(&path);
        let is_dir = full.is_dir();
        match entry.status_code.as_str() {
            _ if is_conflicted(entry) => skipped.push(skip(&path, "conflict", &msg_conflict())),
            "unversioned" | "ignored" => {
                if explicit {
                    skipped.push(skip(&path, "unversioned", &msg_unversioned()));
                }
            }
            "missing" => skipped.push(skip(&path, "missing", &msg_missing())),
            "external" | "obstructed" | "incomplete" => {}
            _ if is_dir => {
                if matches!(entry.prop_status.as_str(), "modified") {
                    include.push((path, true));
                }
            }
            "normal" | "none" if !matches!(entry.prop_status.as_str(), "modified") => {
                if explicit {
                    skipped.push(skip(&path, "unchanged", &msg_unchanged()));
                }
            }
            "deleted" => include.push((path, false)),
            _ if file_looks_binary(&full) => skipped.push(skip(&path, "binary", &msg_binary())),
            _ => include.push((path, false)),
        }
    };
    match targets {
        None => {
            for entry in status {
                consider(entry, false, &mut seen, &mut include, &mut skipped);
            }
        }
        Some(targets) => {
            for target in targets {
                let t = norm(target);
                let own = status.iter().find(|e| norm(&e.path) == t);
                let full = Path::new(wc).join(&t);
                if full.is_dir() {
                    if let Some(entry) = own {
                        consider(entry, true, &mut seen, &mut include, &mut skipped);
                    }
                    for entry in status.iter().filter(|e| norm(&e.path).starts_with(&format!("{t}/"))) {
                        consider(entry, false, &mut seen, &mut include, &mut skipped);
                    }
                } else if let Some(entry) = own {
                    consider(entry, true, &mut seen, &mut include, &mut skipped);
                } else if seen.insert(t.clone()) {
                    if full.exists() {
                        skipped.push(skip(&t, "unchanged", &msg_unchanged()));
                    } else {
                        skipped.push(skip(&t, "missing", &msg_missing()));
                    }
                }
            }
        }
    }
    (include, skipped)
}

fn status_of_section(section: &str) -> &'static str {
    let first_hunk = section.lines().find(|l| l.starts_with("@@ "));
    if section.contains("new file mode") || section.contains("(nonexistent)\n+++") || first_hunk.is_some_and(|h| h.starts_with("@@ -0,0 ")) {
        "added"
    } else if section.contains("deleted file mode") || section.lines().any(|l| l.starts_with("+++ ") && l.contains("(nonexistent)")) {
        "deleted"
    } else {
        "modified"
    }
}

/// Write a patch. `credentials` / `net` are only used for a commit or a comparison (they read the server).
pub async fn create(wc: &str, source: &PatchSource, git: bool, net: &NetSession) -> Result<PatchCreated, SvnError> {
    if source.revision.is_some() && source.compare.is_some() {
        return Err(SvnError::InvalidArguments(tr!("补丁的来源只能是一次提交或一次比较")));
    }
    if let Some(targets) = &source.targets {
        check_targets(targets)?;
    }
    let status = ops::status(wc).await?;
    let mut skipped: Vec<PatchSkip> = Vec::new();
    let mut text = String::new();
    let mut shown: Vec<String> = Vec::new();
    let git_flag: &[&str] = if git { &["--git"] } else { &[] };
    let local = source.revision.is_none() && source.compare.is_none();
    if local {
        let (include, skips) = plan_local(wc, &status, source.targets.as_deref());
        skipped = skips;
        let (dirs, files): (Vec<_>, Vec<_>) = include.into_iter().partition(|(_, dir)| *dir);
        for group in files.chunks(100) {
            let targets: Vec<String> = group.iter().map(|(p, _)| normalize_diff_target(p)).collect();
            let mut args: Vec<&str> = vec!["diff", "--internal-diff"];
            args.extend(git_flag);
            args.push("--");
            args.extend(targets.iter().map(String::as_str));
            text.push_str(&execute_svn(&args, Some(wc)).await?);
        }
        for (dir, _) in &dirs {
            let target = normalize_diff_target(dir);
            let mut args: Vec<&str> = vec!["diff", "--internal-diff", "--depth", "empty"];
            args.extend(git_flag);
            args.extend(["--", target.as_str()]);
            text.push_str(&execute_svn(&args, Some(wc)).await?);
        }
        shown.push(format!(
            "svn diff{} {}",
            if git { " --git" } else { "" },
            match &source.targets {
                Some(t) => t.join(" "),
                None => tr!("（全部本地改动）"),
            }
        ));
    } else {
        let info = ops::info(wc).await?;
        let (_, base) = compare_base(&info, "");
        let (rev_a, rev_b, extra) = match (&source.revision, &source.compare) {
            (Some(n), _) => (n.saturating_sub(1), Side::Revision(*n), None),
            (_, Some(c)) => (c.rev_a, c.rev_b, c.target.clone()),
            _ => unreachable!("local patches return above"),
        };
        let mut paths: Vec<String> = source.targets.clone().unwrap_or_default();
        if let Some(t) = extra.map(|t| norm(&t)).filter(|t| !t.is_empty() && t != ".") {
            check_targets(std::slice::from_ref(&t))?;
            if !paths.contains(&t) {
                paths.push(t);
            }
        }
        let a = rev_a.to_string();
        let paths: Vec<String> = paths.iter().map(|p| normalize_diff_target(p)).collect();
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        let output = match rev_b {
            Side::Revision(b) => {
                let old = format!("{base}@{rev_a}");
                let new = format!("{base}@{b}");
                let mut front = vec!["diff", "--internal-diff", "--old", old.as_str(), "--new", new.as_str()];
                front.extend(git_flag);
                let args = net.build(&front, &refs);
                shown.push(format!("svn diff{} --old {old} --new {new}", if git { " --git" } else { "" }));
                net.run(&args, Some(wc)).await?
            }
            Side::Working => {
                let mut front = vec!["diff", "--internal-diff", "-r", a.as_str()];
                front.extend(git_flag);
                let args = net.build(&front, &refs);
                shown.push(format!("svn diff{} -r {a}", if git { " --git" } else { "" }));
                for entry in status.iter().filter(|e| is_conflicted(e)) {
                    skipped.push(skip(&norm(&entry.path), "conflict", &msg_conflict()));
                }
                net.run(&args, Some(wc)).await?
            }
        };
        text = output;
    }
    // Files svn would not write as text, and (comparing with the working copy) conflicted ones.
    let conflicted: BTreeSet<String> = status.iter().filter(|e| is_conflicted(e)).map(|e| norm(&e.path)).collect();
    let mut kept = String::new();
    for (path, section) in sections(&text) {
        let key = norm(&path);
        if section.contains(BINARY_MARKER) || section.contains("GIT binary patch") {
            skipped.push(skip(&key, "binary", &msg_binary()));
        } else if !local && conflicted.contains(&key) {
            // Already listed above.
        } else {
            kept.push_str(&section);
            if !section.ends_with('\n') {
                kept.push('\n');
            }
        }
    }
    let parsed = parse_diff_output(&kept);
    let by_section: BTreeMap<String, String> = sections(&kept).into_iter().collect();
    let mut files = Vec::new();
    let mut secrets = Vec::new();
    for file in &parsed {
        let section = by_section.get(&file.path).map(String::as_str).unwrap_or("");
        files.push(PatchFileStat {
            path: file.path.clone(),
            status: status_of_section(section).to_string(),
            added: file.added,
            removed: file.removed,
            props: !file.props.is_empty(),
        });
        secrets.extend(precommit::content_findings(&norm(&file.path), file).into_iter().filter(|f| f.kind == "secret"));
    }
    let (added, removed) = (files.iter().map(|f| f.added).sum(), files.iter().map(|f| f.removed).sum());
    Ok(PatchCreated { text: kept, files, skipped, secrets, added, removed, git, command: shown.join("; ") })
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    const GIT: &str = "Index: a.txt\n===================================================================\ndiff --git a/a.txt b/a.txt\n--- a/a.txt\t(revision 1)\n+++ b/a.txt\t(working copy)\n@@ -1,3 +1,3 @@\n l1\n-l2\n+L2\n l3\nIndex: new.txt\n===================================================================\ndiff --git a/new.txt b/new.txt\nnew file mode 100644\n--- a/new.txt\t(nonexistent)\n+++ b/new.txt\t(working copy)\n@@ -0,0 +1,2 @@\n+n1\n+n2\n";

    #[test]
    fn git_patch_sections() {
        let targets = parse_patch(GIT);
        assert_eq!(targets.len(), 2);
        assert_eq!((targets[0].path.as_str(), targets[0].kind, targets[0].hunks.len()), ("a.txt", TargetKind::Modify, 1));
        assert_eq!((targets[0].added_lines, targets[0].removed_lines), (1, 1));
        assert_eq!((targets[1].path.as_str(), targets[1].kind, targets[1].added_lines), ("new.txt", TargetKind::Add, 2));
    }

    #[test]
    fn plain_unified_patches_without_index_lines() {
        let text = "--- old/a.txt\t2024\n+++ new/a.txt\t2024\n@@ -1 +1 @@\n-x\n+y\n--- old/b.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-z\n";
        let targets = parse_patch(text);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].path, "new/a.txt");
        assert_eq!((targets[1].path.as_str(), targets[1].kind), ("old/b.txt", TargetKind::Delete));
    }

    #[test]
    fn a_dash_line_inside_a_hunk_is_content() {
        let text = "Index: a\n===\n--- a\t(revision 1)\n+++ a\t(working copy)\n@@ -1,2 +1,2 @@\n--- not a header\n+++ nor this\n x\n";
        let targets = parse_patch(text);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].hunks[0].lines.len(), 3);
        assert_eq!((targets[0].added_lines, targets[0].removed_lines), (1, 1));
    }

    #[test]
    fn strip_levels() {
        assert_eq!(strip_components("trunk/a/b.txt", 1).as_deref(), Some("a/b.txt"));
        assert_eq!(strip_components("trunk/a/b.txt", 3), None);
        assert_eq!(strip_components("./a.txt", 0).as_deref(), Some("a.txt"));
        let none = |strip| StripCandidate { strip, found: 0, missing: 2 };
        let all = |strip| StripCandidate { strip, found: 2, missing: 0 };
        assert_eq!(auto_strip(&[none(0), none(1), all(2)]), 2);
        assert_eq!(auto_strip(&[none(0), all(1), all(2)]), 1);
        assert_eq!(auto_strip(&[all(0), all(1), none(2)]), 0);
        assert_eq!(auto_strip(&[none(0), none(1), none(2)]), 0);
        // Partly found at 0: keep 0 (a missing file there is reported, not guessed away).
        assert_eq!(auto_strip(&[StripCandidate { strip: 0, found: 1, missing: 1 }, all(1), all(2)]), 0);
    }

    #[test]
    fn dry_run_output() {
        let out = "U         a.txt\n>         applied hunk @@ -1,5 +1,5 @@ with offset 2\n>         applied hunk @@ -8,5 +8,5 @@ with fuzz 1\nC         b.txt\n>         rejected hunk @@ -1,3 +1,3 @@\nG         c.txt\n>         hunk @@ -1,1 +1,2 @@ already applied\nA         d/e.txt\nSummary of conflicts:\n  Text conflicts: 1\n";
        let (entries, notes) = parse_dry_run(out);
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].applied.len(), 2);
        assert_eq!((entries[0].applied[0].offset, entries[0].applied[0].fuzz), (Some(2), None));
        assert_eq!(entries[0].applied[1].fuzz, Some(1));
        assert_eq!(entries[1].rejected, vec!["@@ -1,3 +1,3 @@"]);
        assert_eq!(entries[2].already, vec!["@@ -1,1 +1,2 @@"]);
        assert_eq!((entries[3].code, entries[3].path.as_str()), ('A', "d/e.txt"));
        assert_eq!(notes, vec!["Summary of conflicts:", "Text conflicts: 1"]);
    }

    #[test]
    fn patch_command_line() {
        assert_eq!(patch_command(0, false, true, "/p"), ["patch", "--dry-run", "/p"]);
        assert_eq!(patch_command(2, true, false, "/p"), ["patch", "--strip", "2", "--reverse-diff", "/p"]);
    }
}
