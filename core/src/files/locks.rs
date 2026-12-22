// svn lock / unlock, and what the server says about the lock on one item.

use std::path::Path;

use serde::Serialize;

use super::list::parse_info_fields;
use super::{clean_item, walk, Ev, LockBuilder, LockData};
use crate::svn::error::{all_codes_and_warnings, kind_for_code, lock_owner_of, CommandError, ErrorKind};
use crate::svn::executor::SvnError;
use crate::svn::net::NetSession;
use crate::svn::operations::normalize_diff_target;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LockFailure {
    pub path: String,
    pub error: CommandError,
}

/// The result of a lock or unlock call: the items that worked and, per item, why the others did
/// not. When none worked the call itself fails with the first error.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LockOutcome {
    pub done: Vec<String>,
    pub failed: Vec<LockFailure>,
}

/// How the lock on an item looks from this working copy.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LockInfo {
    pub path: String,
    /// `none` (not locked), `mine` (locked, this working copy holds the token), `other` (locked
    /// by someone else; svn status `O`), `broken` (this working copy holds a token the server no
    /// longer has; `B`) or `stolen` (the server's lock is another one; `T`).
    pub state: String,
    /// The lock this working copy believes it holds.
    pub local: Option<LockData>,
    /// The lock the server has on the item.
    pub server: Option<LockData>,
}

struct StatusLocks {
    local: Option<LockData>,
    server: Option<LockData>,
}

fn parse_status_locks(xml: &str) -> Result<StatusLocks, SvnError> {
    let mut out = StatusLocks { local: None, server: None };
    let mut builder = LockBuilder::default();
    let mut side = "";
    walk(xml, |ev| match ev {
        Ev::Start { stack, name: "lock", .. } => {
            side = match stack.last().map(String::as_str) {
                Some("wc-status") => "local",
                Some("repos-status") => "server",
                _ => "",
            };
            if !side.is_empty() {
                builder.start();
            }
        }
        Ev::Text { stack: [.., parent, field], text } if parent == "lock" => builder.text(field, text),
        Ev::End { name: "lock", .. } => {
            if let Some(lock) = builder.finish() {
                match side {
                    "local" => out.local = Some(lock),
                    "server" => out.server = Some(lock),
                    _ => {}
                }
            }
        }
        _ => {}
    })?;
    Ok(out)
}

pub fn lock_state(local: Option<&LockData>, server: Option<&LockData>) -> &'static str {
    match (local, server) {
        (None, None) => "none",
        (None, Some(_)) => "other",
        (Some(_), None) => "broken",
        (Some(l), Some(s)) if l.token == s.token => "mine",
        (Some(_), Some(_)) => "stolen",
    }
}

/// The lock on `target`: the server's lock (status against the repository, then `svn info URL`
/// for the expiry) and this working copy's own token.
pub async fn lock_info(wc: &str, target: &str, net: &NetSession) -> Result<LockInfo, SvnError> {
    let rel = clean_item(target)?;
    let t = normalize_diff_target(&rel);
    let args = net.build(&["status", "-u", "--xml", "--depth", "empty"], &[t.as_str()]);
    let xml = net.run(&args, Some(wc)).await?;
    let StatusLocks { local, mut server } = parse_status_locks(&xml)?;
    if server.is_some() {
        // The expiry only shows in `svn info` of the URL.
        if let Ok(info_xml) = crate::svn::executor::execute_svn(&["info", "--xml", "--", t.as_str()], Some(wc)).await {
            if let Some(url) = parse_info_fields(&info_xml).ok().and_then(|i| i.url) {
                let args = net.build(&["info", "--xml"], &[url.as_str()]);
                if let Ok(xml) = net.run(&args, Some(wc)).await {
                    if let Some(remote) = parse_info_fields(&xml).ok().and_then(|i| i.lock) {
                        if let Some(s) = server.as_mut() {
                            if s.token == remote.token || s.token.is_empty() {
                                s.expires = remote.expires.or(s.expires.take());
                            }
                        }
                    }
                }
            }
        }
    }
    let state = lock_state(local.as_ref(), server.as_ref()).to_string();
    Ok(LockInfo { path: rel, state, local, server })
}

fn locked_by_other(path: &str, owner: Option<String>, comment: Option<String>) -> CommandError {
    let who = owner.clone().unwrap_or_else(|| tr!("别人"));
    CommandError::with_kind(ErrorKind::LockedByOther, tr!("{path} 已被 {who} 锁定", path, who))
        .with_file(|f| {
            f.owner = owner;
            f.comment = comment;
            f.target = Some(path.to_string());
        })
}

fn lock_lost(path: &str) -> CommandError {
    CommandError::with_kind(ErrorKind::LockLost, tr!("{path} 的锁已经失效（被打破、被抢走或已不存在）", path))
        .with_file(|f| f.target = Some(path.to_string()))
}

/// What a failed svn lock / unlock says, when it is one of the lock errors; None for anything
/// else (a login problem, a network failure) that has to fail the whole call.
fn classify(text: &str, path: &str) -> Option<ErrorKind> {
    for code in all_codes_and_warnings(text) {
        if let k @ (ErrorKind::LockedByOther | ErrorKind::LockLost) = kind_for_code(&code) {
            return Some(k);
        }
        if code == "E195013" || code == "W170007" {
            // "not locked in this working copy": the lock is someone else's, or gone.
            return Some(ErrorKind::LockLost);
        }
    }
    let _ = path;
    None
}

/// Turn a lock / unlock failure into the per-item error. The server is asked who holds the lock
/// and what the comment says (best effort).
async fn failure_for(wc: &str, rel: &str, text: &str, kind: ErrorKind, force_unlock: bool, net: &NetSession) -> Failure {
    let info = lock_info(wc, rel, net).await.ok();
    let parsed_owner = lock_owner_of(text);
    match (kind, info) {
        // Locking an item this working copy already holds the lock of is not a failure.
        (_, Some(i)) if i.state == "mine" => Failure::AlreadyMine,
        // svn drops a dead token even when it complains: a forced unlock has done its job.
        (ErrorKind::LockLost, Some(i)) if force_unlock && i.state == "none" => Failure::AlreadyMine,
        (_, Some(i)) if i.state == "other" || i.state == "stolen" => {
            let server = i.server;
            Failure::Error(locked_by_other(
                rel,
                server.as_ref().map(|s| s.owner.clone()).or(parsed_owner),
                server.and_then(|s| s.comment),
            ))
        }
        (ErrorKind::LockedByOther, _) => Failure::Error(locked_by_other(rel, parsed_owner, None)),
        _ => Failure::Error(lock_lost(rel)),
    }
}

enum Failure {
    AlreadyMine,
    Error(CommandError),
}

async fn run_each(
    wc: &str,
    targets: &[String],
    verb: &str,
    comment: Option<&str>,
    force: bool,
    net: &NetSession,
) -> Result<LockOutcome, SvnError> {
    if targets.is_empty() {
        return Err(SvnError::InvalidArguments(tr!("没有选中任何文件")));
    }
    let mut done = Vec::new();
    let mut failed: Vec<LockFailure> = Vec::new();
    for target in targets {
        let rel = clean_item(target)?;
        if Path::new(wc).join(&rel).is_dir() {
            failed.push(LockFailure {
                path: rel.clone(),
                error: CommandError::other(tr!("文件夹不能加锁：{rel}", rel)).with_file(|f| f.target = Some(rel.clone())),
            });
            continue;
        }
        let t = normalize_diff_target(&rel);
        let mut verb_args = vec![verb];
        if verb == "lock" {
            if let Some(c) = comment.filter(|c| !c.trim().is_empty()) {
                verb_args.extend(["-m", c]);
            }
        }
        if force {
            verb_args.push("--force");
        }
        let args = net.build(&verb_args, &[t.as_str()]);
        match net.run(&args, Some(wc)).await {
            Ok(_) => done.push(rel),
            Err(SvnError::CommandFailed(text)) => match classify(&text, &rel) {
                Some(kind) => match failure_for(wc, &rel, &text, kind, force && verb == "unlock", net).await {
                    Failure::AlreadyMine => done.push(rel),
                    Failure::Error(error) => failed.push(LockFailure { path: rel, error }),
                },
                None => return Err(SvnError::CommandFailed(text)),
            },
            Err(other) => return Err(other),
        }
    }
    if done.is_empty() {
        if let Some(first) = failed.first() {
            return Err(SvnError::Structured(Box::new(first.error.clone())));
        }
    }
    Ok(LockOutcome { done, failed })
}

/// Lock files. With `force` a lock somebody else holds is stolen. Locking changes no file
/// content, so there is no snapshot.
pub async fn lock(wc: &str, targets: &[String], comment: &str, force: bool, net: &NetSession) -> Result<LockOutcome, SvnError> {
    run_each(wc, targets, "lock", Some(comment), force, net).await
}

/// Release locks. With `force` a lock of someone else is broken, and a token the server no
/// longer knows is dropped.
pub async fn unlock(wc: &str, targets: &[String], force: bool, net: &NetSession) -> Result<LockOutcome, SvnError> {
    run_each(wc, targets, "unlock", None, force, net).await
}
