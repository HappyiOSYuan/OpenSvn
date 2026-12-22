// Changing the repository on the server: new directory, rename / move, delete, copy (also branch
// and tag), restore a deleted path, lock / unlock. Each change is one svn command and one commit.

use serde::Serialize;

use super::browse::{self, exists};
use super::{check_url, run_commit};
use crate::files::moves::check_new_name;
use crate::files::LockData;
use crate::svn::branches::{self, percent_decode, target_at, validate_name};
use crate::svn::error::{all_codes_and_warnings, kind_for_code, lock_owner_of, CommandError, ErrorKind};
use crate::svn::executor::SvnError;
use crate::svn::net::NetSession;
use crate::svn::postcommit::PostCommit;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct EditResult {
    /// The revision the change made.
    pub revision: u64,
    /// The URLs that exist afterwards because of the change (the new directory, the moved items at
    /// their new place, the copies); empty for a delete.
    pub urls: Vec<String>,
    #[serde(flatten)]
    pub post_commit: PostCommit,
}

fn last_segment(url: &str) -> String {
    percent_decode(url.trim_end_matches('/').rsplit('/').next().unwrap_or(""))
}

fn parent_url(url: &str) -> String {
    let trimmed = url.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(i) if trimmed[..i].contains("://") && !trimmed[..i].ends_with(':') && !trimmed[..i].ends_with("//") => trimmed[..i].to_string(),
        _ => trimmed.to_string(),
    }
}

/// The same address: no trailing slash, escapes decoded.
fn same_url(a: &str, b: &str) -> bool {
    percent_decode(a.trim_end_matches('/')) == percent_decode(b.trim_end_matches('/'))
}

fn inside(parent: &str, url: &str) -> bool {
    let (p, u) = (percent_decode(parent.trim_end_matches('/')), percent_decode(url.trim_end_matches('/')));
    u.strip_prefix(p.as_str()).is_some_and(|rest| rest.starts_with('/'))
}

fn refused(message: impl Into<String>) -> SvnError {
    SvnError::Refused(message.into())
}

fn target_exists(url: &str) -> SvnError {
    SvnError::Structured(Box::new(
        CommandError::with_kind(ErrorKind::TargetExists, tr!("{name} 已经存在", name = last_segment(url)))
            .with_file(|f| f.target = Some(url.to_string())),
    ))
}

/// `svn mkdir URL`. With `parents` missing parent directories are made too.
pub async fn mkdir(net: &NetSession, url: &str, message: &str, parents: bool) -> Result<EditResult, SvnError> {
    check_url(url)?;
    check_new_name(&last_segment(url))?;
    let mut verb = vec!["mkdir"];
    if parents {
        verb.push("--parents");
    }
    let (revision, post_commit) = run_commit(net, &verb, &[url.trim_end_matches('/').to_string()], message).await?;
    Ok(EditResult { revision, urls: vec![url.trim_end_matches('/').to_string()], post_commit })
}

/// `svn move` on the server. Without `into_dir` one source gets the new address `dest` (rename or
/// move to another place under a new name); with it every source goes into the directory `dest`,
/// keeping its name. History comes along (`svn move`).
pub async fn mv(net: &NetSession, sources: &[String], dest: &str, into_dir: bool, message: &str) -> Result<EditResult, SvnError> {
    move_or_copy(net, "move", sources, None, dest, into_dir, message, false, "copy").await
}

#[allow(clippy::too_many_arguments)]
async fn move_or_copy(
    net: &NetSession,
    verb: &'static str,
    sources: &[String],
    revision: Option<u64>,
    dest: &str,
    into_dir: bool,
    message: &str,
    parents: bool,
    kind: &str,
) -> Result<EditResult, SvnError> {
    if sources.is_empty() {
        return Err(SvnError::InvalidArguments(tr!("没有选中任何项目")));
    }
    check_url(dest)?;
    for s in sources {
        check_url(s)?;
        if same_url(s, dest) && !into_dir {
            return Err(refused(tr!("名字没有变化")));
        }
        if inside(s, dest) || (into_dir && same_url(s, dest)) {
            return Err(refused(tr!("不能把 {name} 放到它自己的里面", name = last_segment(s))));
        }
    }
    let dest_clean = dest.trim_end_matches('/').to_string();
    let mut result_urls = Vec::new();
    let mut targets: Vec<String> = Vec::new();
    if into_dir {
        if !exists(net, dest, None).await? {
            return Err(SvnError::PathNotFound(tr!("目标目录不存在：{name}", name = last_segment(dest))));
        }
        for s in sources {
            if same_url(&parent_url(s), dest) && verb == "move" {
                return Err(refused(tr!("{name} 已经在这个目录里了", name = last_segment(s))));
            }
            let to = branches::join_url(&dest_clean, &last_segment(s));
            if exists(net, &to, None).await? {
                return Err(target_exists(&to));
            }
            result_urls.push(to);
        }
        if sources.len() > 1 {
            let names: std::collections::HashSet<String> = sources.iter().map(|s| last_segment(s)).collect();
            if names.len() != sources.len() {
                return Err(refused(tr!("要放进同一个目录的项目里有重名的")));
            }
        }
    } else {
        if sources.len() != 1 {
            return Err(SvnError::InvalidArguments(tr!("改名或复制成新名字只能选一个项目")));
        }
        // svn would put the item inside an existing directory of that name: refuse instead.
        if exists(net, dest, None).await? {
            return Err(target_exists(dest));
        }
        result_urls.push(dest_clean.clone());
    }
    if verb == "copy" && (kind == "branch" || kind == "tag") {
        validate_name(&last_segment(&result_urls[0]))?;
    } else {
        for url in &result_urls {
            check_new_name(&last_segment(url))?;
        }
    }
    for s in sources {
        targets.push(match (verb, revision) {
            ("copy", r) => target_at(s, r),
            _ => branches::peg_safe(s.trim_end_matches('/')),
        });
    }
    targets.push(if into_dir { format!("{dest_clean}/") } else { dest_clean });
    let mut args = vec![verb];
    if parents {
        args.push("--parents");
    }
    let (revision, post_commit) = run_commit(net, &args, &targets, message).await?;
    if verb == "copy" {
        branches::cache_forget(&result_urls[0]);
    }
    Ok(EditResult { revision, urls: result_urls, post_commit })
}

/// `svn delete URL...` in one commit.
pub async fn delete(net: &NetSession, urls: &[String], message: &str) -> Result<EditResult, SvnError> {
    if urls.is_empty() {
        return Err(SvnError::InvalidArguments(tr!("没有选中任何项目")));
    }
    for u in urls {
        check_url(u)?;
    }
    let targets: Vec<String> = urls.iter().map(|u| branches::peg_safe(u.trim_end_matches('/'))).collect();
    let (revision, post_commit) = run_commit(net, &["delete"], &targets, message).await?;
    Ok(EditResult { revision, urls: Vec::new(), post_commit })
}

/// `svn copy URL[@REV]... DEST` on the server. `kind` is `copy` (any name), `branch` or `tag`
/// (the stricter branch name rules and the branch lists are refreshed). With `into_dir` the copies
/// go into the directory `dest`; otherwise `dest` is the new address of the one source.
#[allow(clippy::too_many_arguments)]
pub async fn copy(
    net: &NetSession,
    sources: &[String],
    revision: Option<u64>,
    dest: &str,
    into_dir: bool,
    kind: &str,
    message: &str,
    parents: bool,
) -> Result<EditResult, SvnError> {
    if !matches!(kind, "copy" | "branch" | "tag") {
        return Err(SvnError::InvalidArguments(tr!("未知的复制类型：{kind}", kind)));
    }
    move_or_copy(net, "copy", sources, revision, dest, into_dir, message, parents, kind).await
}

/// Bring back a path that was deleted in `deleted_rev`: `svn copy URL@(deleted_rev - 1) URL`. This
/// is a new revision; the deletion stays in the history. `message` defaults to `恢复 name`.
pub async fn restore_deleted(net: &NetSession, url: &str, deleted_rev: u64, message: Option<&str>) -> Result<EditResult, SvnError> {
    check_url(url)?;
    if deleted_rev < 2 {
        return Err(SvnError::InvalidArguments(tr!("没有更早的版本可以恢复")));
    }
    if exists(net, url, None).await? {
        return Err(target_exists(url));
    }
    let name = last_segment(url);
    let default = tr!("恢复 {name}", name);
    let message = message.filter(|m| !m.trim().is_empty()).unwrap_or(&default);
    let source = target_at(url, Some(deleted_rev - 1));
    let (revision, post_commit) = run_commit(net, &["copy"], &[source, url.trim_end_matches('/').to_string()], message).await?;
    Ok(EditResult { revision, urls: vec![url.trim_end_matches('/').to_string()], post_commit })
}

// ---- locks -------------------------------------------------------------------------

/// What the server says about the lock on a URL after a lock or unlock call.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LockResult {
    pub url: String,
    pub lock: Option<LockData>,
}

async fn lock_failure(net: &NetSession, url: &str, text: &str) -> SvnError {
    let codes = all_codes_and_warnings(text);
    let kind = codes
        .iter()
        .map(|c| if matches!(c.as_str(), "E195013" | "W170007") { ErrorKind::LockLost } else { kind_for_code(c) })
        .find(|k| matches!(k, ErrorKind::LockedByOther | ErrorKind::LockLost));
    let held = browse::info(net, url, None).await.ok().and_then(|i| i.lock);
    match (kind, held) {
        (Some(ErrorKind::LockedByOther), held) | (Some(ErrorKind::LockLost), held @ Some(_)) => {
            let owner = held.as_ref().map(|l| l.owner.clone()).or_else(|| lock_owner_of(text));
            let comment = held.and_then(|l| l.comment);
            let who = owner.clone().unwrap_or_else(|| tr!("别人"));
            SvnError::Structured(Box::new(
                CommandError::with_kind(ErrorKind::LockedByOther, tr!("{name} 已被 {who} 锁定", name = last_segment(url), who))
                    .with_file(|f| {
                        f.owner = owner;
                        f.comment = comment;
                        f.target = Some(url.to_string());
                    }),
            ))
        }
        (Some(_), None) => SvnError::Structured(Box::new(
            CommandError::with_kind(ErrorKind::LockLost, tr!("{name} 没有被锁定，或者锁已经失效", name = last_segment(url)))
                .with_file(|f| f.target = Some(url.to_string())),
        )),
        _ => SvnError::CommandFailed(text.to_string()),
    }
}

/// `svn lock URL`: lock a file on the server. A lock somebody else holds fails with
/// `locked_by_other` (`owner`, `comment`) unless `steal`.
pub async fn lock(net: &NetSession, url: &str, comment: &str, steal: bool) -> Result<LockResult, SvnError> {
    check_url(url)?;
    let target = branches::peg_safe(url.trim_end_matches('/'));
    let mut verb = vec!["lock"];
    if !comment.trim().is_empty() {
        verb.extend(["-m", comment]);
    }
    if steal {
        verb.push("--force");
    }
    let args = net.build(&verb, &[target.as_str()]);
    match net.run(&args, None).await {
        Ok(_) => {}
        Err(SvnError::CommandFailed(text)) => return Err(lock_failure(net, url, &text).await),
        Err(e) => return Err(e),
    }
    let lock = browse::info(net, url, None).await.ok().and_then(|i| i.lock);
    Ok(LockResult { url: url.to_string(), lock })
}

/// `svn unlock URL`: release a lock. With `force` a lock of someone else is broken.
pub async fn unlock(net: &NetSession, url: &str, force: bool) -> Result<LockResult, SvnError> {
    check_url(url)?;
    let target = branches::peg_safe(url.trim_end_matches('/'));
    let mut verb = vec!["unlock"];
    if force {
        verb.push("--force");
    }
    let args = net.build(&verb, &[target.as_str()]);
    match net.run(&args, None).await {
        Ok(_) => {}
        Err(SvnError::CommandFailed(text)) => return Err(lock_failure(net, url, &text).await),
        Err(e) => return Err(e),
    }
    let lock = browse::info(net, url, None).await.ok().and_then(|i| i.lock);
    Ok(LockResult { url: url.to_string(), lock })
}
