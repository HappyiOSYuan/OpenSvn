// Conflict handling: read what svn left behind (conflict markers, `.prej` files,
// `svn info --xml`), resolve text conflicts block by block, and resolve conflicts
// with `svn resolve`. svn stays the authority: files are only rewritten to carry
// the user's choice, then `svn resolve --accept working` closes the conflict.

use std::io::Write;
use std::path::Path;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use serde::{Deserialize, Serialize};

use super::executor::{execute_svn, SvnError};
use super::operations::{check_targets, normalize_diff_target};

/// Lines of context kept before and after a conflict block.
const CONTEXT_LINES: usize = 3;

// ---- result types ------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ConflictBlock {
    pub index: usize,
    /// Line number (from 1) of the `<<<<<<<` marker in the current file.
    pub start_line: usize,
    /// Line number (from 1) of the `>>>>>>>` marker.
    pub end_line: usize,
    pub mine: Vec<String>,
    /// None when svn wrote no base section (no `|||||||` marker).
    pub base: Option<Vec<String>>,
    pub theirs: Vec<String>,
    /// Up to 3 lines before the block (never reaching into the previous block).
    pub before: Vec<String>,
    /// Up to 3 lines after the block (never reaching into the next block).
    pub after: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PropConflict {
    pub name: String,
    pub mine: Option<String>,
    pub base: Option<String>,
    pub theirs: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TreeConflict {
    /// svn's `reason`: edit, delete, missing, obstruction, add, moved-away ...
    pub reason: String,
    /// svn's `action`: edit, delete, add, replace ...
    pub action: String,
    /// Kind of the item in the working copy: `file` or `dir`.
    pub victim_kind: String,
    /// Kind of the incoming item: `file`, `dir`, or `none` when it is deleted.
    pub incoming_kind: String,
    /// The sentence `svn status` prints under the item, in English; empty when svn gave none.
    pub description: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ConflictDetail {
    /// `text`, `binary`, `property` or `tree` (tree, then text / binary, then property).
    pub kind: String,
    /// Every kind found on the item, primary first.
    pub kinds: Vec<String>,
    /// `update`, `switch` or `merge` (empty when svn did not say).
    pub operation: String,
    pub left_revision: Option<u64>,
    pub right_revision: Option<u64>,
    /// True when `blocks` can be resolved one by one (valid UTF-8 text with intact markers).
    pub editable: bool,
    /// SHA-256 (hex) of the file as read; pass it back to `svn_resolve_blocks`.
    pub fingerprint: String,
    /// `lf` or `crlf`.
    pub line_ending: String,
    pub blocks: Vec<ConflictBlock>,
    pub props: Vec<PropConflict>,
    pub tree: Option<TreeConflict>,
    /// Tree conflict only: local edit, incoming delete. Then "accept the delete" is possible.
    pub can_accept_delete: bool,
    /// The conflicted item is a directory (property conflicts on a directory).
    pub is_dir: bool,
    /// Size in bytes of the local version (`<file>.mine`, or the file itself when svn left a binary in
    /// place); None when it is not there.
    pub mine_size: Option<u64>,
    /// Size in bytes of svn's `<file>.r<new>` (the server's version); None when it is not there.
    pub theirs_size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ResolveChoice {
    pub index: usize,
    /// `mine`, `theirs`, `both` or `manual`.
    pub choice: String,
    /// The replacement text for `manual` (lines separated by `\n`).
    #[serde(default)]
    pub text: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TreeResolveResult {
    /// Whether a copy of the local item was moved to the system trash.
    pub trashed: bool,
}

/// What `svn_resolve` reports: same shape as the tree result.
pub type ResolveResult = TreeResolveResult;

// ---- SHA-256 -----------------------------------------------------------------

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// SHA-256 of `data` as lowercase hex.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&((data.len() as u64).wrapping_mul(8)).to_be_bytes());
    for chunk in message.chunks(64) {
        let mut w = [0u32; 64];
        for (slot, word) in w.iter_mut().zip(chunk.chunks(4)) {
            *slot = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(SHA256_K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, add) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(add);
        }
    }
    h.iter().map(|word| format!("{word:08x}")).collect()
}

// ---- conflict markers --------------------------------------------------------

/// One line of a file: `data[start..content_end]` is the text, `data[content_end..end]`
/// the line ending (empty on a last line without one).
#[derive(Debug, Clone, Copy)]
struct Line {
    start: usize,
    content_end: usize,
    end: usize,
}

fn split_lines_raw(data: &[u8]) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut start = 0;
    while start < data.len() {
        let (end, mut content_end) = match data[start..].iter().position(|&b| b == b'\n') {
            Some(p) => (start + p + 1, start + p),
            None => (data.len(), data.len()),
        };
        if content_end > start && end > content_end && data[content_end - 1] == b'\r' {
            content_end -= 1;
        }
        lines.push(Line { start, content_end, end });
        start = end;
    }
    lines
}

/// The marker run of `ch` at the start of `content`: 7 characters, then a space
/// or the end of the line (`=======` has no label, so only the end).
fn marker_at(content: &[u8], i: usize, ch: u8) -> bool {
    content.len() >= i + 7
        && content[i..i + 7].iter().all(|&b| b == ch)
        && (i == 0 || content[i - 1] != ch)
        && match content.get(i + 7) {
            None => true,
            Some(&next) => ch != b'=' && next == b' ',
        }
}

/// Where a marker of `ch` starts in `content`. svn appends the marker straight
/// after the last line of a section that has no line ending (`MINE||||||| .r1`),
/// so a marker may follow text. Returns the length of that text.
fn marker_prefix(content: &[u8], ch: u8, may_follow_text: bool) -> Option<usize> {
    if marker_at(content, 0, ch) {
        return Some(0);
    }
    if may_follow_text {
        return (1..=content.len().saturating_sub(7)).find(|&i| marker_at(content, i, ch));
    }
    None
}

/// The lines of one section of a conflict block, each with its line ending.
#[derive(Debug, Clone, Default)]
struct Section {
    lines: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Section {
    fn bytes(&self) -> Vec<u8> {
        self.lines.iter().flat_map(|(c, e)| c.iter().chain(e.iter()).copied()).collect()
    }

    /// True when the last line has no line ending (the file ends there).
    fn no_eol(&self) -> bool {
        self.lines.last().is_some_and(|(_, eol)| eol.is_empty())
    }

    fn texts(&self) -> Vec<String> {
        self.lines.iter().map(|(c, _)| String::from_utf8_lossy(c).into_owned()).collect()
    }

    fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

#[derive(Debug, Clone)]
struct RawBlock {
    /// Indexes into the line list of the `<<<<<<<` and the `>>>>>>>` line.
    first: usize,
    last: usize,
    byte_start: usize,
    byte_end: usize,
    mine: Section,
    base: Option<Section>,
    theirs: Section,
}

enum Part {
    Mine,
    Base,
    Theirs,
}

/// Find the conflict blocks of `data`. None when the markers are broken
/// (unterminated or nested block).
fn parse_blocks(data: &[u8], lines: &[Line]) -> Option<Vec<RawBlock>> {
    let mut blocks = Vec::new();
    let mut current: Option<(RawBlock, Part)> = None;
    for (i, line) in lines.iter().enumerate() {
        let content = &data[line.start..line.content_end];
        let eol = data[line.content_end..line.end].to_vec();
        let Some((block, part)) = current.as_mut() else {
            if marker_at(content, 0, b'<') {
                let block = RawBlock {
                    first: i,
                    last: i,
                    byte_start: line.start,
                    byte_end: line.end,
                    mine: Section::default(),
                    base: None,
                    theirs: Section::default(),
                };
                current = Some((block, Part::Mine));
            }
            continue;
        };
        if marker_at(content, 0, b'<') {
            return None;
        }
        // Text that sat in front of a marker belongs to the section it ends.
        let push_before = |section: &mut Section, upto: usize| {
            if upto > 0 {
                section.lines.push((content[..upto].to_vec(), Vec::new()));
            }
        };
        match part {
            Part::Mine => {
                if let Some(p) = marker_prefix(content, b'|', true) {
                    push_before(&mut block.mine, p);
                    block.base = Some(Section::default());
                    *part = Part::Base;
                } else if let Some(p) = marker_prefix(content, b'=', true) {
                    push_before(&mut block.mine, p);
                    *part = Part::Theirs;
                } else {
                    block.mine.lines.push((content.to_vec(), eol));
                }
            }
            Part::Base => {
                if let Some(p) = marker_prefix(content, b'=', true) {
                    if let Some(base) = block.base.as_mut() {
                        push_before(base, p);
                    }
                    *part = Part::Theirs;
                } else if let Some(base) = block.base.as_mut() {
                    base.lines.push((content.to_vec(), eol));
                }
            }
            Part::Theirs => {
                if let Some(p) = marker_prefix(content, b'>', true) {
                    push_before(&mut block.theirs, p);
                    block.last = i;
                    block.byte_end = line.end;
                    let done = current.take().map(|(b, _)| b)?;
                    blocks.push(done);
                } else {
                    block.theirs.lines.push((content.to_vec(), eol));
                }
            }
        }
    }
    if current.is_some() {
        return None;
    }
    Some(blocks)
}

fn line_ending_of(data: &[u8]) -> &'static str {
    let mut crlf = 0usize;
    let mut lf = 0usize;
    for (i, &b) in data.iter().enumerate() {
        if b == b'\n' {
            if i > 0 && data[i - 1] == b'\r' {
                crlf += 1;
            } else {
                lf += 1;
            }
        }
    }
    if crlf > lf {
        "crlf"
    } else {
        "lf"
    }
}

fn line_text(data: &[u8], line: &Line) -> String {
    String::from_utf8_lossy(&data[line.start..line.content_end]).into_owned()
}

fn to_conflict_blocks(data: &[u8], lines: &[Line], blocks: &[RawBlock]) -> Vec<ConflictBlock> {
    blocks
        .iter()
        .enumerate()
        .map(|(index, block)| {
            let prev_end = if index == 0 { 0 } else { blocks[index - 1].last + 1 };
            let next_start = blocks.get(index + 1).map_or(lines.len(), |b| b.first);
            let before_from = block.first.saturating_sub(CONTEXT_LINES).max(prev_end);
            let after_to = (block.last + 1 + CONTEXT_LINES).min(next_start);
            ConflictBlock {
                index,
                start_line: block.first + 1,
                end_line: block.last + 1,
                mine: block.mine.texts(),
                base: block.base.as_ref().map(Section::texts),
                theirs: block.theirs.texts(),
                before: lines[before_from..block.first].iter().map(|l| line_text(data, l)).collect(),
                after: lines[(block.last + 1).min(after_to)..after_to].iter().map(|l| line_text(data, l)).collect(),
            }
        })
        .collect()
}

// ---- property conflicts (.prej) ------------------------------------------------

fn prop_name_of(line: &str) -> Option<String> {
    if !line.trim_start().starts_with("Trying to ") {
        return None;
    }
    let rest = &line[line.find("property '")? + "property '".len()..];
    Some(rest[..rest.rfind('\'')?].to_string())
}

fn section_value(section: &Section) -> Option<String> {
    (!section.is_empty()).then(|| section.texts().join("\n"))
}

/// Parse a `.prej` file: one segment per property, each with the local value,
/// the value the incoming change started from, and the incoming value.
pub fn parse_prej(text: &str) -> Vec<PropConflict> {
    let data = text.as_bytes();
    let lines = split_lines_raw(data);
    let blocks = parse_blocks(data, &lines).unwrap_or_default();
    let headers: Vec<(usize, String)> = lines
        .iter()
        .enumerate()
        .filter(|(i, _)| !blocks.iter().any(|b| (b.first..=b.last).contains(i)))
        .filter_map(|(i, l)| prop_name_of(&line_text(data, l)).map(|name| (i, name)))
        .collect();
    let value_of = |block: &RawBlock| {
        (
            section_value(&block.mine),
            block.base.as_ref().and_then(section_value),
            section_value(&block.theirs),
        )
    };
    let mut out = Vec::new();
    for (k, (at, name)) in headers.iter().enumerate() {
        let until = headers.get(k + 1).map_or(lines.len(), |h| h.0);
        let (mine, base, theirs) =
            blocks.iter().find(|b| b.first > *at && b.first < until).map(value_of).unwrap_or((None, None, None));
        out.push(PropConflict { name: name.clone(), mine, base, theirs });
    }
    if headers.is_empty() {
        for block in &blocks {
            let (mine, base, theirs) = value_of(block);
            out.push(PropConflict { name: String::new(), mine, base, theirs });
        }
    }
    out
}

// ---- svn info ----------------------------------------------------------------

#[derive(Debug, Default)]
struct TreeAttrs {
    reason: String,
    action: String,
    kind: String,
}

#[derive(Debug, Default)]
struct ConflictInfo {
    operation: String,
    text: bool,
    property: bool,
    tree: Option<TreeAttrs>,
    left_revision: Option<u64>,
    right_revision: Option<u64>,
    right_kind: String,
    prop_file: Option<String>,
}

fn attr(e: &BytesStart, name: &[u8]) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.as_ref() == name)
        .and_then(|a| a.unescape_value().ok().map(|v| v.into_owned()))
}

fn parse_conflict_info(xml: &str) -> Result<ConflictInfo, SvnError> {
    let mut info = ConflictInfo::default();
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut in_prop_file = false;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => match e.name().as_ref() {
                b"conflict" => {
                    if info.operation.is_empty() {
                        info.operation = attr(e, b"operation").unwrap_or_default();
                    }
                    match attr(e, b"type").as_deref() {
                        Some("text") => info.text = true,
                        Some("property") => info.property = true,
                        _ => {}
                    }
                }
                b"tree-conflict" => {
                    if info.operation.is_empty() {
                        info.operation = attr(e, b"operation").unwrap_or_default();
                    }
                    info.tree = Some(TreeAttrs {
                        reason: attr(e, b"reason").unwrap_or_default(),
                        action: attr(e, b"action").unwrap_or_default(),
                        kind: attr(e, b"kind").unwrap_or_default(),
                    });
                }
                b"version" => {
                    let revision = attr(e, b"revision").and_then(|r| r.parse::<u64>().ok());
                    match attr(e, b"side").as_deref() {
                        Some("source-left") if info.left_revision.is_none() => info.left_revision = revision,
                        Some("source-right") => {
                            if info.right_revision.is_none() {
                                info.right_revision = revision;
                            }
                            if info.right_kind.is_empty() {
                                info.right_kind = attr(e, b"kind").unwrap_or_default();
                            }
                        }
                        _ => {}
                    }
                }
                b"prop-file" => in_prop_file = true,
                _ => {}
            },
            Ok(Event::Text(t)) if in_prop_file => {
                if let Ok(text) = t.unescape() {
                    info.prop_file = Some(text.trim().to_string());
                }
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"prop-file" => in_prop_file = false,
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::ParseError(e.to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(info)
}

async fn conflict_info(path: &str, file: &str) -> Result<ConflictInfo, SvnError> {
    let target = normalize_diff_target(file);
    let xml = execute_svn(&["info", "--xml", "--", target.as_str()], Some(path)).await?;
    parse_conflict_info(&xml)
}

/// The sentence `svn status` prints under a tree-conflicted item.
async fn tree_description(path: &str, file: &str) -> String {
    let target = normalize_diff_target(file);
    let Ok(out) = execute_svn(&["status", "--depth", "empty", "--", target.as_str()], Some(path)).await else {
        return String::new();
    };
    out.lines()
        .find_map(|l| l.trim_start().strip_prefix('>').map(|r| r.trim().to_string()))
        .unwrap_or_default()
}

// ---- svn_conflict_detail -----------------------------------------------------

fn no_conflict(file: &str) -> SvnError {
    SvnError::Refused(tr!("{file} 没有冲突", file))
}

pub async fn conflict_detail(path: &str, file: &str) -> Result<ConflictDetail, SvnError> {
    check_targets(&[file.to_string()])?;
    let info = conflict_info(path, file).await?;
    if !info.text && !info.property && info.tree.is_none() {
        return Err(no_conflict(file));
    }
    let mut detail = ConflictDetail {
        kind: String::new(),
        kinds: Vec::new(),
        operation: info.operation.clone(),
        left_revision: info.left_revision,
        right_revision: info.right_revision,
        editable: false,
        fingerprint: String::new(),
        line_ending: "lf".to_string(),
        blocks: Vec::new(),
        props: Vec::new(),
        tree: None,
        can_accept_delete: false,
        is_dir: Path::new(path).join(file).is_dir(),
        mine_size: None,
        theirs_size: None,
    };
    if let Some(tree) = &info.tree {
        detail.kinds.push("tree".into());
        detail.can_accept_delete = tree.reason == "edit" && tree.action == "delete";
        detail.tree = Some(TreeConflict {
            reason: tree.reason.clone(),
            action: tree.action.clone(),
            victim_kind: tree.kind.clone(),
            incoming_kind: info.right_kind.clone(),
            description: tree_description(path, file).await,
        });
    }
    if info.text {
        let data = std::fs::read(Path::new(path).join(file))
            .map_err(|e| SvnError::CommandFailed(tr!("无法读取 {file}：{e}", file, e)))?;
        detail.fingerprint = sha256_hex(&data);
        let full = Path::new(path).join(file);
        let sized = |suffix: String| {
            let name = format!("{}{suffix}", full.to_string_lossy());
            std::fs::metadata(name).ok().map(|m| m.len())
        };
        detail.line_ending = line_ending_of(&data).to_string();
        let lines = split_lines_raw(&data);
        let markers = parse_blocks(&data, &lines);
        let has_marker = lines.iter().any(|l| marker_at(&data[l.start..l.content_end], 0, b'<'));
        let binary = data.contains(&0) || !has_marker;
        // Binary files are left in place as "mine"; only merged text gets a `.mine` copy.
        detail.mine_size = sized(".mine".to_string()).or_else(|| binary.then_some(data.len() as u64));
        detail.theirs_size = info.right_revision.and_then(|r| sized(format!(".r{r}")));
        if binary {
            detail.kinds.push("binary".into());
        } else {
            detail.kinds.push("text".into());
            if let (Some(blocks), true) = (markers, std::str::from_utf8(&data).is_ok()) {
                detail.editable = !blocks.is_empty();
                detail.blocks = to_conflict_blocks(&data, &lines, &blocks);
            }
        }
    }
    if info.property {
        detail.kinds.push("property".into());
        // svn names the wrong file in `<prop-file>` when the same file also has a text
        // conflict (it says `f.txt.r2`), so the conventional name comes first.
        let candidates = [Some(default_prej(path, file)), info.prop_file.clone()];
        let bytes = candidates.into_iter().flatten().find_map(|p| std::fs::read(p).ok());
        if let Some(bytes) = bytes {
            detail.props = parse_prej(&String::from_utf8_lossy(&bytes));
        }
    }
    detail.kind = detail.kinds[0].clone();
    Ok(detail)
}

/// Where svn keeps the property conflict of `file`: `<file>.prej`, or
/// `dir_conflicts.prej` inside a directory.
fn default_prej(path: &str, file: &str) -> String {
    let full = Path::new(path).join(file);
    if full.is_dir() {
        full.join("dir_conflicts.prej").to_string_lossy().into_owned()
    } else {
        format!("{}.prej", full.to_string_lossy())
    }
}

// ---- svn_resolve_blocks ------------------------------------------------------

fn changed_outside() -> SvnError {
    SvnError::Structured(Box::new(crate::svn::error::CommandError::stale_diff(tr!("文件在外部被修改过，请重新打开"))))
}

fn choices_incomplete() -> SvnError {
    SvnError::Refused(tr!("需要为每个冲突块都做出选择"))
}

/// The text a block turns into, with the file's own line endings.
fn replacement(block: &RawBlock, choice: &ResolveChoice, crlf: bool) -> Result<Vec<u8>, SvnError> {
    let eol: &[u8] = if crlf { b"\r\n" } else { b"\n" };
    match choice.choice.as_str() {
        "mine" => Ok(block.mine.bytes()),
        "theirs" => Ok(block.theirs.bytes()),
        "both" => {
            let mut out = block.mine.bytes();
            if block.mine.no_eol() {
                out.extend_from_slice(eol);
            }
            out.extend(block.theirs.bytes());
            Ok(out)
        }
        "manual" => {
            let text = choice
                .text
                .as_deref()
                .ok_or_else(|| SvnError::Refused(tr!("手动编辑的冲突块缺少内容")))?;
            let mut text = text.replace("\r\n", "\n").replace('\r', "\n");
            if text.is_empty() {
                return Ok(Vec::new());
            }
            // The file's last line has no line ending: keep it that way.
            if block.theirs.no_eol() {
                if text.ends_with('\n') {
                    text.pop();
                }
            } else if !text.ends_with('\n') {
                text.push('\n');
            }
            let text = if crlf { text.replace('\n', "\r\n") } else { text };
            Ok(text.into_bytes())
        }
        other => Err(SvnError::Refused(tr!("未知的处理方式：{other}", other))),
    }
}

/// The file content with every block replaced by its choice. Nothing outside the
/// blocks changes.
fn build_resolved(data: &[u8], choices: &[ResolveChoice]) -> Result<Vec<u8>, SvnError> {
    if std::str::from_utf8(data).is_err() {
        return Err(SvnError::Refused(tr!("文件不是 UTF-8 文本，不能逐块处理")));
    }
    let lines = split_lines_raw(data);
    let blocks = parse_blocks(data, &lines)
        .ok_or_else(|| SvnError::Refused(tr!("冲突标记不完整，不能逐块处理")))?;
    if blocks.is_empty() {
        return Err(SvnError::Refused(tr!("文件里没有冲突标记")));
    }
    let mut chosen: Vec<Option<&ResolveChoice>> = vec![None; blocks.len()];
    for choice in choices {
        match chosen.get_mut(choice.index) {
            Some(slot @ None) => *slot = Some(choice),
            _ => return Err(choices_incomplete()),
        }
    }
    let crlf = line_ending_of(data) == "crlf";
    let mut out = Vec::with_capacity(data.len());
    let mut cursor = 0;
    for (block, choice) in blocks.iter().zip(&chosen) {
        let choice = choice.ok_or_else(choices_incomplete)?;
        out.extend_from_slice(&data[cursor..block.byte_start]);
        out.extend(replacement(block, choice, crlf)?);
        cursor = block.byte_end;
    }
    out.extend_from_slice(&data[cursor..]);
    Ok(out)
}

/// Write to a temporary file next to `target`, then rename over it.
fn write_atomic(target: &Path, data: &[u8]) -> Result<(), SvnError> {
    let fail = |what: &str, e: &dyn std::fmt::Display| SvnError::CommandFailed(tr!("{what}：{e}", what, e));
    let dir = target.parent().unwrap_or_else(|| Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| fail(&tr!("无法创建临时文件"), &e))?;
    temp.write_all(data).and_then(|_| temp.flush()).map_err(|e| fail(&tr!("无法写入临时文件"), &e))?;
    if let Ok(meta) = std::fs::metadata(target) {
        let _ = std::fs::set_permissions(temp.path(), meta.permissions());
    }
    temp.persist(target).map_err(|e| fail(&tr!("无法写回文件"), &e.error))?;
    Ok(())
}

pub async fn resolve_blocks(
    path: &str,
    file: &str,
    fingerprint: &str,
    choices: &[ResolveChoice],
) -> Result<(), SvnError> {
    check_targets(&[file.to_string()])?;
    let full = Path::new(path).join(file);
    let data = std::fs::read(&full).map_err(|e| SvnError::CommandFailed(tr!("无法读取 {file}：{e}", file, e)))?;
    if sha256_hex(&data) != fingerprint {
        return Err(changed_outside());
    }
    let resolved = build_resolved(&data, choices)?;
    write_atomic(&full, &resolved)?;
    run_resolve(path, "working", &[file.to_string()]).await
}

// ---- svn_resolve -------------------------------------------------------------

const ACCEPT_OPTIONS: [&str; 6] =
    ["working", "base", "mine-full", "theirs-full", "mine-conflict", "theirs-conflict"];

async fn run_resolve(path: &str, accept: &str, files: &[String]) -> Result<(), SvnError> {
    let targets: Vec<String> = files.iter().map(|f| normalize_diff_target(f)).collect();
    let mut args = vec!["resolve", "--accept", accept, "--"];
    args.extend(targets.iter().map(String::as_str));
    match execute_svn(&args, Some(path)).await {
        Ok(_) => Ok(()),
        Err(SvnError::CommandFailed(text)) if text.contains("W195024") => {
            Err(SvnError::Refused(tr!("这个冲突不支持该处理方式")))
        }
        Err(e) => Err(e),
    }
}

/// Something of the user's own that must reach the trash before it is overwritten.
enum Keep {
    /// An existing file or directory, copied under `name`.
    Copy { name: String, from: std::path::PathBuf },
    /// Text written to a file called `name`.
    Text { name: String, content: String },
}

/// File-name safe version of a property name (`svn:ignore` -> `svn_ignore`).
fn safe_name(text: &str) -> String {
    text.chars().map(|c| if matches!(c, ':' | '/' | '\\' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c }).collect()
}

/// What `accept = theirs-full | base` would overwrite for `file`.
async fn local_versions(path: &str, file: &str) -> Result<Vec<Keep>, SvnError> {
    let info = conflict_info(path, file).await?;
    let full = Path::new(path).join(file);
    let name = full.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| file.to_string());
    let mut keep = Vec::new();
    if info.text {
        let mine = std::path::PathBuf::from(format!("{}.mine", full.to_string_lossy()));
        let from = if mine.exists() { mine } else { full.clone() };
        keep.push(Keep::Copy { name, from });
    } else if info.property {
        let prej = [Some(default_prej(path, file)), info.prop_file.clone()]
            .into_iter()
            .flatten()
            .find_map(|p| std::fs::read(p).ok())
            .map(|b| parse_prej(&String::from_utf8_lossy(&b)))
            .unwrap_or_default();
        let target = normalize_diff_target(file);
        for prop in prej {
            let current = execute_svn(&["propget", &prop.name, "--", target.as_str()], Some(path))
                .await
                .ok()
                .or_else(|| prop.mine.clone())
                .unwrap_or_default();
            keep.push(Keep::Text { name: format!("{}-{}.txt", name, safe_name(&prop.name)), content: current });
        }
    }
    Ok(keep)
}

fn trash_keep(keep: &Keep, trash: &impl Fn(&Path) -> Result<(), String>) -> Result<(), SvnError> {
    match keep {
        Keep::Copy { name, from } => trash_copy_as(from, name, trash).map(|_| ()),
        Keep::Text { name, content } => {
            let fail = |e: String| SvnError::CommandFailed(tr!("无法把本地副本移到回收站：{e}", e));
            let scratch = tempfile::tempdir().map_err(|e| fail(e.to_string()))?;
            let file = scratch.path().join(name);
            std::fs::write(&file, content).map_err(|e| fail(e.to_string()))?;
            trash(&file).map_err(fail)
        }
    }
}

/// `svn resolve --accept`. With `theirs-full` or `base` the user's version goes to
/// `trash` first; when that fails nothing is changed.
pub async fn resolve_with(
    path: &str,
    files: &[String],
    accept: &str,
    trash: impl Fn(&Path) -> Result<(), String>,
) -> Result<ResolveResult, SvnError> {
    check_targets(files)?;
    if !ACCEPT_OPTIONS.contains(&accept) {
        return Err(SvnError::InvalidArguments(tr!("未知的处理方式：{accept}", accept)));
    }
    let mut trashed = false;
    if matches!(accept, "theirs-full" | "base") {
        let mut all = Vec::new();
        for f in files {
            all.extend(local_versions(path, f).await?);
        }
        for k in &all {
            trash_keep(k, &trash)?;
            trashed = true;
        }
    }
    run_resolve(path, accept, files).await?;
    Ok(ResolveResult { trashed })
}

pub async fn resolve(path: &str, files: &[String], accept: &str) -> Result<ResolveResult, SvnError> {
    resolve_with(path, files, accept, |p| trash::delete(p).map_err(|e| e.to_string())).await
}

/// Set property `name` of `target` to `value` (multi-line values kept) and mark
/// its property conflict resolved.
pub async fn resolve_prop(path: &str, target: &str, name: &str, value: &str) -> Result<(), SvnError> {
    check_targets(&[target.to_string()])?;
    if name.is_empty() || name.starts_with('-') || name.contains(char::is_whitespace) {
        return Err(SvnError::InvalidArguments(tr!("无效的属性名：{name}", name)));
    }
    let mut temp = tempfile::NamedTempFile::new()
        .map_err(|e| SvnError::CommandFailed(tr!("无法创建临时文件：{e}", e)))?;
    temp.write_all(value.as_bytes())
        .and_then(|_| temp.flush())
        .map_err(|e| SvnError::CommandFailed(tr!("无法写入临时文件：{e}", e)))?;
    let tmp = temp.path().to_string_lossy().into_owned();
    let t = normalize_diff_target(target);
    execute_svn(&["propset", name, "-F", tmp.as_str(), "--", t.as_str()], Some(path)).await?;
    run_resolve(path, "working", &[target.to_string()]).await
}

// ---- svn_resolve_tree --------------------------------------------------------

fn copy_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        std::fs::create_dir_all(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            if entry.file_name() == ".svn" {
                continue;
            }
            copy_recursive(&entry.path(), &dst.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(src, dst).map(|_| ())
    }
}

/// Copy `src` under its own name into a scratch directory and hand the copy to
/// `trash`. Returns false when there was nothing on disk to keep.
pub(crate) fn trash_copy(src: &Path, trash: &impl Fn(&Path) -> Result<(), String>) -> Result<bool, SvnError> {
    let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    trash_copy_as(src, &name, trash)
}

/// Like `trash_copy`, but the copy is named `name` (svn's `f.txt.mine` goes in as `f.txt`).
fn trash_copy_as(src: &Path, name: &str, trash: &impl Fn(&Path) -> Result<(), String>) -> Result<bool, SvnError> {
    if std::fs::symlink_metadata(src).is_err() {
        return Ok(false);
    }
    let fail = |e: String| SvnError::CommandFailed(tr!("无法把本地副本移到回收站：{e}", e));
    if name.is_empty() {
        return Err(fail(tr!("路径没有文件名")));
    }
    let scratch = tempfile::tempdir().map_err(|e| fail(e.to_string()))?;
    let copy = scratch.path().join(name);
    copy_recursive(src, &copy).map_err(|e| fail(e.to_string()))?;
    trash(&copy).map_err(fail)?;
    Ok(true)
}

/// `choice` is `keep`, `accept_delete` (local edit / incoming delete), `restore` (local
/// delete / incoming edit) or `use_theirs` (both sides added the same name). `trash`
/// receives a copy of the local item before it is deleted or overwritten (the system
/// trash in production).
pub async fn resolve_tree_with(
    path: &str,
    file: &str,
    choice: &str,
    trash: impl Fn(&Path) -> Result<(), String>,
) -> Result<TreeResolveResult, SvnError> {
    check_targets(&[file.to_string()])?;
    if !matches!(choice, "keep" | "accept_delete" | "restore" | "use_theirs") {
        return Err(SvnError::InvalidArguments(tr!("未知的处理方式：{choice}", choice)));
    }
    let info = conflict_info(path, file).await?;
    let Some(tree) = info.tree else {
        return Err(SvnError::Refused(tr!("{file} 没有树冲突", file)));
    };
    let target = normalize_diff_target(file);
    let both_added = tree.action == "add" && matches!(tree.reason.as_str(), "add" | "unversioned" | "obstruction");
    if choice == "keep" {
        run_resolve(path, "working", &[file.to_string()]).await?;
        if tree.action == "add" && matches!(tree.reason.as_str(), "unversioned" | "obstruction") {
            // svn leaves the node scheduled for deletion; the file on disk is the user's, so add it back.
            execute_svn(&["add", "--force", "-q", "--", target.as_str()], Some(path)).await?;
        }
        return Ok(TreeResolveResult { trashed: false });
    }
    let allowed = match choice {
        "accept_delete" => tree.reason == "edit" && tree.action == "delete",
        "restore" => tree.reason == "delete" && tree.action == "edit",
        _ => both_added,
    };
    if !allowed {
        let what = match choice {
            "accept_delete" => tr!("接受删除"),
            "restore" => tr!("恢复服务器修改后的文件"),
            _ => tr!("改用服务器新增的文件"),
        };
        return Err(SvnError::Refused(tr!("这个树冲突不能用「{what}」处理", what)));
    }
    // Only these two drop something of the user's.
    let trashed = if choice == "restore" { false } else { trash_copy(&Path::new(path).join(file), &trash)? };
    run_resolve(path, "working", &[file.to_string()]).await?;
    execute_svn(&["revert", "-R", "--", target.as_str()], Some(path)).await?;
    Ok(TreeResolveResult { trashed })
}

/// After an update the user chose "keep mine" for `file`: a text or property conflict is
/// resolved with `mine-full`, a tree conflict is kept as the working copy has it. Returns
/// `Ok(None)` when the file has no conflict, `Ok(Some(true))` when the local version was kept
/// and `Ok(Some(false))` when svn does not support that choice for this conflict (it stays).
pub(crate) async fn keep_local(path: &str, file: &str) -> Result<Option<bool>, SvnError> {
    check_targets(&[file.to_string()])?;
    let info = conflict_info(path, file).await?;
    if info.tree.is_some() {
        resolve_tree_with(path, file, "keep", |_| Ok(())).await?;
        return Ok(Some(true));
    }
    if !info.text && !info.property {
        return Ok(None);
    }
    match run_resolve(path, "mine-full", &[file.to_string()]).await {
        Ok(()) => Ok(Some(true)),
        Err(SvnError::Refused(_)) => Ok(Some(false)),
        Err(e) => Err(e),
    }
}

pub async fn resolve_tree(path: &str, file: &str, choice: &str) -> Result<TreeResolveResult, SvnError> {
    resolve_tree_with(path, file, choice, |p| trash::delete(p).map_err(|e| e.to_string())).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(index: usize, choice: &str, text: Option<&str>) -> ResolveChoice {
        ResolveChoice { index, choice: choice.into(), text: text.map(String::from) }
    }

    #[test]
    fn sha256_matches_known_vectors() {
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let long = "a".repeat(1000);
        assert_eq!(
            sha256_hex(long.as_bytes()),
            "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
        );
    }

    fn blocks_of(text: &str) -> Vec<ConflictBlock> {
        let data = text.as_bytes();
        let lines = split_lines_raw(data);
        let raw = parse_blocks(data, &lines).unwrap();
        to_conflict_blocks(data, &lines, &raw)
    }

    #[test]
    fn two_blocks_with_base_and_context_that_stops_at_the_other_block() {
        let text = "a\nb\nc\nd\n<<<<<<< .mine\nM1\n||||||| .r1\nB1\n=======\nT1\n>>>>>>> .r2\nx\ny\n<<<<<<< .mine\nM2\n=======\nT2a\nT2b\n>>>>>>> .r2\nz\n";
        let blocks = blocks_of(text);
        assert_eq!(blocks.len(), 2);
        assert_eq!((blocks[0].start_line, blocks[0].end_line), (5, 11));
        assert_eq!(blocks[0].mine, ["M1"]);
        assert_eq!(blocks[0].base.as_deref(), Some(&["B1".to_string()][..]));
        assert_eq!(blocks[0].theirs, ["T1"]);
        assert_eq!(blocks[0].before, ["b", "c", "d"]);
        assert_eq!(blocks[0].after, ["x", "y"]);
        assert_eq!(blocks[1].start_line, 14);
        assert_eq!(blocks[1].base, None);
        assert_eq!(blocks[1].theirs, ["T2a", "T2b"]);
        assert_eq!(blocks[1].before, ["x", "y"]);
        assert_eq!(blocks[1].after, ["z"]);
    }

    #[test]
    fn markers_glued_to_a_last_line_without_line_ending_are_understood() {
        let data = b"l1\r\n<<<<<<< .mine\r\nMINE||||||| .r1\r\nline2=======\r\nTHEIRS>>>>>>> .r2\r\n";
        let lines = split_lines_raw(data);
        let blocks = parse_blocks(data, &lines).unwrap();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].mine.texts(), ["MINE"]);
        assert_eq!(blocks[0].base.as_ref().unwrap().texts(), ["line2"]);
        assert_eq!(blocks[0].theirs.texts(), ["THEIRS"]);
        assert!(blocks[0].theirs.no_eol());
        let theirs = build_resolved(data, &[choice(0, "theirs", None)]).unwrap();
        assert_eq!(theirs, b"l1\r\nTHEIRS");
        let both = build_resolved(data, &[choice(0, "both", None)]).unwrap();
        assert_eq!(both, b"l1\r\nMINE\r\nTHEIRS");
        let manual = build_resolved(data, &[choice(0, "manual", Some("a\nb\n"))]).unwrap();
        assert_eq!(manual, b"l1\r\na\r\nb");
    }

    #[test]
    fn broken_markers_are_refused() {
        let data = b"<<<<<<< .mine\nx\n=======\ny\n";
        let lines = split_lines_raw(data);
        assert!(parse_blocks(data, &lines).is_none());
        assert!(build_resolved(data, &[choice(0, "mine", None)]).is_err());
        assert!(build_resolved(b"plain\n", &[]).is_err());
    }

    #[test]
    fn choices_must_cover_every_block_exactly_once() {
        let data = b"<<<<<<< .mine\nm\n=======\nt\n>>>>>>> .r2\n<<<<<<< .mine\nm2\n=======\nt2\n>>>>>>> .r2\n";
        assert!(build_resolved(data, &[choice(0, "mine", None)]).is_err());
        assert!(build_resolved(data, &[choice(0, "mine", None), choice(0, "theirs", None)]).is_err());
        assert!(build_resolved(data, &[choice(0, "mine", None), choice(2, "theirs", None)]).is_err());
        assert!(build_resolved(data, &[choice(0, "manual", None), choice(1, "mine", None)]).is_err());
        assert!(build_resolved(data, &[choice(0, "weird", None), choice(1, "mine", None)]).is_err());
        let ok = build_resolved(data, &[choice(1, "theirs", None), choice(0, "both", None)]).unwrap();
        assert_eq!(ok, b"m\nt\nt2\n");
    }

    #[test]
    fn prej_with_several_properties() {
        let prej = "Trying to change property 'svn:ignore'\nbut the property has already been locally changed to a different value.\n<<<<<<< (local property value)\nbuild\n||||||| (incoming 'changed from' value)\ndist\n=======\n*.log\n>>>>>>> (incoming 'changed to' value)\nTrying to add new property 'foo'\nbut the property already exists.\n<<<<<<< (local property value)\nbaz||||||| (incoming 'changed from' value)\n=======\nbar>>>>>>> (incoming 'changed to' value)\nTrying to change property 'svn:eol-style'\nbut the property has been locally deleted and had a different value.\n<<<<<<< (local property value)\n||||||| (incoming 'changed from' value)\nnative\n=======\nCRLF\n>>>>>>> (incoming 'changed to' value)\n";
        let props = parse_prej(prej);
        assert_eq!(props.len(), 3);
        assert_eq!(props[0].name, "svn:ignore");
        assert_eq!(props[0].mine.as_deref(), Some("build"));
        assert_eq!(props[0].base.as_deref(), Some("dist"));
        assert_eq!(props[0].theirs.as_deref(), Some("*.log"));
        assert_eq!(props[1].name, "foo");
        assert_eq!(props[1].mine.as_deref(), Some("baz"));
        assert_eq!(props[1].base, None);
        assert_eq!(props[1].theirs.as_deref(), Some("bar"));
        assert_eq!(props[2].name, "svn:eol-style");
        assert_eq!(props[2].mine, None);
        assert_eq!(props[2].base.as_deref(), Some("native"));
        assert_eq!(props[2].theirs.as_deref(), Some("CRLF"));
    }

    #[test]
    fn prej_multi_line_values_and_header_without_markers() {
        let prej = "Trying to change property 'a'\nbut it is odd.\n<<<<<<< (local property value)\nx\ny\n||||||| (incoming 'changed from' value)\n=======\nz\n>>>>>>> (incoming 'changed to' value)\nTrying to delete property 'b'\nbut the property has been locally modified.\n";
        let props = parse_prej(prej);
        assert_eq!(props.len(), 2);
        assert_eq!(props[0].mine.as_deref(), Some("x\ny"));
        assert_eq!(props[0].base, None);
        assert_eq!(props[1].name, "b");
        assert_eq!((&props[1].mine, &props[1].base, &props[1].theirs), (&None, &None, &None));
    }

    #[test]
    fn info_xml_for_text_property_and_tree_conflicts() {
        let text = r#"<info><entry kind="file" path="f.txt" revision="3"><conflict operation="update" type="text"><version revision="1" side="source-left" kind="file" path-in-repos="f.txt"/><version revision="3" side="source-right" kind="file" path-in-repos="f.txt"/></conflict></entry></info>"#;
        let info = parse_conflict_info(text).unwrap();
        assert!(info.text && !info.property && info.tree.is_none());
        assert_eq!((info.operation.as_str(), info.left_revision, info.right_revision), ("update", Some(1), Some(3)));
        let prop = r#"<info><entry><conflict operation="merge" type="property"><version revision="4" side="source-left" kind="dir"/><version revision="5" side="source-right" kind="dir"/><prop-file>/wc/d/dir_conflicts.prej</prop-file></conflict></entry></info>"#;
        let info = parse_conflict_info(prop).unwrap();
        assert!(info.property);
        assert_eq!(info.operation, "merge");
        assert_eq!(info.prop_file.as_deref(), Some("/wc/d/dir_conflicts.prej"));
        let tree = r#"<info><entry><tree-conflict reason="edit" victim="g.txt" action="delete" operation="switch" kind="file"><version revision="1" side="source-left" kind="file"/><version revision="3" side="source-right" kind="none"/></tree-conflict></entry></info>"#;
        let info = parse_conflict_info(tree).unwrap();
        let t = info.tree.unwrap();
        assert_eq!((t.reason.as_str(), t.action.as_str(), t.kind.as_str()), ("edit", "delete", "file"));
        assert_eq!((info.operation.as_str(), info.right_kind.as_str()), ("switch", "none"));
    }

    #[test]
    fn line_endings_are_detected() {
        assert_eq!(line_ending_of(b"a\r\nb\r\n"), "crlf");
        assert_eq!(line_ending_of(b"a\nb\r\nc\n"), "lf");
        assert_eq!(line_ending_of(b"no newline"), "lf");
    }
}
