// Adapted from OrcaSVN (MIT) src/svn/operations.rs (status / info only).
// Copyright (c) 2026 VoidOrca. See THIRD_PARTY_NOTICES.md.

use std::io::Write;
use std::path::Path;

use serde::Serialize;

use super::diff::{parse_diff_output, stats, DiffFile, DiffStat};
use super::executor::{execute_svn, execute_svn_stream, CancelHandle, SvnError};
use super::precommit::{self, PrecommitReport};
use super::net::NetSession;
use super::postcommit::{self, PostCommit};
use super::parser::{parse_blame_xml, parse_info_xml, parse_log_xml, parse_status_updates_xml, parse_status_xml};
use super::store::percent_decode;
use super::types::{SvnInfo, SvnLogEntry, SvnStatus};

/// Working-copy files above this size are not diffed unless forced.
pub const DIFF_SIZE_LIMIT: u64 = 2 * 1024 * 1024;

/// A path containing `@` would be read by svn as a peg revision; a trailing
/// `@` disambiguates it.
pub(crate) fn normalize_diff_target(file: &str) -> String {
    if file.contains("://") || !file.contains('@') || file.ends_with('@') {
        file.to_string()
    } else {
        format!("{}@", file)
    }
}

pub async fn status(path: &str) -> Result<Vec<SvnStatus>, SvnError> {
    status_of(path, &[]).await
}

/// Status of just these paths (relative to `path`), `--depth empty` each. An item that is clean
/// or unknown to svn gives no entry, so the caller treats "queried but not returned" as clean.
/// Runs in batches of at most `TARGET_BATCH` paths.
pub async fn status_targets(path: &str, targets: &[String]) -> Result<Vec<SvnStatus>, SvnError> {
    let mut all = Vec::new();
    for group in targets.chunks(TARGET_BATCH) {
        all.extend(status_of(path, group).await?);
    }
    Ok(all)
}

/// Most paths one targeted `svn status` call carries.
pub const TARGET_BATCH: usize = 200;

async fn status_of(path: &str, targets: &[String]) -> Result<Vec<SvnStatus>, SvnError> {
    let output = if targets.is_empty() {
        execute_svn(&["status", "--xml"], Some(path)).await?
    } else {
        let mut args: Vec<String> = ["status", "--xml", "--depth", "empty", "--"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        args.extend(targets.iter().map(|t| normalize_diff_target(t)));
        let refs: Vec<_> = args.iter().map(String::as_str).collect();
        execute_svn(&refs, Some(path)).await?
    };
    let mut entries = parse_status_xml(&output)?;
    // Default status collapses deleted directories. Expand only affected
    // targets, avoiding a second verbose traversal of the whole workspace.
    let targets: Vec<_> = entries
        .iter()
        .filter(|entry| matches!(entry.status_code.as_str(), "deleted" | "replaced"))
        .map(|entry| normalize_diff_target(&entry.path))
        .collect();
    for group in targets.chunks(16) {
        let mut args: Vec<String> = ["status", "--xml", "--verbose", "--"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        args.extend(group.iter().cloned());
        let refs: Vec<_> = args.iter().map(String::as_str).collect();
        let output = execute_svn(&refs, Some(path)).await?;
        entries.extend(parse_status_xml(&output)?);
    }
    // For a single named item svn prints the move partner relative to that item.
    for entry in &mut entries {
        let own = entry.path.clone();
        for moved in [&mut entry.moved_from, &mut entry.moved_to].into_iter().flatten() {
            *moved = resolve_relative(&own, moved);
        }
    }
    let mut changed = std::collections::BTreeMap::new();
    for entry in entries {
        // Ignored items only appear when they are named as a target; a full status leaves them out.
        if entry.status_code == "ignored" {
            continue;
        }
        if !matches!(entry.status_code.as_str(), "normal" | "none")
            || matches!(entry.prop_status.as_str(), "modified" | "conflicted")
        {
            changed.insert(entry.path.clone(), entry);
        }
    }
    let mut list: Vec<SvnStatus> = changed.into_values().collect();
    for entry in &mut list {
        entry.kind = std::fs::metadata(std::path::Path::new(path).join(&entry.path))
            .ok()
            .map(|m| if m.is_dir() { "dir".to_string() } else { "file".to_string() });
        if matches!(entry.status_code.as_str(), "unversioned" | "added") {
            entry.size = std::fs::metadata(std::path::Path::new(path).join(&entry.path))
                .ok()
                .filter(|m| m.is_file())
                .map(|m| m.len());
        }
    }
    Ok(attach_conflict_files(list))
}

/// `rel` as svn prints it for a move partner of `own`: when it starts with `../` it is relative
/// to `own` itself (as if `own` were a directory); anything else is already relative to the root.
pub(crate) fn resolve_relative(own: &str, rel: &str) -> String {
    if !(rel.starts_with("../") || rel.starts_with("./")) {
        return rel.to_string();
    }
    let mut parts: Vec<&str> = own.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
    for part in rel.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// Whether `candidate` is a helper file svn creates for a conflict on `item`.
pub(crate) fn is_conflict_helper(item: &str, candidate: &str) -> bool {
    let Some(rest) = candidate.strip_prefix(item).and_then(|r| r.strip_prefix('.')) else {
        return false;
    };
    let rev_suffix = |s: &str| s.strip_prefix('r').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    match rest {
        "mine" | "working" | "prej" => true,
        r if rev_suffix(r) => true,
        r => r
            .strip_prefix("merge-left.")
            .or_else(|| r.strip_prefix("merge-right."))
            .is_some_and(rev_suffix),
    }
}

/// Moves conflict helper files out of the untracked list and onto the
/// conflicted entry they belong to.
fn attach_conflict_files(entries: Vec<SvnStatus>) -> Vec<SvnStatus> {
    let conflicted: Vec<String> = entries
        .iter()
        .filter(|e| e.status_code == "conflicted" || e.prop_status == "conflicted")
        .map(|e| e.path.clone())
        .collect();
    if conflicted.is_empty() {
        return entries;
    }
    let owner_of = |candidate: &str| -> Option<usize> {
        conflicted.iter().position(|c| {
            is_conflict_helper(c, candidate)
                || candidate
                    == if c == "." { "dir_conflicts.prej".to_string() } else { format!("{c}/dir_conflicts.prej") }
        })
    };
    let mut helpers: Vec<Vec<String>> = vec![Vec::new(); conflicted.len()];
    let mut kept = Vec::with_capacity(entries.len());
    for entry in entries {
        match (entry.status_code == "unversioned").then(|| owner_of(&entry.path)).flatten() {
            Some(i) => helpers[i].push(entry.path),
            None => kept.push(entry),
        }
    }
    for entry in &mut kept {
        if let Some(i) = conflicted.iter().position(|c| *c == entry.path) {
            entry.conflict_files = std::mem::take(&mut helpers[i]);
        }
    }
    kept
}

pub async fn info(path: &str) -> Result<SvnInfo, SvnError> {
    let output = execute_svn(&["info", "--xml"], Some(path)).await?;
    parse_info_xml(&output)
}

/// The highest revision any item of the working copy is at. `svn info` reports the revision of
/// the directory itself, which stays behind when single files are committed or updated
/// (a mixed-revision working copy), so the UI would show an older number than the files carry.
pub async fn working_revision(path: &str) -> Result<u64, SvnError> {
    let xml = execute_svn(&["status", "-v", "-q", "--xml"], Some(path)).await?;
    Ok(max_wc_revision(&xml))
}

/// The largest `revision` attribute of the `wc-status` elements in `svn status -v --xml` output.
pub fn max_wc_revision(xml: &str) -> u64 {
    let mut best = 0;
    for part in xml.split("<wc-status").skip(1) {
        let Some(tag) = part.split('>').next() else { continue };
        if let Some(rest) = tag.split(" revision=\"").nth(1) {
            if let Some(n) = rest.split('"').next().and_then(|v| v.parse::<u64>().ok()) {
                best = best.max(n);
            }
        }
    }
    best
}

pub async fn info_at(path: &str, revision: &str) -> Result<SvnInfo, SvnError> {
    let output = execute_svn(&["info", "--xml", "-r", revision], Some(path)).await?;
    parse_info_xml(&output)
}

pub(crate) fn check_targets(files: &[String]) -> Result<(), SvnError> {
    if files.is_empty() {
        return Err(SvnError::InvalidArguments("没有选中任何文件".into()));
    }
    for file in files {
        let p = Path::new(file);
        if file.trim().is_empty()
            || p.is_absolute()
            || p.components().any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(SvnError::InvalidArguments(format!("无效的文件路径：{file}")));
        }
    }
    Ok(())
}

async fn run_on_files(
    verb_args: &[&str],
    path: &str,
    files: &[String],
) -> Result<String, SvnError> {
    check_targets(files)?;
    let targets: Vec<String> = files.iter().map(|f| normalize_diff_target(f)).collect();
    let mut args: Vec<&str> = verb_args.to_vec();
    args.push("--");
    args.extend(targets.iter().map(String::as_str));
    execute_svn(&args, Some(path)).await
}

/// Revert exactly the given items. A directory with only its own changes (for
/// example a property edit) is reverted with `--depth empty` so the changes of
/// the files below it survive; added / deleted / replaced directories (and
/// targets gone from disk) need `-R`, as svn refuses or leaves a half state.
pub async fn revert(path: &str, files: &[String]) -> Result<(), SvnError> {
    check_targets(files)?;
    let targets: Vec<String> = files.iter().map(|f| normalize_diff_target(f)).collect();
    let root = Path::new(path);
    let mut plain: Vec<&str> = Vec::new();
    let mut dirs: Vec<&str> = Vec::new();
    let mut recursive: Vec<&str> = Vec::new();
    for t in &targets {
        let full = root.join(t);
        if full.is_dir() {
            dirs.push(t);
        } else if full.exists() {
            plain.push(t);
        } else {
            recursive.push(t);
        }
    }
    if !dirs.is_empty() {
        let mut args: Vec<&str> = vec!["status", "--xml", "--depth", "empty", "--"];
        args.extend(dirs.iter().copied());
        let entries = parse_status_xml(&execute_svn(&args, Some(path)).await?)?;
        let whole: Vec<String> = entries
            .iter()
            .filter(|e| matches!(e.status_code.as_str(), "added" | "deleted" | "replaced"))
            .map(|e| e.path.replace('\\', "/"))
            .collect();
        let (deep, shallow): (Vec<&str>, Vec<&str>) =
            dirs.into_iter().partition(|d| whole.iter().any(|w| w == &d.replace('\\', "/")));
        recursive.extend(deep);
        plain.extend(shallow);
    }
    for (depth, group) in [("empty", plain), ("infinity", recursive)] {
        if group.is_empty() {
            continue;
        }
        let mut args: Vec<&str> = vec!["revert", "--depth", depth, "--"];
        args.extend(group);
        execute_svn(&args, Some(path)).await?;
    }
    Ok(())
}

pub async fn add(path: &str, files: &[String]) -> Result<(), SvnError> {
    run_on_files(&["add", "--parents"], path, files).await?;
    clear_false_binary_marks(path, files).await;
    Ok(())
}

/// True when the first 8000 bytes of the file hold a NUL byte.
pub(crate) fn file_looks_binary(full: &Path) -> bool {
    use std::io::Read;
    let Ok(f) = std::fs::File::open(full) else { return false };
    let mut buf = Vec::with_capacity(8000);
    if f.take(8000).read_to_end(&mut buf).is_err() {
        return false;
    }
    buf.contains(&0)
}

/// svn marks mostly-Chinese UTF-8 text as `application/octet-stream` on add.
/// Remove that mark from text files so it is not committed.
async fn clear_false_binary_marks(path: &str, files: &[String]) {
    let mut candidates: Vec<String> = Vec::new();
    for file in files {
        let full = Path::new(path).join(file);
        if full.is_dir() {
            candidates.extend(walk_files(&full).into_iter().filter_map(|p| {
                p.strip_prefix(path).ok().map(|r| r.to_string_lossy().replace('\\', "/"))
            }));
        } else {
            candidates.push(file.clone());
        }
    }
    for file in candidates {
        let full = Path::new(path).join(&file);
        if !full.is_file() {
            continue;
        }
        let target = normalize_diff_target(&file);
        let got = execute_svn(&["propget", "svn:mime-type", "--", target.as_str()], Some(path)).await;
        let is_octet = matches!(&got, Ok(v) if v.trim() == "application/octet-stream");
        if is_octet && !file_looks_binary(&full) {
            let _ = execute_svn(&["propdel", "svn:mime-type", "--", target.as_str()], Some(path)).await;
        }
    }
}

fn walk_files(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if entry.file_name() == ".svn" {
                continue;
            }
            if p.is_dir() {
                out.extend(walk_files(&p));
            } else {
                out.push(p);
            }
        }
    }
    out
}

pub async fn cleanup(path: &str) -> Result<(), SvnError> {
    execute_svn(&["cleanup"], Some(path)).await.map(|_| ())
}

/// Delete only files that `svn status` reports as unversioned. `remove` does
/// the actual deletion (the system trash in production).
pub async fn delete_unversioned_with(
    path: &str,
    files: &[String],
    remove: impl Fn(&Path) -> Result<(), String>,
) -> Result<(), SvnError> {
    check_targets(files)?;
    let entries = status(path).await?;
    let normalize = |f: &str| f.trim_start_matches("./").replace('\\', "/");
    for file in files {
        let wanted = normalize(file);
        let untracked = entries
            .iter()
            .any(|e| e.status_code == "unversioned" && normalize(&e.path) == wanted);
        if !untracked {
            return Err(SvnError::InvalidArguments(format!(
                "{file} 不是未跟踪文件，已拒绝删除"
            )));
        }
    }
    for file in files {
        remove(&Path::new(path).join(file)).map_err(SvnError::CommandFailed)?;
    }
    Ok(())
}

pub async fn delete_unversioned(path: &str, files: &[String]) -> Result<(), SvnError> {
    delete_unversioned_with(path, files, |p| trash::delete(p).map_err(|e| e.to_string())).await
}

pub async fn diff(
    path: &str,
    file: &str,
    revision: Option<u64>,
    force: bool,
) -> Result<DiffFile, SvnError> {
    diff_ext(path, file, revision, force, None).await
}

/// `diff` with `-x <ext>` (the whitespace / line-end options, see `diffplus::DiffOptions`).
pub async fn diff_ext(
    path: &str,
    file: &str,
    revision: Option<u64>,
    force: bool,
    ext: Option<&str>,
) -> Result<DiffFile, SvnError> {
    check_targets(&[file.to_string()])?;
    if !force {
        if let Ok(meta) = std::fs::metadata(Path::new(path).join(file)) {
            if meta.is_file() && meta.len() > DIFF_SIZE_LIMIT {
                let mut result = DiffFile::empty(file);
                result.too_large = Some(meta.len());
                return Ok(result);
            }
        }
    }
    let rev = revision.map(|r| r.to_string());
    let target = normalize_diff_target(file);
    let working_size = || std::fs::metadata(Path::new(path).join(file)).ok().filter(|m| m.is_file()).map(|m| m.len());
    if revision.is_none() && file_looks_binary(&Path::new(path).join(file)) {
        let mut result = DiffFile::empty(file);
        result.binary = true;
        result.size = working_size();
        return Ok(result);
    }
    // --force: svn may mark UTF-8 Chinese text as binary and refuse to diff it.
    let mut args = vec!["diff", "--internal-diff", "--force"];
    if let Some(ext) = ext {
        args.extend(["-x", ext]);
    }
    if let Some(rev) = rev.as_deref() {
        args.extend(["-c", rev]);
    }
    // A directory (e.g. "." with a property change) means that directory only,
    // not every change below it.
    if revision.is_none() && Path::new(path).join(file).is_dir() {
        args.extend(["--depth", "empty"]);
    }
    args.extend(["--", target.as_str()]);
    let output = execute_svn(&args, Some(path)).await?;
    let mut files = parse_diff_output(&output);
    let mut result = if files.is_empty() { DiffFile::empty(file) } else { files.swap_remove(0) };
    result.path = file.to_string();
    if result.binary && revision.is_none() {
        result.size = working_size();
    }
    Ok(result)
}

/// The change of `revision` to `file` inside another branch or tag (`base_url`), read from the
/// server: `svn diff -c N URL`. `file` is relative to `base_url`.
pub async fn diff_at_url(
    path: &str,
    base_url: &str,
    file: &str,
    revision: u64,
    net: &NetSession,
) -> Result<DiffFile, SvnError> {
    diff_at_url_ext(path, base_url, file, revision, net, None).await
}

/// `diff_at_url` with `-x <ext>`.
pub async fn diff_at_url_ext(
    path: &str,
    base_url: &str,
    file: &str,
    revision: u64,
    net: &NetSession,
    ext: Option<&str>,
) -> Result<DiffFile, SvnError> {
    check_targets(&[file.to_string()])?;
    let target = if file == "." {
        base_url.to_string()
    } else {
        super::branches::join_url(base_url, file)
    };
    let target = super::branches::peg_safe(&target);
    let rev = revision.to_string();
    let mut front = vec!["diff", "--internal-diff", "--force", "-c", rev.as_str()];
    if let Some(ext) = ext {
        front.extend(["-x", ext]);
    }
    let args = net.build(&front, &[target.as_str()]);
    let output = net.run(&args, Some(path)).await?;
    let mut files = parse_diff_output(&output);
    let mut result = if files.is_empty() { DiffFile::empty(file) } else { files.swap_remove(0) };
    result.path = file.to_string();
    Ok(result)
}

/// The size of a file in the repository at `revision` (`svn list --xml`, which does
/// not download it). `target` is the file's URL; None when it did not exist then.
async fn repo_file_size(path: &str, target: &str, revision: u64, net: &NetSession) -> Option<u64> {
    // The peg revision is explicit: the file may not exist at HEAD any more (or yet).
    let at = format!("{target}@{revision}");
    let rev = revision.to_string();
    let args = net.build(&["list", "--xml", "-r", rev.as_str()], &[at.as_str()]);
    super::parser::parse_list_size(&net.run(&args, Some(path)).await.ok()?)
}

/// What a revision's diff of a binary file can say about size: the file at `revision` and
/// the file before it (`file` is relative to the working copy root, or a repository path
/// starting with `/`; `base_url` is the branch / tag it lives in, when not the working copy).
pub async fn binary_sizes_at(
    path: &str,
    file: &str,
    revision: u64,
    base_url: Option<&str>,
    net: &NetSession,
) -> (Option<u64>, Option<u64>) {
    let target = match base_url {
        Some(base) => super::branches::join_url(base, file),
        None => {
            let Ok(info) = info(path).await else { return (None, None) };
            if file.starts_with('/') {
                super::branches::join_url(&info.repository_root, file)
            } else {
                super::branches::join_url(&info.url, file)
            }
        }
    };
    let after = repo_file_size(path, &target, revision, net).await;
    let before = if revision > 1 { repo_file_size(path, &target, revision - 1, net).await } else { None };
    (after, before)
}

pub async fn diff_stats(path: &str) -> Result<Vec<DiffStat>, SvnError> {
    let output = execute_svn(&["diff", "--internal-diff", "--force"], Some(path)).await?;
    Ok(stats(&parse_diff_output(&output)))
}

/// Local pre-commit checks (secrets, debug code, large files, forgotten adds)
/// for `files`. Nothing leaves the machine.
pub async fn precommit_check(
    path: &str,
    files: &[String],
    cancel: Option<&CancelHandle>,
) -> Result<PrecommitReport, SvnError> {
    check_targets(files)?;
    let entries = status(path).await?;
    let state_of = |file: &str| {
        let wanted = precommit::normalize_path(file);
        entries.iter().find(|e| precommit::normalize_path(&e.path) == wanted)
    };
    let root = Path::new(path);
    let mut findings = Vec::new();
    // Files that are really going into the commit: no deleted items, no directories.
    let mut checked: Vec<String> = Vec::new();
    let mut to_diff: Vec<String> = Vec::new();
    for file in files {
        let entry = state_of(file);
        if matches!(entry.map(|e| e.status_code.as_str()), Some("deleted" | "missing")) {
            continue;
        }
        let full = root.join(file);
        let Ok(meta) = std::fs::metadata(&full) else { continue };
        if !meta.is_file() {
            continue;
        }
        checked.push(file.clone());
        let name = precommit::normalize_path(file);
        findings.extend(precommit::large_finding(&name, meta.len()));
        let versioned = entry.is_some_and(|e| e.status_code != "unversioned");
        if versioned && meta.len() <= DIFF_SIZE_LIMIT && !file_looks_binary(&full) {
            to_diff.push(file.clone());
        }
    }
    for group in to_diff.chunks(64) {
        let targets: Vec<String> = group.iter().map(|f| normalize_diff_target(f)).collect();
        let mut args = vec!["diff", "--internal-diff", "--force", "--"];
        args.extend(targets.iter().map(String::as_str));
        let output = execute_svn_stream(&args, Some(path), None, cancel, |_| {}).await?;
        for diff in parse_diff_output(&output) {
            let name = precommit::normalize_path(&diff.path);
            let known = group.iter().any(|f| precommit::normalize_path(f) == name);
            if known {
                findings.extend(precommit::content_findings(&name, &diff));
            }
        }
    }
    findings.extend(precommit::unadded_findings(&checked, &entries));
    precommit::sort_findings(&mut findings);
    Ok(PrecommitReport { findings })
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct UpdateResult {
    pub revision: u64,
    pub changed: u32,
    pub conflicts: Vec<String>,
}

/// `U    path` style lines: four status columns, a space, then the path.
pub fn is_status_line(line: &str) -> bool {
    let chars: Vec<char> = line.chars().take(5).collect();
    chars.len() == 5
        && chars[4] == ' '
        && chars[..4].iter().all(|c| "ADUCGEMR_ B".contains(*c))
        && chars[..4].iter().any(|c| *c != ' ')
}

/// Parse `svn update` output lines (`U    path`, `Updated to revision N.` ...).
pub fn parse_update_output(output: &str) -> UpdateResult {
    let mut revision = None;
    let mut changed = 0;
    let mut conflicts: Vec<String> = Vec::new();
    for line in output.lines() {
        let line = line.trim_end();
        if revision.is_none() {
            let number = line
                .strip_prefix("Updated to revision ")
                .or_else(|| line.strip_prefix("At revision "))
                .and_then(|r| r.trim_end_matches('.').parse::<u64>().ok());
            if number.is_some() {
                revision = number;
                continue;
            }
        }
        if is_status_line(line) {
            let chars: Vec<char> = line.chars().take(5).collect();
            let file: String = line.chars().skip(5).collect::<String>().trim_start().to_string();
            if file.is_empty() {
                continue;
            }
            changed += 1;
            if chars[..4].contains(&'C') && !conflicts.contains(&file) {
                conflicts.push(file);
            }
        }
    }
    UpdateResult { revision: revision.unwrap_or(0), changed, conflicts }
}

pub async fn update(
    path: &str,
    revision: Option<u64>,
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    on_line: impl FnMut(&str),
) -> Result<UpdateResult, SvnError> {
    let rev_text = revision.map(|r| r.to_string());
    let mut verb = vec!["update"];
    if let Some(r) = rev_text.as_deref() {
        verb.extend(["-r", r]);
    }
    let args = net.build(&verb, &[]);
    let output = net.stream(&args, Some(path), cancel, on_line).await?;
    let mut result = parse_update_output(&output);
    if result.revision == 0 {
        result.revision = info(path).await?.revision;
    }
    Ok(result)
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct IncomingCount {
    pub base: u64,
    pub head: u64,
    pub count: u64,
    /// Files an update would change (directories, e.g. property-only changes, not counted).
    pub files: u64,
    /// Files changed on the server and locally (from the same `status -u` run).
    pub both_changed: u64,
}

pub async fn head_revision(path: &str, net: &NetSession) -> Result<u64, SvnError> {
    let args = net.build(&["info", "--xml", "-r", "HEAD"], &[]);
    parse_info_xml(&net.run(&args, Some(path)).await?).map(|i| i.revision)
}

/// Revisions newer than the working copy that actually touch something the
/// working copy does not have yet (mixed-revision aware), newest first.
async fn incoming_entries(
    path: &str,
    target: Option<&str>,
    net: &NetSession,
) -> Result<(u64, u64, Vec<SvnLogEntry>, u64, u64), SvnError> {
    let base = info(path).await?;
    let head = head_revision(path, net).await?;
    if head <= base.revision {
        return Ok((base.revision, head, Vec::new(), 0, 0));
    }
    let args = net.build(&["status", "-u", "-v", "--xml"], &[]);
    let updates = parse_status_updates_xml(&net.run(&args, Some(path)).await?)?;
    if updates.out_of_date.is_empty() {
        return Ok((base.revision, head, Vec::new(), 0, 0));
    }
    let low = updates.min_revision.unwrap_or(base.revision).min(base.revision);
    let range = format!("HEAD:{}", low + 1);
    let args = net.build(&["log", "--xml", "-v", "-r", &range], &[]);
    let log = parse_log_xml(&net.run(&args, Some(path)).await?)?;
    // The URL is percent-encoded; log paths are not (Chinese directory names).
    let wc_repo_path = percent_decode(base.url.strip_prefix(base.repository_root.as_str()).unwrap_or(""));
    let touches = |a: &str, b: &str| {
        a == b
            || a.strip_prefix(b).is_some_and(|r| r.starts_with('/'))
            || b.strip_prefix(a).is_some_and(|r| r.starts_with('/'))
    };
    // Files an update would touch: directories are skipped. A path that exists locally is
    // checked on disk; one added on the server is looked up in the log's kind.
    let mut log_kinds: std::collections::HashMap<String, &str> = std::collections::HashMap::new();
    for entry in &log {
        for cp in &entry.changed_paths {
            if !cp.kind.is_empty() {
                log_kinds.insert(relative_to_wc(&cp.path, &wc_repo_path), cp.kind.as_str());
            }
        }
    }
    let files = updates
        .out_of_date
        .iter()
        .filter(|(p, _)| {
            if target.is_some_and(|t| !touches(p, t)) {
                return false;
            }
            let local = std::path::Path::new(path).join(p);
            if local.is_dir() {
                return false;
            }
            if local.exists() {
                return true;
            }
            log_kinds.get(p.as_str()).is_none_or(|k| *k != "dir")
        })
        .count() as u64;
    let kept = log
        .into_iter()
        .filter(|entry| {
            entry.changed_paths.iter().any(|cp| {
                let rel = relative_to_wc(&cp.path, &wc_repo_path);
                if target.is_some_and(|t| !touches(&rel, t)) {
                    return false;
                }
                updates
                    .out_of_date
                    .iter()
                    .any(|(p, rev)| entry.revision > *rev && touches(&rel, p))
            })
        })
        .collect();
    Ok((base.revision, head, kept, files, updates.both_changed))
}

pub async fn incoming_count(path: &str, net: &NetSession) -> Result<IncomingCount, SvnError> {
    let (base, head, entries, files, both_changed) = incoming_entries(path, None, net).await?;
    Ok(IncomingCount { base, head, count: entries.len() as u64, files, both_changed })
}

// ---- history ---------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct LogQuery {
    pub limit: u32,
    /// Revision of the last entry of the previous page; the page starts below it.
    pub before: Option<u64>,
    /// Passed to `svn log --search` (message, author and paths).
    pub search: Option<String>,
    /// Case-insensitive exact author name, filtered here.
    pub author: Option<String>,
    /// Only entries from the last N days, filtered here.
    pub since_days: Option<u32>,
    /// A file or directory inside the working copy (relative path); only its history is listed.
    pub target: Option<String>,
    /// First day to list, `YYYY-MM-DD` (inclusive, local time).
    pub start_date: Option<String>,
    /// Last day to list, `YYYY-MM-DD` (inclusive, local time).
    pub end_date: Option<String>,
}

const LOG_MAX_LIMIT: u32 = 1000;
const LOG_FILTER_BATCH: u32 = 100;

/// Days since 1970-01-01 of a civil date (proleptic Gregorian).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Unix seconds of an svn date such as `2026-12-15T14:37:09.107618Z`.
pub fn parse_svn_date(date: &str) -> Option<i64> {
    let (day, time) = date.trim().split_once('T')?;
    let mut d = day.split('-');
    let (y, m, dd) = (
        d.next()?.parse::<i64>().ok()?,
        d.next()?.parse::<i64>().ok()?,
        d.next()?.parse::<i64>().ok()?,
    );
    let time = time.trim_end_matches('Z');
    let time = time.split('.').next()?;
    let mut t = time.split(':');
    let (h, mi, sec) = (
        t.next()?.parse::<i64>().ok()?,
        t.next()?.parse::<i64>().ok()?,
        t.next()?.parse::<i64>().ok()?,
    );
    Some(days_from_civil(y, m, dd) * 86400 + h * 3600 + mi * 60 + sec)
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// An optional path relative to the working copy root: blank and "." mean the
/// whole working copy; absolute paths and ".." are rejected.
fn clean_target(target: Option<&str>) -> Result<Option<String>, SvnError> {
    let Some(t) = target.map(str::trim).filter(|t| !t.is_empty() && *t != ".") else {
        return Ok(None);
    };
    check_targets(&[t.to_string()])?;
    Ok(Some(t.to_string()))
}

/// `YYYY-MM-DD`, digits only (the value goes into an svn `-r {date}` argument).
fn clean_day(day: Option<&str>) -> Result<Option<String>, SvnError> {
    let Some(d) = day.map(str::trim).filter(|d| !d.is_empty()) else { return Ok(None) };
    let ok = d.len() == 10
        && d.char_indices().all(|(i, c)| if i == 4 || i == 7 { c == '-' } else { c.is_ascii_digit() });
    if !ok {
        return Err(SvnError::InvalidArguments(format!("无效的日期：{d}")));
    }
    Ok(Some(d.to_string()))
}

/// The repository revision svn picks for a date expression (the youngest one at or
/// before it, 0 before the first commit). Asked on the repository root so that a
/// path filter cannot change the answer.
async fn revision_at(path: &str, root: &str, at: &str, net: &NetSession) -> Result<u64, SvnError> {
    let args = net.build(&["info", "--show-item", "revision", "-r", at], &[root]);
    let out = net.run(&args, Some(path)).await?;
    out.trim().parse().map_err(|_| SvnError::ParseError(format!("读不到 {at} 对应的版本：{}", out.trim())))
}

/// The revision window of a date range: `(lowest, highest)`, both inclusive.
async fn date_window(path: &str, query: &LogQuery, net: &NetSession) -> Result<(u64, Option<u64>), SvnError> {
    let start = clean_day(query.start_date.as_deref())?;
    let end = clean_day(query.end_date.as_deref())?;
    if start.is_none() && end.is_none() {
        return Ok((1, None));
    }
    let root = info(path).await?.repository_root;
    let low = match &start {
        // The revision at the start of the first day belongs to the day before.
        Some(d) => revision_at(path, &root, &format!("{{{d}T00:00:00}}"), net).await? + 1,
        None => 1,
    };
    let high = match &end {
        Some(d) => revision_at(path, &root, &format!("{{{d}T23:59:59}}"), net).await?,
        None => revision_at(path, &root, "HEAD", net).await?,
    };
    let high = Some(high);
    Ok((low.max(1), high))
}

pub async fn log(
    path: &str,
    query: &LogQuery,
    net: &NetSession,
) -> Result<Vec<SvnLogEntry>, SvnError> {
    let limit = query.limit.clamp(1, LOG_MAX_LIMIT) as usize;
    let author = query.author.as_deref().map(str::trim).filter(|a| !a.is_empty());
    let search = query.search.as_deref().map(str::trim).filter(|a| !a.is_empty());
    let cutoff = query.since_days.map(|days| now_unix() - i64::from(days) * 86400);
    let filtered = author.is_some() || cutoff.is_some();
    // Filters run here, so fetch bigger batches and keep going until the page is full.
    let batch = if filtered { limit.max(LOG_FILTER_BATCH as usize) } else { limit };
    let target = clean_target(query.target.as_deref())?.map(|t| normalize_diff_target(&t));
    let targets: Vec<&str> = target.iter().map(String::as_str).collect();
    let (low, high) = date_window(path, query, net).await?;
    let mut before = query.before;
    let mut page: Vec<SvnLogEntry> = Vec::new();
    loop {
        let top = match (before, high) {
            (Some(0) | Some(1), _) => break,
            (Some(b), Some(h)) => (b - 1).min(h).to_string(),
            (Some(b), None) => (b - 1).to_string(),
            (None, Some(h)) => h.to_string(),
            (None, None) => "HEAD".to_string(),
        };
        if top.parse::<u64>().is_ok_and(|t| t < low) {
            break;
        }
        let range = format!("{top}:{low}");
        let count = batch.to_string();
        let mut verb = vec!["log", "--xml", "-v", "-l", count.as_str(), "-r", range.as_str()];
        if let Some(text) = search {
            verb.extend(["--search", text]);
        }
        let args = net.build(&verb, &targets);
        let entries = parse_log_xml(&net.run(&args, Some(path)).await?)?;
        let fetched = entries.len();
        let last_revision = entries.last().map(|e| e.revision);
        let mut reached_cutoff = false;
        for entry in entries {
            if let Some(cutoff) = cutoff {
                if parse_svn_date(&entry.date).is_some_and(|t| t < cutoff) {
                    reached_cutoff = true;
                    break;
                }
            }
            if let Some(author) = author {
                if !entry.author.eq_ignore_ascii_case(author) {
                    continue;
                }
            }
            page.push(entry);
            if page.len() >= limit {
                break;
            }
        }
        if page.len() >= limit || reached_cutoff || fetched < batch || !filtered {
            break;
        }
        before = last_revision;
    }
    page.truncate(limit);
    Ok(page)
}

/// Revisions on the server the working copy does not have yet, newest first.
/// With `target` (relative to the working copy root) only revisions touching
/// that path are listed.
pub async fn incoming_log(
    path: &str,
    target: Option<&str>,
    net: &NetSession,
) -> Result<Vec<SvnLogEntry>, SvnError> {
    let target = clean_target(target)?;
    Ok(incoming_entries(path, target.as_deref(), net).await?.2)
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RevisionFile {
    pub path: String,
    pub action: String,
    pub kind: String,
}

/// A repository path relative to the working copy root, or the repository path
/// itself when it lies outside the working copy.
pub fn relative_to_wc(repo_path: &str, wc_repo_path: &str) -> String {
    let wc = wc_repo_path.trim_end_matches('/');
    if repo_path == wc {
        return ".".to_string();
    }
    match repo_path.strip_prefix(wc).and_then(|rest| rest.strip_prefix('/')) {
        Some(rest) => rest.to_string(),
        None => repo_path.to_string(),
    }
}

pub async fn revision_files(
    path: &str,
    revision: u64,
    net: &NetSession,
) -> Result<Vec<RevisionFile>, SvnError> {
    revision_files_in(path, revision, None, net).await
}

/// `base_url`: another branch or tag of the same repository; the paths come back
/// relative to it instead of the working copy.
pub async fn revision_files_in(
    path: &str,
    revision: u64,
    base_url: Option<&str>,
    net: &NetSession,
) -> Result<Vec<RevisionFile>, SvnError> {
    let wc = info(path).await?;
    let root = wc.repository_root.trim_end_matches('/').to_string();
    let base = base_url.unwrap_or(wc.url.as_str());
    let wc_repo_path = percent_decode(base.trim_end_matches('/').strip_prefix(&root).unwrap_or(""));
    let rev = revision.to_string();
    // Ask the repository root so the paths of the whole revision come back.
    let args = net.build(&["log", "--xml", "-v", "-r", &rev], &[root.as_str()]);
    let entries = parse_log_xml(&net.run(&args, Some(path)).await?)?;
    Ok(entries
        .into_iter()
        .flat_map(|e| e.changed_paths)
        .map(|p| RevisionFile {
            path: relative_to_wc(&p.path, &wc_repo_path),
            action: p.action,
            kind: p.kind,
        })
        .collect())
}

// ---- blame -----------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct BlameLine {
    pub line: u32,
    /// None for lines changed locally (not yet committed).
    pub revision: Option<u64>,
    /// None for lines without an author (imported, or not committed).
    pub author: Option<String>,
    pub date: Option<String>,
    pub text: String,
}

/// Split file content into lines: `\n` or `\r\n` ends a line; a final newline
/// does not start an empty line.
pub fn split_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect();
    if text.is_empty() || text.ends_with('\n') {
        lines.pop();
    }
    lines
}

fn binary_error(file: &str) -> SvnError {
    SvnError::Binary(format!("{file} 是二进制文件，无法逐行追溯"))
}

fn is_svn_binary_complaint(error: &SvnError) -> bool {
    matches!(error, SvnError::CommandFailed(text) if text.to_ascii_lowercase().contains("binary file"))
}

pub async fn blame(
    path: &str,
    file: &str,
    revision: Option<u64>,
    net: &NetSession,
) -> Result<Vec<BlameLine>, SvnError> {
    blame_in(path, None, file, revision, net).await
}

/// `base_url`: blame a file of another branch or tag (`file` is relative to it); needs a revision.
pub async fn blame_in(
    path: &str,
    base_url: Option<&str>,
    file: &str,
    revision: Option<u64>,
    net: &NetSession,
) -> Result<Vec<BlameLine>, SvnError> {
    check_targets(&[file.to_string()])?;
    let target = match base_url {
        Some(base) => super::branches::peg_safe(&super::branches::join_url(base, file)),
        None => normalize_diff_target(file),
    };
    let rev = revision.map(|r| r.to_string());
    // The text must match what blame annotated: the working file (with local
    // changes) without a revision, the repository file at that revision with one.
    let bytes: Vec<u8> = match rev.as_deref() {
        None if base_url.is_some() => {
            return Err(SvnError::InvalidArguments("看其他分支的文件需要指定版本".into()))
        }
        None => std::fs::read(Path::new(path).join(file))
            .map_err(|e| SvnError::CommandFailed(format!("无法读取 {file}：{e}")))?,
        Some(rev) => {
            let args = net.build(&["cat", "-r", rev], &[target.as_str()]);
            net.run(&args, Some(path))
                .await
                .map_err(|e| if is_svn_binary_complaint(&e) { binary_error(file) } else { e })?
                .into_bytes()
        }
    };
    if bytes.contains(&0) {
        return Err(binary_error(file));
    }
    let text = String::from_utf8_lossy(&bytes).into_owned();
    // svn may label UTF-8 Chinese text as application/octet-stream and then skip
    // it; real binary content was already refused above, so force text mode.
    let mut verb = vec!["blame", "--xml", "--force"];
    if let Some(rev) = rev.as_deref() {
        verb.extend(["-r", rev]);
    }
    let args = net.build(&verb, &[target.as_str()]);
    let xml = net
        .run(&args, Some(path))
        .await
        .map_err(|e| if is_svn_binary_complaint(&e) { binary_error(file) } else { e })?;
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

// ---- checkout --------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CheckoutResult {
    pub revision: u64,
}

/// The destination must not exist, or be an empty directory. Returns whether it
/// already existed.
pub fn check_checkout_dest(dest: &str) -> Result<bool, SvnError> {
    let dest_path = Path::new(dest);
    if dest.trim().is_empty() {
        return Err(SvnError::InvalidArguments("目标目录不能为空".into()));
    }
    if !dest_path.exists() {
        return Ok(false);
    }
    let empty = dest_path.is_dir()
        && std::fs::read_dir(dest_path).map(|mut d| d.next().is_none()).unwrap_or(false);
    if empty {
        Ok(true)
    } else {
        Err(SvnError::DestNotEmpty(format!("目标目录不为空：{dest}")))
    }
}

/// `on_progress(line, files_done)` is called for every output line; `files_done`
/// counts the `A ` lines so far.
pub async fn checkout(
    url: &str,
    dest: &str,
    revision: Option<u64>,
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    on_progress: impl FnMut(&str, u32),
) -> Result<CheckoutResult, SvnError> {
    checkout_with_depth(url, dest, revision, None, net, cancel, on_progress).await
}

/// [`checkout`] with a depth: `empty`, `files`, `immediates` or `infinity` (the default).
pub async fn checkout_with_depth(
    url: &str,
    dest: &str,
    revision: Option<u64>,
    depth: Option<&str>,
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    mut on_progress: impl FnMut(&str, u32),
) -> Result<CheckoutResult, SvnError> {
    if url.trim().is_empty() {
        return Err(SvnError::InvalidArguments("仓库地址不能为空".into()));
    }
    let existed = check_checkout_dest(dest)?;
    let rev = revision.map(|r| r.to_string());
    let mut verb = vec!["checkout"];
    if let Some(rev) = rev.as_deref() {
        verb.extend(["-r", rev]);
    }
    if let Some(depth) = depth {
        verb.extend(["--depth", crate::repo::depth::check_depth(depth)?]);
    }
    let args = net.build(&verb, &[url, dest]);
    let mut files_done = 0u32;
    let result = net
        .stream(&args, None, cancel, |line| {
            if line.starts_with("A ") && is_status_line(line) {
                files_done += 1;
            }
            on_progress(line, files_done);
        })
        .await;
    match result {
        Ok(output) => {
            let revision = output
                .lines()
                .find_map(|l| l.trim().strip_prefix("Checked out revision "))
                .and_then(|r| r.trim_end_matches('.').parse::<u64>().ok())
                .ok_or_else(|| SvnError::ParseError("无法读取检出的版本号".into()))?;
            Ok(CheckoutResult { revision })
        }
        Err(error) => {
            if matches!(error, SvnError::Cancelled) {
                // The directory was empty or absent, so everything in it is ours.
                if existed {
                    if let Ok(children) = std::fs::read_dir(dest) {
                        for child in children.flatten() {
                            let p = child.path();
                            let _ = if p.is_dir() {
                                std::fs::remove_dir_all(&p)
                            } else {
                                std::fs::remove_file(&p)
                            };
                        }
                    }
                } else {
                    let _ = std::fs::remove_dir_all(dest);
                }
            }
            Err(error)
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CommitResult {
    pub revision: u64,
    /// Committing a changelist: files with changes still in it afterwards.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changelist_remaining: Option<u32>,
    /// `server_message` / `post_commit_warning`.
    #[serde(flatten)]
    pub post_commit: PostCommit,
}

/// Where a running commit is, parsed from svn's own output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitProgress {
    /// "prepare" (Sending / Adding lines), "transmit" (one dot per file's
    /// content) or "finalize" ("Committing transaction...").
    pub phase: &'static str,
    pub done: u32,
    pub total: u32,
    /// The path svn just reported, when there is one.
    pub line: String,
}

/// Turns commit output into [`CommitProgress`]. `is_file` says whether a
/// reported path is a file, i.e. will get a dot while its content uploads.
pub struct CommitTracker<F: Fn(&str) -> bool> {
    targets: u32,
    prepared: u32,
    expected_dots: u32,
    is_file: F,
}

impl<F: Fn(&str) -> bool> CommitTracker<F> {
    pub fn new(targets: usize, is_file: F) -> Self {
        Self { targets: targets as u32, prepared: 0, expected_dots: 0, is_file }
    }

    pub fn feed(&mut self, text: &str, complete: bool) -> Option<CommitProgress> {
        let trimmed = text.trim();
        if let Some(dots) = trimmed.strip_prefix("Transmitting file data") {
            let done = dots.chars().filter(|&c| c == '.').count() as u32;
            let total = self.expected_dots.max(done);
            return Some(CommitProgress { phase: "transmit", done, total, line: String::new() });
        }
        if !complete {
            return None;
        }
        if trimmed.starts_with("Committing transaction") {
            return Some(CommitProgress { phase: "finalize", done: 0, total: 0, line: String::new() });
        }
        let mut words = trimmed.splitn(2, char::is_whitespace);
        let verb = words.next().unwrap_or("");
        if !matches!(verb, "Sending" | "Adding" | "Deleting" | "Replacing") {
            return None;
        }
        let rest = words.next().unwrap_or("").trim_start();
        let reported = rest.strip_prefix("(bin)").map(str::trim_start).unwrap_or(rest);
        self.prepared += 1;
        if verb != "Deleting" && (self.is_file)(reported) {
            self.expected_dots += 1;
        }
        Some(CommitProgress {
            phase: "prepare",
            done: self.prepared,
            total: self.targets.max(self.prepared),
            line: reported.to_string(),
        })
    }
}

pub async fn commit(
    path: &str,
    files: &[String],
    message: &str,
    net: &NetSession,
    on_progress: impl FnMut(CommitProgress),
) -> Result<CommitResult, SvnError> {
    commit_with(path, files, message, None, net, on_progress).await
}

/// Commit exactly `files`. With `changelist`, svn only takes those of them that are in that
/// group (`--changelist` and an explicit target list intersect); the committed files leave the
/// group, the others stay.
pub async fn commit_with(
    path: &str,
    files: &[String],
    message: &str,
    changelist: Option<&str>,
    net: &NetSession,
    on_progress: impl FnMut(CommitProgress),
) -> Result<CommitResult, SvnError> {
    commit_cancellable(path, files, message, changelist, net, None, on_progress).await
}

/// [`commit_with`] that `cancel` can stop. A commit stopped before svn says "Committing
/// transaction" leaves the repository as it was (commits are atomic).
pub async fn commit_cancellable(
    path: &str,
    files: &[String],
    message: &str,
    changelist: Option<&str>,
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    mut on_progress: impl FnMut(CommitProgress),
) -> Result<CommitResult, SvnError> {
    check_targets(files)?;
    if message.trim().is_empty() {
        return Err(SvnError::InvalidArguments("提交说明不能为空".into()));
    }
    let write_temp = |content: &str| -> Result<tempfile::NamedTempFile, SvnError> {
        let mut file = tempfile::NamedTempFile::new()
            .map_err(|e| SvnError::CommandFailed(format!("无法创建临时文件：{e}")))?;
        file.write_all(content.as_bytes())
            .and_then(|_| file.flush())
            .map_err(|e| SvnError::CommandFailed(format!("无法写入临时文件：{e}")))?;
        Ok(file)
    };
    let message_file = write_temp(message)?;
    let targets: Vec<String> = files.iter().map(|f| normalize_diff_target(f)).collect();
    let targets_file = write_temp(&targets.join("\n"))?;
    let message_path = message_file.path().to_string_lossy().into_owned();
    let targets_path = targets_file.path().to_string_lossy().into_owned();
    // `--depth empty` commits exactly the listed paths, never their children.
    let changelist_arg = changelist.map(|c| format!("--changelist={c}"));
    let mut verb: Vec<&str> = vec![
        "commit",
        "--encoding",
        "UTF-8",
        "--depth",
        "empty",
        "-F",
        &message_path,
        "--targets",
        &targets_path,
    ];
    if let Some(arg) = &changelist_arg {
        verb.push(arg);
    }
    let args = net.build(&verb, &[]);
    let root = Path::new(path).to_path_buf();
    let mut tracker = CommitTracker::new(files.len(), |p: &str| root.join(p).is_file());
    let output = net
        .stream_output(&args, Some(path), cancel, |text, complete| {
            if let Some(progress) = tracker.feed(text, complete) {
                on_progress(progress);
            }
        })
        .await?;
    let revision = output
        .lines()
        .find_map(|l| l.trim().strip_prefix("Committed revision "))
        .and_then(|r| r.trim_end_matches('.').parse::<u64>().ok())
        .ok_or_else(|| SvnError::CommandFailed("没有可提交的更改".into()))?;
    Ok(CommitResult { revision, changelist_remaining: None, post_commit: postcommit::parse(&output) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn have(tool: &str) -> bool {
        Command::new(tool).arg("--version").output().is_ok()
    }

    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn svn(args: &[&str], cwd: &Path) {
        let out = Command::new("svn")
            .arg("--non-interactive")
            .args(args)
            .current_dir(cwd)
            .env("LC_ALL", "en_US.UTF-8")
            .output()
            .unwrap();
        assert!(out.status.success(), "svn {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    /// End-to-end against a throw-away repository. Skipped when svn is absent.
    #[tokio::test]
    async fn status_and_info_against_a_real_working_copy() {
        if !have("svn") || !have("svnadmin") {
            eprintln!("skipping: svn / svnadmin not available");
            return;
        }
        let root = std::env::temp_dir().join(format!(
            "opensvn-ops-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let _cleanup = Cleanup(root.clone());
        let repo = root.join("repo");
        let created = Command::new("svnadmin").arg("create").arg(&repo).output().unwrap();
        assert!(created.status.success());
        let url = format!("file://{}", repo.to_str().unwrap());
        let wc = root.join("工作副本");
        svn(&["checkout", &url, wc.to_str().unwrap()], &root);

        // Seed three tracked files and commit.
        std::fs::write(wc.join("modified.txt"), "one\n").unwrap();
        std::fs::write(wc.join("deleted.txt"), "gone\n").unwrap();
        std::fs::write(wc.join("missing.txt"), "lost\n").unwrap();
        svn(&["add", "modified.txt", "deleted.txt", "missing.txt"], &wc);
        svn(&["commit", "-m", "初始提交"], &wc);

        // Commits do not move the WC root's base revision; update brings it to r1.
        svn(&["update"], &wc);

        // Working-copy changes.
        std::fs::write(wc.join("modified.txt"), "two\n").unwrap();
        std::fs::write(wc.join("新增文件.txt"), "new\n").unwrap();
        svn(&["add", "新增文件.txt"], &wc);
        svn(&["rm", "deleted.txt"], &wc);
        std::fs::remove_file(wc.join("missing.txt")).unwrap();
        std::fs::write(wc.join("untracked.txt"), "?\n").unwrap();

        let wc_str = wc.to_str().unwrap();
        let entries = status(wc_str).await.unwrap();
        let code = |p: &str| {
            entries
                .iter()
                .find(|e| e.path == p)
                .unwrap_or_else(|| panic!("no entry for {p}: {entries:?}"))
                .status_code
                .clone()
        };
        assert_eq!(code("modified.txt"), "modified");
        assert_eq!(code("新增文件.txt"), "added");
        assert_eq!(code("deleted.txt"), "deleted");
        assert_eq!(code("missing.txt"), "missing");
        assert_eq!(code("untracked.txt"), "unversioned");
        assert_eq!(entries.len(), 5);

        let info = info(wc_str).await.unwrap();
        assert_eq!(info.url, url);
        assert_eq!(info.revision, 1);
        assert_eq!(info.node_kind, "dir");
    }
}
