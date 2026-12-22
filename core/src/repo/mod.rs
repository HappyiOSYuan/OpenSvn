// The repository browser: bookmarks, reading a repository URL, changing it on the server, checkout
// depth, import / export and copying inside a working copy. OpenSvn original code.
//
// svn stays the authority: every call is an ordinary svn command through the executor (with the
// login and certificate handling of `NetSession`), read as `--xml` where svn offers it. Changes
// on the server are one svn command and one commit each; nothing here writes wc.db.

pub mod bookmarks;
pub mod browse;
pub mod depth;
pub mod edit;
pub mod transfer;
pub mod wccopy;
#[cfg(test)]
mod tests;

use crate::svn::branches::is_not_found;
use crate::svn::error::{all_codes, CommandError, ErrorKind};
use crate::svn::executor::SvnError;
use crate::svn::net::NetSession;
use crate::svn::postcommit::{self, PostCommit};

/// A repository URL the caller gave: not empty, with a scheme.
pub(crate) fn check_url(url: &str) -> Result<(), SvnError> {
    if url.trim().is_empty() {
        return Err(SvnError::InvalidArguments("地址不能为空".into()));
    }
    if !url.contains("://") {
        return Err(SvnError::InvalidArguments(format!("不是仓库地址：{url}")));
    }
    Ok(())
}

/// Write the commit message to a temporary file (`-F`): newlines and quotes go through safely.
pub(crate) fn message_file(message: &str) -> Result<tempfile::NamedTempFile, SvnError> {
    if message.trim().is_empty() {
        return Err(SvnError::InvalidArguments("说明不能为空".into()));
    }
    crate::files::temp_file_with(message)
}

/// `Committed revision N.` of svn's output.
pub(crate) fn committed_revision(output: &str) -> Option<u64> {
    output
        .lines()
        .find_map(|l| l.trim().strip_prefix("Committed revision "))
        .and_then(|r| r.trim_end_matches('.').parse::<u64>().ok())
}

fn structured(kind: ErrorKind, message: String) -> SvnError {
    SvnError::Structured(Box::new(CommandError::with_kind(kind, message)))
}

/// What a failed change on the server means beyond svn's own classification: the target is
/// already there (somebody created it after the browser read the level) or a path is gone.
/// Out of date, authorization and hook refusals are classified by `error.rs` already.
pub(crate) fn map_edit_error(error: SvnError) -> SvnError {
    let SvnError::CommandFailed(text) = &error else { return error };
    let codes = all_codes(text);
    let first = text.lines().find(|l| l.contains("svn: E")).unwrap_or("").trim().to_string();
    if codes.iter().any(|c| c == "E160020") || text.contains("already exists") {
        return structured(ErrorKind::TargetExists, if first.is_empty() { text.trim().to_string() } else { first });
    }
    if is_not_found(text) && !codes.iter().any(|c| matches!(c.as_str(), "E160028" | "E155011" | "E170004")) {
        return SvnError::PathNotFound(text.clone());
    }
    error
}

/// One commit on the server: `svn <verb...> [-F message] -- targets`; returns the new revision
/// and what the post-commit hook said.
pub(crate) async fn run_commit(
    net: &NetSession,
    verb: &[&str],
    targets: &[String],
    message: &str,
) -> Result<(u64, PostCommit), SvnError> {
    let file = message_file(message)?;
    let path = file.path().to_string_lossy().into_owned();
    let mut full: Vec<&str> = verb.to_vec();
    full.extend(["--encoding", "UTF-8", "-F", path.as_str()]);
    let refs: Vec<&str> = targets.iter().map(String::as_str).collect();
    let args = net.build(&full, &refs);
    let output = net.run(&args, None).await.map_err(map_edit_error)?;
    let revision = committed_revision(&output).ok_or_else(|| SvnError::CommandFailed("svn 没有报告新版本号".into()))?;
    Ok((revision, postcommit::parse(&output)))
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding (image previews).
pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}
