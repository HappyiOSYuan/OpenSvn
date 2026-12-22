// Working with old revisions: revert commits, restore a path to a revision, compare two
// revisions. OpenSvn original code.
//
// svn stays the authority: reverting is a reverse `svn merge -c`, restoring is `svn export` /
// `svn copy` / `svn merge -r`, comparing is `svn diff --summarize --xml`. The results are local
// changes; nothing here commits. The snapshot wrapping lives in `snapshot/rev_ops.rs`.

use std::path::Path;

use quick_xml::events::Event;
use quick_xml::Reader;
use serde::{Deserialize, Serialize};

use super::branches::{
    self as br, blocks_merge, conflict_count, is_not_found, join_url, parse_merge_output, percent_decode, ParsedMerge,
};
use super::diff::{parse_diff_output, DiffFile};
use super::error::{CommandError, ErrorKind};
use super::executor::{CancelHandle, SvnError};
use super::net::NetSession;
use super::operations::{self as ops, normalize_diff_target};
use super::parser::{parse_info_xml, parse_log_xml};
use super::types::{SvnInfo, SvnLogEntry, SvnStatus};

fn norm(path: &str) -> String {
    path.trim_start_matches("./").replace('\\', "/").trim_end_matches('/').to_string()
}

/// `rel` below the working copy's repository directory (`rel` is `.`, `""` or a relative path).
fn repo_path_of(wc_repo_path: &str, rel: &str) -> String {
    let rel = norm(rel);
    let rel = rel.trim_matches('/');
    if rel.is_empty() || rel == "." {
        wc_repo_path.to_string()
    } else if wc_repo_path.is_empty() || wc_repo_path == "/" {
        format!("/{rel}")
    } else {
        format!("{}/{rel}", wc_repo_path.trim_end_matches('/'))
    }
}

/// The repository path of the working copy root (`/trunk`), decoded.
fn wc_repo_path(info: &SvnInfo) -> String {
    percent_decode(info.url.strip_prefix(info.repository_root.as_str()).unwrap_or("")).trim_end_matches('/').to_string()
}

fn url_of(info: &SvnInfo, repo_path: &str) -> String {
    join_url(&info.repository_root, repo_path)
}

fn is_self_or_ancestor(ancestor: &str, path: &str) -> bool {
    path == ancestor || path.strip_prefix(ancestor).is_some_and(|rest| rest.starts_with('/'))
}

fn first_line(message: &str) -> String {
    message.lines().next().unwrap_or("").trim().to_string()
}

fn structured(kind: ErrorKind, message: impl Into<String>) -> SvnError {
    SvnError::Structured(Box::new(CommandError::with_kind(kind, message)))
}

// ---- revert commits -----------------------------------------------------------------

/// Newest first, no duplicates: the order reverse merges run in.
pub fn newest_first(revisions: &[u64]) -> Vec<u64> {
    let mut list: Vec<u64> = revisions.iter().copied().filter(|r| *r > 0).collect();
    list.sort_unstable_by(|a, b| b.cmp(a));
    list.dedup();
    list
}

/// What the interface needs to show about one commit that is about to be reverted.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct RevInfo {
    pub revision: u64,
    pub author: String,
    pub date: String,
    pub message: String,
    /// The first line of the message.
    pub summary: String,
    /// Paths the commit changed (0 when the log could not be read).
    pub files: u32,
    /// The commit only created a branch or tag (one copied directory): it cannot be reverted.
    pub branch_creation: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RevertPrecheck {
    /// Items with local changes (untracked and ignored ones do not count).
    pub local_changes: u32,
    pub conflicts: u32,
    pub mixed_revisions: bool,
    pub min_rev: u64,
    pub max_rev: u64,
    /// The newest revision the working copy has.
    pub wc_revision: u64,
    /// Requested revisions newer than the working copy.
    pub not_updated: Vec<u64>,
    /// Requested revisions that only created a branch or tag.
    pub branch_creation: Vec<u64>,
    /// The requested commits, newest first.
    pub revisions: Vec<RevInfo>,
    pub can_revert: bool,
    /// Why not: `not_in_working_copy`, `refused`, `not_clean` or `mixed_revisions`.
    pub blocked_kind: Option<String>,
    pub blocked_reason: Option<String>,
}

fn rev_info_of(revision: u64, entry: Option<&SvnLogEntry>) -> RevInfo {
    let Some(e) = entry else { return RevInfo { revision, ..RevInfo::default() } };
    let branch_creation = e.changed_paths.len() == 1
        && e.changed_paths[0].action == "A"
        && e.changed_paths[0].copyfrom_path.is_some()
        && e.changed_paths[0].kind != "file";
    RevInfo {
        revision,
        author: e.author.clone(),
        date: e.date.clone(),
        message: e.message.clone(),
        summary: first_line(&e.message),
        files: e.changed_paths.len() as u32,
        branch_creation,
    }
}

/// The log entry (with changed paths) of one revision, read from the repository root.
async fn log_of(wc: &str, root: &str, revision: u64, net: &NetSession) -> Option<SvnLogEntry> {
    let range = revision.to_string();
    let target = br::peg_safe(root);
    let args = net.build(&["log", "--xml", "-v", "-r", range.as_str()], &[target.as_str()]);
    parse_log_xml(&net.run(&args, Some(wc)).await.ok()?).ok()?.into_iter().find(|e| e.revision == revision)
}

pub async fn revert_precheck(wc: &str, revisions: &[u64], net: &NetSession) -> Result<RevertPrecheck, SvnError> {
    let revs = newest_first(revisions);
    if revs.is_empty() {
        return Err(SvnError::InvalidArguments(tr!("没有选中任何提交")));
    }
    let base = br::merge_precheck(wc).await?;
    let info = ops::info(wc).await?;
    let wc_revision = base.max_rev.max(info.revision);
    let not_updated: Vec<u64> = revs.iter().copied().filter(|r| *r > wc_revision).collect();
    let mut revisions_info = Vec::new();
    for rev in &revs {
        let entry = log_of(wc, &info.repository_root, *rev, net).await;
        revisions_info.push(rev_info_of(*rev, entry.as_ref()));
    }
    let branch_creation: Vec<u64> = revisions_info.iter().filter(|r| r.branch_creation).map(|r| r.revision).collect();
    let mut check = RevertPrecheck {
        local_changes: base.local_changes,
        conflicts: base.conflicts,
        mixed_revisions: base.mixed_revisions,
        min_rev: base.min_rev,
        max_rev: base.max_rev,
        wc_revision,
        not_updated,
        branch_creation,
        revisions: revisions_info,
        can_revert: true,
        blocked_kind: None,
        blocked_reason: None,
    };
    if let Err(error) = check_revertable(&check) {
        let (kind, reason) = match &error {
            SvnError::NotInWorkingCopy(m) => ("not_in_working_copy", m.clone()),
            SvnError::NotClean(m) => ("not_clean", m.clone()),
            SvnError::MixedRevisions(m) => ("mixed_revisions", m.clone()),
            other => ("refused", other.to_string()),
        };
        check.can_revert = false;
        check.blocked_kind = Some(kind.to_string());
        check.blocked_reason = Some(reason);
    }
    Ok(check)
}

fn rev_list_text(revs: &[u64]) -> String {
    crate::i18n::list(&revs.iter().map(|r| format!("r{r}")).collect::<Vec<_>>())
}

/// Only the conditions that do not depend on the working copy being clean (a preview is fine
/// with local changes around).
pub fn check_revisions_exist(check: &RevertPrecheck) -> Result<(), SvnError> {
    if !check.not_updated.is_empty() {
        return Err(SvnError::NotInWorkingCopy(tr!("{value} 还没更新到本地，先更新到 r{value2} 再撤销", value = rev_list_text(&check.not_updated), value2 = check.not_updated.iter().max().copied().unwrap_or(0))));
    }
    if !check.branch_creation.is_empty() {
        return Err(SvnError::Refused(tr!("{value} 是创建分支或标签的提交，不能撤销", value = rev_list_text(&check.branch_creation))));
    }
    Ok(())
}

pub fn check_revertable(check: &RevertPrecheck) -> Result<(), SvnError> {
    check_revisions_exist(check)?;
    if check.conflicts > 0 {
        return Err(SvnError::NotClean(tr!("工作副本里有 {conflicts} 个冲突，解决后才能撤销", conflicts = check.conflicts)));
    }
    if check.local_changes > 0 {
        return Err(SvnError::NotClean(tr!("工作副本有 {local_changes} 个本地改动，提交或贮藏后才能撤销", local_changes = check.local_changes)));
    }
    if check.mixed_revisions {
        return Err(SvnError::MixedRevisions(tr!("工作副本里的版本不一致（r{min_rev} 到 r{max_rev}），先更新再撤销", min_rev = check.min_rev, max_rev = check.max_rev)));
    }
    Ok(())
}

/// `svn merge [--dry-run] -c -rN,-rM <current URL> .` (newest revision first).
pub async fn revert_merge(
    wc: &str,
    source_url: &str,
    revisions: &[u64],
    dry_run: bool,
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    on_line: impl FnMut(&str),
) -> Result<ParsedMerge, SvnError> {
    let list = newest_first(revisions).iter().map(|r| format!("-{r}")).collect::<Vec<_>>().join(",");
    let mut verb = vec!["merge"];
    if dry_run {
        verb.push("--dry-run");
    }
    verb.extend(["-c", list.as_str()]);
    let source = br::peg_safe(source_url);
    let args = net.build(&verb, &[source.as_str(), "."]);
    Ok(parse_merge_output(&net.stream(&args, Some(wc), cancel, on_line).await?))
}

pub async fn revert_preview(wc: &str, revisions: &[u64], net: &NetSession) -> Result<ParsedMerge, SvnError> {
    let check = revert_precheck(wc, revisions, net).await?;
    check_revisions_exist(&check)?;
    let info = ops::info(wc).await?;
    revert_merge(wc, &info.url, revisions, true, net, None, |_| {}).await
}

/// `撤销 r4821：<说明首行>`; several commits: `撤销 r4821、r4817`, a blank line, then one
/// `r4821 <说明首行>` line each. `commits` is (revision, summary) newest first.
pub fn revert_message(commits: &[(u64, String)]) -> String {
    match commits {
        [] => String::new(),
        [(rev, summary)] if summary.is_empty() => tr!("撤销 r{rev}", rev),
        [(rev, summary)] => tr!("撤销 r{rev}：{summary}", rev, summary),
        many => {
            let head = tr!("撤销 {names}", names = crate::i18n::list(&many.iter().map(|(r, _)| format!("r{r}")).collect::<Vec<_>>()));
            let lines: Vec<String> = many
                .iter()
                .map(|(r, s)| if s.is_empty() { format!("r{r}") } else { format!("r{r} {s}") })
                .collect();
            format!("{head}\n\n{}", lines.join("\n"))
        }
    }
}

// ---- restore to a revision ----------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RestoreOptions {
    /// `normal` (the path is still there), `renamed`, `deleted` or `absent` (it did not exist
    /// yet at that revision).
    pub kind: String,
    /// `file` or `dir`, as it was at the revision.
    pub node_kind: String,
    /// The path asked about (relative to the working copy root).
    pub target: String,
    /// `renamed`: where it is now, relative to the working copy root.
    pub current_path: Option<String>,
    /// `renamed` / `deleted`: the revision that moved or removed it, and who and why.
    pub changed_rev: Option<u64>,
    pub changed_author: Option<String>,
    pub changed_message: Option<String>,
    /// Something is at `target` in the working copy now (decides whether adding it back works).
    pub exists_now: bool,
    /// The file the restore would overwrite has local changes (a directory: anything inside has).
    pub has_local_changes: bool,
    /// The working copy revision the restore starts from.
    pub base_revision: u64,
}

async fn node_at(wc: &str, url: &str, revision: u64, net: &NetSession) -> Result<Option<SvnInfo>, SvnError> {
    let target = format!("{url}@{revision}");
    let args = net.build(&["info", "--xml"], &[target.as_str()]);
    match net.run(&args, Some(wc)).await {
        Ok(xml) => Ok(Some(parse_info_xml(&xml)?)),
        Err(SvnError::CommandFailed(text)) if is_not_found(&text) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Where the node at `start` (a repository path at the old revision) went by `base`: moved
/// (`A` with copyfrom plus `D`), or removed.
struct Trace {
    /// `None`: removed; `Some(path)`: where it is now.
    now: Option<String>,
    changed_rev: Option<u64>,
    author: Option<String>,
    message: Option<String>,
}

async fn trace_forward(
    wc: &str,
    root: &str,
    start: &str,
    from_rev: u64,
    base: u64,
    net: &NetSession,
) -> Result<Trace, SvnError> {
    let mut cur = start.to_string();
    let mut moved: Option<(u64, String, String)> = None;
    if from_rev < base {
        let range = format!("{}:{base}", from_rev + 1);
        let target = br::peg_safe(root);
        let args = net.build(&["log", "--xml", "-v", "-r", range.as_str()], &[target.as_str()]);
        let entries = parse_log_xml(&net.run(&args, Some(wc)).await?)?;
        for e in entries {
            let Some(removed) =
                e.changed_paths.iter().find(|p| p.action == "D" && is_self_or_ancestor(&p.path, &cur)).map(|p| p.path.clone())
            else {
                continue;
            };
            let target = e.changed_paths.iter().find(|p| {
                matches!(p.action.as_str(), "A" | "R") && p.copyfrom_path.as_deref().is_some_and(|c| c == removed)
            });
            match target {
                Some(t) => {
                    cur = format!("{}{}", t.path, &cur[removed.len()..]);
                    moved = Some((e.revision, e.author.clone(), e.message.clone()));
                }
                None => {
                    return Ok(Trace {
                        now: None,
                        changed_rev: Some(e.revision),
                        author: Some(e.author),
                        message: Some(e.message),
                    });
                }
            }
        }
    }
    let (changed_rev, author, message) = match moved {
        Some((r, a, m)) => (Some(r), Some(a), Some(m)),
        None => (None, None, None),
    };
    Ok(Trace { now: Some(cur), changed_rev, author, message })
}

fn status_by_path(entries: &[SvnStatus], rel: &str) -> Option<SvnStatus> {
    let wanted = norm(rel);
    entries.iter().find(|e| norm(&e.path) == wanted).cloned()
}

fn dir_has_local_changes(entries: &[SvnStatus], dir: &str) -> bool {
    let dir = norm(dir);
    entries.iter().any(|e| {
        let p = norm(&e.path);
        let inside = dir == "." || dir.is_empty() || p == dir || p.starts_with(&format!("{dir}/"));
        inside && blocks_merge(e)
    })
}

/// What restoring `target` (a path relative to the working copy root, as it was at `revision`)
/// would have to deal with.
pub async fn restore_options(wc: &str, target: &str, revision: u64, net: &NetSession) -> Result<RestoreOptions, SvnError> {
    ops::check_targets(&[target.to_string()])?;
    let target = norm(target);
    let info = ops::info(wc).await?;
    let wc_path = wc_repo_path(&info);
    let base = br::revision_span(wc).await.map(|(_, max)| max.max(info.revision)).unwrap_or(info.revision);
    let old_path = repo_path_of(&wc_path, &target);
    let Some(old) = node_at(wc, &url_of(&info, &old_path), revision, net).await? else {
        return Ok(RestoreOptions {
            kind: "absent".into(),
            node_kind: String::new(),
            target,
            current_path: None,
            changed_rev: None,
            changed_author: None,
            changed_message: None,
            exists_now: Path::new(wc).join(&old_path).exists(),
            has_local_changes: false,
            base_revision: base,
        });
    };
    let node_kind = if old.node_kind == "dir" { "dir" } else { "file" }.to_string();
    let entries = ops::status(wc).await?;
    let on_disk = |rel: &str| Path::new(wc).join(rel).exists();
    let versioned_now = ops::info(&Path::new(wc).join(&target).to_string_lossy()).await.is_ok() && {
        let own = status_by_path(&entries, &target);
        !matches!(own.as_ref().map(|e| e.status_code.as_str()), Some("deleted" | "unversioned"))
    };
    let mut options = RestoreOptions {
        kind: "normal".into(),
        node_kind: node_kind.clone(),
        target: target.clone(),
        current_path: None,
        changed_rev: None,
        changed_author: None,
        changed_message: None,
        exists_now: on_disk(&target),
        has_local_changes: false,
        base_revision: base,
    };
    let mut dest = target.clone();
    if !versioned_now {
        let trace = trace_forward(wc, &info.repository_root, &old_path, revision, base, net).await?;
        let inside = |p: &str| is_self_or_ancestor(&wc_path, p) || wc_path.is_empty();
        match trace.now.filter(|p| inside(p)) {
            Some(now) if now != old_path => {
                let rel = now.strip_prefix(wc_path.as_str()).unwrap_or(&now).trim_start_matches('/').to_string();
                options.kind = "renamed".into();
                dest = rel.clone();
                options.current_path = Some(rel);
                options.changed_rev = trace.changed_rev;
                options.changed_author = trace.author;
                options.changed_message = trace.message;
            }
            Some(_) => {}
            None => {
                options.kind = "deleted".into();
                options.changed_rev = trace.changed_rev;
                options.changed_author = trace.author;
                options.changed_message = trace.message;
            }
        }
    }
    options.has_local_changes = if node_kind == "dir" {
        dir_has_local_changes(&entries, &dest)
    } else {
        status_by_path(&entries, &dest).is_some_and(|e| blocks_merge(&e))
    };
    Ok(options)
}

/// How a restore is carried out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreAction {
    /// `svn export --force URL@N dest`: the content of one file replaces the working file.
    Export { source: String, dest: String },
    /// `svn copy --parents URL@N dest`: the node comes back as a new item with its history.
    Copy { source: String, dest: String },
    /// `svn merge -r BASE:N URL@BASE dest`: a directory goes back as a whole.
    MergeDir { source: String, dest: String, base: u64 },
}

impl RestoreAction {
    pub fn dest(&self) -> &str {
        match self {
            RestoreAction::Export { dest, .. } | RestoreAction::Copy { dest, .. } | RestoreAction::MergeDir { dest, .. } => dest,
        }
    }

    /// The command as shown to the user.
    pub fn command(&self, revision: u64) -> String {
        match self {
            RestoreAction::Export { source, dest } => format!("svn export --force {source} {dest}"),
            RestoreAction::Copy { source, dest } => format!("svn copy --parents {source} {dest}"),
            RestoreAction::MergeDir { source, dest, base } => format!("svn merge -r {base}:{revision} {source} {dest}"),
        }
    }
}

/// Decide what to do. `mode` is `current` (default) or `original`; only a renamed item has a
/// choice. Refuses what cannot work (`not_found`, `target_exists`).
pub async fn plan_restore(
    wc: &str,
    target: &str,
    revision: u64,
    mode: &str,
    net: &NetSession,
) -> Result<(RestoreOptions, RestoreAction), SvnError> {
    if !matches!(mode, "" | "current" | "original") {
        return Err(SvnError::InvalidArguments(tr!("无效的恢复方式：{mode}", mode)));
    }
    let options = restore_options(wc, target, revision, net).await?;
    let info = ops::info(wc).await?;
    let wc_path = wc_repo_path(&info);
    let old_url = format!("{}@{revision}", url_of(&info, &repo_path_of(&wc_path, &options.target)));
    let is_dir = options.node_kind == "dir";
    let action = match options.kind.as_str() {
        "absent" => {
            return Err(SvnError::PathNotFound(tr!("{target} 在 r{revision} 还不存在，没有可以恢复的内容", target = options.target, revision)));
        }
        "normal" if is_dir => RestoreAction::MergeDir {
            source: url_of(&info, &repo_path_of(&wc_path, &options.target)),
            dest: options.target.clone(),
            base: options.base_revision,
        },
        "normal" => RestoreAction::Export { source: old_url, dest: options.target.clone() },
        "renamed" if mode == "original" => RestoreAction::Copy { source: old_url, dest: options.target.clone() },
        "renamed" => {
            let current = options.current_path.clone().unwrap_or_else(|| options.target.clone());
            if is_dir {
                RestoreAction::MergeDir {
                    source: url_of(&info, &repo_path_of(&wc_path, &current)),
                    dest: current,
                    base: options.base_revision,
                }
            } else {
                RestoreAction::Export { source: old_url, dest: current }
            }
        }
        _ => RestoreAction::Copy { source: old_url, dest: options.target.clone() },
    };
    if matches!(action, RestoreAction::Copy { .. }) && options.exists_now {
        let name = options.target.rsplit('/').next().unwrap_or(&options.target).to_string();
        return Err(structured(ErrorKind::TargetExists, tr!("原位置已经有一个 {name}，先改名或移走它", name)));
    }
    if let RestoreAction::MergeDir { base, .. } = &action {
        if revision >= *base {
            return Err(SvnError::Refused(tr!("整个目录只能恢复到比现在（r{base}）更旧的版本", base)));
        }
    }
    Ok((options, action))
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct RestoreRun {
    /// Files svn reported (a directory merge; empty for a single file).
    pub files: Vec<br::MergeFile>,
    pub conflicts: Vec<String>,
}

/// Carry out `action` in the working copy.
pub async fn run_restore(
    wc: &str,
    action: &RestoreAction,
    revision: u64,
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    on_line: impl FnMut(&str),
) -> Result<RestoreRun, SvnError> {
    match action {
        RestoreAction::Export { source, dest } => {
            let args = net.build(&["export", "--force"], &[source.as_str(), dest.as_str()]);
            net.stream(&args, Some(wc), cancel, on_line).await?;
            Ok(RestoreRun::default())
        }
        RestoreAction::Copy { source, dest } => {
            let args = net.build(&["copy", "--parents"], &[source.as_str(), dest.as_str()]);
            net.stream(&args, Some(wc), cancel, on_line).await?;
            Ok(RestoreRun::default())
        }
        RestoreAction::MergeDir { source, dest, base } => {
            let range = format!("{base}:{revision}");
            let from = format!("{source}@{base}");
            let args = net.build(&["merge", "-r", range.as_str()], &[from.as_str(), dest.as_str()]);
            let parsed = parse_merge_output(&net.stream(&args, Some(wc), cancel, on_line).await?);
            let conflicts = parsed.files.iter().filter(|f| f.conflict).map(|f| f.path.clone()).collect();
            Ok(RestoreRun { files: parsed.files, conflicts })
        }
    }
}

/// A directory restore needs the directory clean and at one revision.
pub async fn check_dir_restorable(wc: &str, dir: &str) -> Result<(), SvnError> {
    let entries = ops::status(wc).await?;
    let dir_n = norm(dir);
    let changed = entries
        .iter()
        .filter(|e| {
            let p = norm(&e.path);
            (dir_n.is_empty() || dir_n == "." || p == dir_n || p.starts_with(&format!("{dir_n}/"))) && blocks_merge(e)
        })
        .count();
    if changed > 0 {
        return Err(SvnError::NotClean(tr!("{dir} 里有 {changed} 个本地改动，提交或贮藏后才能恢复整个目录", dir, changed)));
    }
    let sub = if dir_n.is_empty() { None } else { Some(dir_n.as_str()) };
    let (min, max) = br::revision_span_of(wc, sub).await?;
    if min != max {
        return Err(SvnError::MixedRevisions(tr!("{dir} 里的版本不一致（r{min} 到 r{max}），先更新再恢复", dir, min, max)));
    }
    Ok(())
}

/// A conflicted file cannot be overwritten blindly.
pub fn check_file_restorable(entries: &[SvnStatus], dest: &str) -> Result<(), SvnError> {
    if status_by_path(entries, dest).is_some_and(|e| e.status_code == "conflicted" || e.conflict_kind.is_some()) {
        return Err(SvnError::HasConflicts(tr!("{dest} 有冲突没有解决，解决后才能恢复", dest)));
    }
    Ok(())
}

pub fn conflicts_in(entries: &[SvnStatus]) -> usize {
    conflict_count(entries)
}

// ---- compare ------------------------------------------------------------------------

/// The newer side of a comparison: a revision, or the working copy (`WORKING`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Revision(u64),
    Working,
}

impl<'de> Deserialize<'de> for Side {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Number(u64),
            Text(String),
        }
        match Raw::deserialize(d)? {
            Raw::Number(n) => Ok(Side::Revision(n)),
            Raw::Text(t) if t.eq_ignore_ascii_case("WORKING") => Ok(Side::Working),
            Raw::Text(t) => t.trim_start_matches('r').parse().map(Side::Revision).map_err(serde::de::Error::custom),
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CompareFile {
    /// Relative to the compared path (`.` when it is the path itself).
    pub path: String,
    /// `file` or `dir`.
    pub kind: String,
    /// `added`, `deleted`, `modified` or `none` (only properties differ).
    pub item: String,
    /// `none`, `added`, `deleted` or `modified`.
    pub props: String,
    /// Comparing with the working copy: the file has local changes on top of BASE.
    pub local_change: bool,
    /// Comparing with the working copy: the file is in conflict (its content has markers).
    pub conflicted: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CompareResult {
    pub rev_a: u64,
    /// `None` when compared with the working copy.
    pub rev_b: Option<u64>,
    /// The compared path, relative to the working copy root (`.` for all of it).
    pub target: String,
    pub files: Vec<CompareFile>,
}

pub fn parse_summarize_xml(xml: &str) -> Result<Vec<(String, String, String, String)>, SvnError> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    let mut attrs: Option<(String, String, String)> = None;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"path" => {
                let (mut item, mut props, mut kind) = (String::new(), String::new(), String::new());
                for attr in e.attributes().flatten() {
                    let value = String::from_utf8_lossy(&attr.value).to_string();
                    match attr.key.as_ref() {
                        b"item" => item = value,
                        b"props" => props = value,
                        b"kind" => kind = value,
                        _ => {}
                    }
                }
                attrs = Some((item, props, kind));
            }
            Ok(Event::Text(ref t)) => {
                if let Some((item, props, kind)) = attrs.take() {
                    let text = t.unescape().map_err(|e| SvnError::ParseError(e.to_string()))?.into_owned();
                    out.push((text, kind, item, props));
                }
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"path" => attrs = None,
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::ParseError(e.to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(out)
}

pub(crate) fn compare_base(info: &SvnInfo, target: &str) -> (String, String) {
    let t = norm(target);
    let rel = if t.is_empty() { ".".to_string() } else { t };
    let url = url_of(info, &repo_path_of(&wc_repo_path(info), &rel));
    (rel, url)
}

/// Files that differ between revision `a` and `b` (or the working copy) below `target`.
pub async fn compare(
    wc: &str,
    target: Option<&str>,
    rev_a: u64,
    rev_b: Side,
    net: &NetSession,
) -> Result<CompareResult, SvnError> {
    let info = ops::info(wc).await?;
    let (rel, url) = compare_base(&info, target.unwrap_or(""));
    if rel != "." {
        ops::check_targets(std::slice::from_ref(&rel))?;
    }
    let mut files: Vec<CompareFile> = Vec::new();
    match rev_b {
        Side::Revision(b) => {
            let old = format!("{url}@{rev_a}");
            let new = format!("{url}@{b}");
            let args = net.build(&["diff", "--summarize", "--xml", "--old", old.as_str(), "--new", new.as_str()], &[]);
            let xml = net.run(&args, Some(wc)).await?;
            for (text, kind, item, props) in parse_summarize_xml(&xml)? {
                let decoded = percent_decode(&text);
                let base = percent_decode(&url);
                let path = match decoded.strip_prefix(base.as_str()) {
                    Some(rest) if rest.trim_start_matches('/').is_empty() => ".".to_string(),
                    Some(rest) => rest.trim_start_matches('/').to_string(),
                    None => decoded,
                };
                files.push(CompareFile { path, kind, item, props, local_change: false, conflicted: false });
            }
        }
        Side::Working => {
            let a = rev_a.to_string();
            let target = normalize_diff_target(&rel);
            let args = net.build(&["diff", "--summarize", "--xml", "-r", a.as_str()], &[target.as_str()]);
            let xml = net.run(&args, Some(wc)).await?;
            let status = ops::status(wc).await?;
            for (text, kind, item, props) in parse_summarize_xml(&xml)? {
                // Paths come relative to the working copy root.
                let from_root = norm(&text);
                let path = if rel == "." {
                    if from_root.is_empty() { ".".to_string() } else { from_root.clone() }
                } else {
                    match from_root.strip_prefix(&format!("{rel}/")) {
                        Some(rest) => rest.to_string(),
                        None if from_root == rel => ".".to_string(),
                        None => from_root.clone(),
                    }
                };
                let own = status_by_path(&status, &from_root);
                files.push(CompareFile {
                    path,
                    kind,
                    item,
                    props,
                    local_change: own.as_ref().is_some_and(blocks_merge),
                    conflicted: own.as_ref().is_some_and(|e| e.status_code == "conflicted" || e.conflict_kind.is_some()),
                });
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(CompareResult {
        rev_a,
        rev_b: match rev_b {
            Side::Revision(b) => Some(b),
            Side::Working => None,
        },
        target: rel,
        files,
    })
}

/// The difference of one file between revision `a` and `b` (or the working copy).
pub async fn compare_file(wc: &str, target: &str, rev_a: u64, rev_b: Side, net: &NetSession) -> Result<DiffFile, SvnError> {
    compare_file_ext(wc, target, rev_a, rev_b, net, None).await
}

/// `compare_file` with `-x <ext>` (the whitespace / line-end options).
pub async fn compare_file_ext(
    wc: &str,
    target: &str,
    rev_a: u64,
    rev_b: Side,
    net: &NetSession,
    ext: Option<&str>,
) -> Result<DiffFile, SvnError> {
    let x: Vec<&str> = ext.map(|e| vec!["-x", e]).unwrap_or_default();
    ops::check_targets(&[target.to_string()])?;
    let info = ops::info(wc).await?;
    let (rel, url) = compare_base(&info, target);
    let output = match rev_b {
        Side::Revision(b) => {
            let old = format!("{url}@{rev_a}");
            let new = format!("{url}@{b}");
            let mut front = vec!["diff", "--internal-diff", "--force", "--old", old.as_str(), "--new", new.as_str()];
            front.extend(&x);
            let args = net.build(&front, &[]);
            net.run(&args, Some(wc)).await?
        }
        Side::Working => {
            let status = ops::status(wc).await?;
            if status_by_path(&status, &rel).is_some_and(|e| e.status_code == "conflicted" || e.conflict_kind.is_some()) {
                return Err(SvnError::HasConflicts(tr!("{rel} 有冲突，比较结果没有意义，先解决冲突", rel)));
            }
            let a = rev_a.to_string();
            let path = normalize_diff_target(&rel);
            let mut front = vec!["diff", "--internal-diff", "--force", "-r", a.as_str()];
            front.extend(&x);
            let args = net.build(&front, &[path.as_str()]);
            net.run(&args, Some(wc)).await?
        }
    };
    let mut files = parse_diff_output(&output);
    let mut result = if files.is_empty() { DiffFile::empty(&rel) } else { files.swap_remove(0) };
    result.path = rel;
    Ok(result)
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn revisions_are_sorted_newest_first_without_duplicates() {
        assert_eq!(newest_first(&[4817, 4821, 4817, 0]), vec![4821, 4817]);
    }

    #[test]
    fn revert_messages_for_one_and_many_commits() {
        assert_eq!(revert_message(&[(4821, "加筛选".into())]), "撤销 r4821：加筛选");
        assert_eq!(revert_message(&[(4821, String::new())]), "撤销 r4821");
        assert_eq!(
            revert_message(&[(4821, "加筛选".into()), (4817, "改样式".into())]),
            "撤销 r4821、r4817\n\nr4821 加筛选\nr4817 改样式"
        );
    }

    #[test]
    fn summarize_xml_is_parsed() {
        let xml = r#"<diff><paths><path item="modified" props="none" kind="file">file:///r/trunk/a.txt</path><path kind="dir" item="none" props="modified">file:///r/trunk</path></paths></diff>"#;
        let list = parse_summarize_xml(xml).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0], ("file:///r/trunk/a.txt".into(), "file".into(), "modified".into(), "none".into()));
        assert_eq!((list[1].2.as_str(), list[1].3.as_str()), ("none", "modified"));
    }

    #[test]
    fn side_accepts_numbers_and_working() {
        assert_eq!(serde_json::from_str::<Side>("12").unwrap(), Side::Revision(12));
        assert_eq!(serde_json::from_str::<Side>("\"WORKING\"").unwrap(), Side::Working);
        assert_eq!(serde_json::from_str::<Side>("\"r7\"").unwrap(), Side::Revision(7));
    }
}
