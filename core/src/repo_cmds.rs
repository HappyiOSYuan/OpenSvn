// RPC commands of the repository browser (see `repo/`): argument checks and forwarding. The
// methods are routed here from `rpc.rs` (`dispatch`); `repo_list` and `svn_checkout` stay there
// because they extend older methods.

use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use crate::commands::{config_dir_opt, validate_wc_path, SvnProgress};
use crate::repo::{bookmarks, browse, depth, edit, transfer, wccopy};
use crate::rpc::Ctx;
use crate::snapshot::Env as SnapshotEnv;
use crate::svn::branches;
use crate::svn::error::CommandError;
use crate::svn::executor::register_cancel;
use crate::svn::net::{Credentials, NetCall, NetSession};

fn config_dir(ctx: &Ctx) -> std::path::PathBuf {
    ctx.config_dir.clone()
}

async fn call_for(ctx: &Ctx, url: &str, credentials: &Option<Credentials>) -> NetCall {
    NetCall::for_url(config_dir_opt(ctx).as_deref(), url, credentials.as_ref()).await
}

fn progress(ctx: &Ctx, op: &'static str, line: &str, files_done: u64) {
    let _ = ctx.emit(
        "svn-progress",
        SvnProgress { op, line: line.to_string(), files_done: files_done.min(u64::from(u32::MAX)) as u32, phase: None, files_total: None },
    );
}

// ---- bookmarks -----------------------------------------------------------------------

pub async fn repo_bookmarks_list(ctx: &Ctx) -> Result<Vec<bookmarks::Bookmark>, CommandError> {
    Ok(bookmarks::list(&config_dir(ctx)).await)
}

pub async fn repo_bookmark_add(
    ctx: &Ctx,
    url: String,
    name: Option<String>,
    credentials: Option<Credentials>,
) -> Result<bookmarks::AddResult, CommandError> {
    let call = call_for(ctx, &url, &credentials).await;
    call.finish(bookmarks::add(&config_dir(ctx), &call.session, &url, name.as_deref()).await).await
}

pub async fn repo_bookmark_rename(ctx: &Ctx, id: String, name: String) -> Result<(), CommandError> {
    Ok(bookmarks::rename(&config_dir(ctx), &id, &name).await?)
}

pub async fn repo_bookmark_set_url(
    ctx: &Ctx,
    id: String,
    url: String,
    credentials: Option<Credentials>,
) -> Result<bookmarks::Bookmark, CommandError> {
    let call = call_for(ctx, &url, &credentials).await;
    call.finish(bookmarks::set_url(&config_dir(ctx), &call.session, &id, &url).await).await
}

pub async fn repo_bookmark_remove(ctx: &Ctx, id: String) -> Result<(), CommandError> {
    Ok(bookmarks::remove(&config_dir(ctx), &id).await?)
}

pub async fn repo_bookmark_hide(ctx: &Ctx, id: String, hidden: bool) -> Result<(), CommandError> {
    Ok(bookmarks::set_hidden(&config_dir(ctx), &id, hidden).await?)
}

// ---- reading -------------------------------------------------------------------------

pub async fn repo_info(ctx: &Ctx, url: String, rev: Option<u64>, credentials: Option<Credentials>) -> Result<browse::RepoInfo, CommandError> {
    let call = call_for(ctx, &url, &credentials).await;
    call.finish(browse::info(&call.session, &url, rev).await).await
}

pub async fn repo_cat(
    ctx: &Ctx,
    url: String,
    rev: Option<u64>,
    max_bytes: u64,
    credentials: Option<Credentials>,
) -> Result<browse::RepoCat, CommandError> {
    let call = call_for(ctx, &url, &credentials).await;
    call.finish(browse::cat(&call.session, &url, rev, max_bytes).await).await
}

pub async fn repo_props(ctx: &Ctx, url: String, rev: Option<u64>, credentials: Option<Credentials>) -> Result<Vec<browse::RepoProp>, CommandError> {
    let call = call_for(ctx, &url, &credentials).await;
    call.finish(browse::props(&call.session, &url, rev).await).await
}

pub async fn repo_log(
    ctx: &Ctx,
    url: String,
    rev: Option<u64>,
    limit: u32,
    before: Option<u64>,
    credentials: Option<Credentials>,
) -> Result<Vec<crate::svn::types::SvnLogEntry>, CommandError> {
    let call = call_for(ctx, &url, &credentials).await;
    call.finish(browse::log(&call.session, &url, rev, limit, before).await).await
}

pub async fn repo_blame(
    ctx: &Ctx,
    url: String,
    rev: Option<u64>,
    credentials: Option<Credentials>,
) -> Result<Vec<crate::svn::operations::BlameLine>, CommandError> {
    let call = call_for(ctx, &url, &credentials).await;
    call.finish(browse::blame(&call.session, &url, rev).await).await
}

// ---- changing the server -------------------------------------------------------------

fn forget(urls: &[String]) {
    for u in urls {
        branches::cache_forget(u);
    }
}

pub async fn repo_mkdir(ctx: &Ctx, url: String, message: String, parents: bool, credentials: Option<Credentials>) -> Result<edit::EditResult, CommandError> {
    let call = call_for(ctx, &url, &credentials).await;
    call.finish(edit::mkdir(&call.session, &url, &message, parents).await).await
}

pub async fn repo_move(
    ctx: &Ctx,
    sources: Vec<String>,
    dest: String,
    into_dir: bool,
    message: String,
    credentials: Option<Credentials>,
) -> Result<edit::EditResult, CommandError> {
    let call = call_for(ctx, &dest, &credentials).await;
    let result = call.finish(edit::mv(&call.session, &sources, &dest, into_dir, &message).await).await;
    forget(&sources);
    result
}

pub async fn repo_delete(ctx: &Ctx, urls: Vec<String>, message: String, credentials: Option<Credentials>) -> Result<edit::EditResult, CommandError> {
    let first = urls.first().cloned().unwrap_or_default();
    let call = call_for(ctx, &first, &credentials).await;
    let result = call.finish(edit::delete(&call.session, &urls, &message).await).await;
    forget(&urls);
    result
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyParams {
    pub sources: Vec<String>,
    #[serde(default)]
    pub rev: Option<u64>,
    pub dest: String,
    #[serde(default)]
    pub into_dir: Option<bool>,
    /// `copy` (default), `branch` or `tag`.
    #[serde(default)]
    pub kind: Option<String>,
    pub message: String,
    #[serde(default)]
    pub parents: Option<bool>,
    #[serde(default)]
    pub credentials: Option<Credentials>,
}

pub async fn repo_copy(ctx: &Ctx, p: CopyParams) -> Result<edit::EditResult, CommandError> {
    let call = call_for(ctx, &p.dest, &p.credentials).await;
    let kind = p.kind.as_deref().unwrap_or("copy");
    call.finish(edit::copy(&call.session, &p.sources, p.rev, &p.dest, p.into_dir.unwrap_or(false), kind, &p.message, p.parents.unwrap_or(false)).await).await
}

pub async fn repo_restore_deleted(
    ctx: &Ctx,
    url: String,
    rev: u64,
    message: Option<String>,
    credentials: Option<Credentials>,
) -> Result<edit::EditResult, CommandError> {
    let call = call_for(ctx, &url, &credentials).await;
    call.finish(edit::restore_deleted(&call.session, &url, rev, message.as_deref()).await).await
}

pub async fn repo_lock(ctx: &Ctx, url: String, comment: String, steal: bool, credentials: Option<Credentials>) -> Result<edit::LockResult, CommandError> {
    let call = call_for(ctx, &url, &credentials).await;
    call.finish(edit::lock(&call.session, &url, &comment, steal).await).await
}

pub async fn repo_unlock(ctx: &Ctx, url: String, force: bool, credentials: Option<Credentials>) -> Result<edit::LockResult, CommandError> {
    let call = call_for(ctx, &url, &credentials).await;
    call.finish(edit::unlock(&call.session, &url, force).await).await
}

// ---- depth ---------------------------------------------------------------------------

pub async fn svn_set_depth(
    ctx: &Ctx,
    path: String,
    target: String,
    depth_name: String,
    credentials: Option<Credentials>,
) -> Result<depth::DepthResult, CommandError> {
    validate_wc_path(&path)?;
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    let cancel = register_cancel("set_depth");
    let result = depth::set_depth(&path, &target, &depth_name, &call.session, Some(&cancel), |line| {
        progress(ctx, "set_depth", line, 0);
    })
    .await;
    call.finish(result).await
}

// ---- import / export -----------------------------------------------------------------

/// `url` is where the folder will go. svn applies only its own `global-ignores` to an import (the
/// folder is not a working copy, so no `svn:ignore` property is in play), so it changes nothing here.
pub async fn svn_import_preview(local: String, url: Option<String>, no_ignore: bool) -> Result<transfer::ImportPreview, CommandError> {
    let _ = url;
    let config = transfer::user_config_file();
    let result = tokio::task::spawn_blocking(move || transfer::preview(Path::new(&local), config.as_deref(), no_ignore))
        .await
        .map_err(|e| CommandError::other(e.to_string()))?;
    Ok(result?)
}

pub async fn svn_import(
    ctx: &Ctx,
    local: String,
    url: String,
    message: String,
    no_ignore: bool,
    credentials: Option<Credentials>,
) -> Result<transfer::ImportResult, CommandError> {
    let call = call_for(ctx, &url, &credentials).await;
    let cancel = register_cancel("import");
    let result = transfer::import(&call.session, &local, &url, &message, no_ignore, Some(&cancel), |line, n| {
        progress(ctx, "import", line, n);
    })
    .await;
    forget(std::slice::from_ref(&url));
    call.finish(result).await
}

pub async fn svn_export(
    ctx: &Ctx,
    url_or_path: String,
    rev: Option<u64>,
    dest: String,
    ignore_externals: bool,
    credentials: Option<Credentials>,
) -> Result<transfer::ExportResult, CommandError> {
    let call = if url_or_path.contains("://") {
        call_for(ctx, &url_or_path, &credentials).await
    } else {
        NetCall { session: NetSession::none(), url: None }
    };
    let cancel = register_cancel("export");
    let result = transfer::export(&call.session, &url_or_path, rev, &dest, ignore_externals, Some(&cancel), |line, n| {
        progress(ctx, "export", line, n);
    })
    .await;
    call.finish(result).await
}

// ---- copy inside a working copy ---------------------------------------------------------

pub async fn svn_copy_in_wc(ctx: &Ctx, path: String, from: String, to: String) -> Result<wccopy::CopyInWcResult, CommandError> {
    validate_wc_path(&path)?;
    let env = SnapshotEnv::new(config_dir(ctx));
    Ok(wccopy::copy_in_wc(&env, &path, &from, &to).await?)
}

// ---- routing ------------------------------------------------------------------------------

fn decode<T: serde::de::DeserializeOwned>(params: Value) -> Result<T, CommandError> {
    let params = if params.is_null() { serde_json::json!({}) } else { params };
    serde_json::from_value(params).map_err(|e| CommandError::other(tr!("参数无效：{e}", e)))
}

fn encode<T: serde::Serialize>(result: Result<T, CommandError>) -> Result<Value, CommandError> {
    result.and_then(|v| serde_json::to_value(v).map_err(|e| CommandError::other(e.to_string())))
}

macro_rules! args {
    ($params:expr, { $($field:ident : $ty:ty),* $(,)? }) => {{
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Args { $($field: $ty),* }
        decode::<Args>($params)
    }};
}

/// The result of `method` when it is one of the repository browser's, None otherwise.
pub async fn dispatch(ctx: &Ctx, method: &str, p: Value) -> Option<Result<Value, CommandError>> {
    type Creds = Option<Credentials>;
    macro_rules! run {
        ($a:ident = $parse:expr => $body:expr) => {
            match $parse {
                Ok($a) => encode($body.await),
                Err(e) => Err(e),
            }
        };
    }
    Some(match method {
        "repo_bookmarks_list" => encode(repo_bookmarks_list(ctx).await),
        "repo_bookmark_add" => run!(a = args!(p, { url: String, name: Option<String>, credentials: Creds }) =>
            repo_bookmark_add(ctx, a.url, a.name, a.credentials)),
        "repo_bookmark_rename" => run!(a = args!(p, { id: String, name: String }) => repo_bookmark_rename(ctx, a.id, a.name)),
        "repo_bookmark_set_url" => run!(a = args!(p, { id: String, url: String, credentials: Creds }) =>
            repo_bookmark_set_url(ctx, a.id, a.url, a.credentials)),
        "repo_bookmark_remove" => run!(a = args!(p, { id: String }) => repo_bookmark_remove(ctx, a.id)),
        "repo_bookmark_hide" => run!(a = args!(p, { id: String }) => repo_bookmark_hide(ctx, a.id, true)),
        "repo_bookmark_unhide" => run!(a = args!(p, { id: String }) => repo_bookmark_hide(ctx, a.id, false)),
        "repo_info" => run!(a = args!(p, { url: String, rev: Option<u64>, credentials: Creds }) =>
            repo_info(ctx, a.url, a.rev, a.credentials)),
        "repo_cat" => run!(a = args!(p, { url: String, rev: Option<u64>, max_bytes: u64, credentials: Creds }) =>
            repo_cat(ctx, a.url, a.rev, a.max_bytes, a.credentials)),
        "repo_props" => run!(a = args!(p, { url: String, rev: Option<u64>, credentials: Creds }) =>
            repo_props(ctx, a.url, a.rev, a.credentials)),
        "repo_log" => run!(a = args!(p, { url: String, rev: Option<u64>, limit: u32, before: Option<u64>, credentials: Creds }) =>
            repo_log(ctx, a.url, a.rev, a.limit, a.before, a.credentials)),
        "repo_blame" => run!(a = args!(p, { url: String, rev: Option<u64>, credentials: Creds }) =>
            repo_blame(ctx, a.url, a.rev, a.credentials)),
        "repo_mkdir" => run!(a = args!(p, { url: String, message: String, parents: Option<bool>, credentials: Creds }) =>
            repo_mkdir(ctx, a.url, a.message, a.parents.unwrap_or(false), a.credentials)),
        "repo_move" => run!(a = args!(p, { sources: Vec<String>, dest: String, into_dir: Option<bool>, message: String, credentials: Creds }) =>
            repo_move(ctx, a.sources, a.dest, a.into_dir.unwrap_or(false), a.message, a.credentials)),
        "repo_delete" => run!(a = args!(p, { urls: Vec<String>, message: String, credentials: Creds }) =>
            repo_delete(ctx, a.urls, a.message, a.credentials)),
        "repo_copy" => run!(a = decode::<CopyParams>(p) => repo_copy(ctx, a)),
        "repo_restore_deleted" => run!(a = args!(p, { url: String, rev: u64, message: Option<String>, credentials: Creds }) =>
            repo_restore_deleted(ctx, a.url, a.rev, a.message, a.credentials)),
        "repo_lock" => run!(a = args!(p, { url: String, comment: Option<String>, steal: Option<bool>, credentials: Creds }) =>
            repo_lock(ctx, a.url, a.comment.unwrap_or_default(), a.steal.unwrap_or(false), a.credentials)),
        "repo_unlock" => run!(a = args!(p, { url: String, force: Option<bool>, credentials: Creds }) =>
            repo_unlock(ctx, a.url, a.force.unwrap_or(false), a.credentials)),
        "svn_set_depth" => run!(a = args!(p, { path: String, target: String, depth: String, credentials: Creds }) =>
            svn_set_depth(ctx, a.path, a.target, a.depth, a.credentials)),
        "svn_import_preview" => run!(a = args!(p, { local: String, url: Option<String>, no_ignore: Option<bool> }) =>
            svn_import_preview(a.local, a.url, a.no_ignore.unwrap_or(false))),
        "svn_import" => run!(a = args!(p, { local: String, url: String, message: String, no_ignore: Option<bool>, credentials: Creds }) =>
            svn_import(ctx, a.local, a.url, a.message, a.no_ignore.unwrap_or(false), a.credentials)),
        "svn_export" => run!(a = args!(p, { url_or_path: String, rev: Option<u64>, dest: String, ignore_externals: Option<bool>, credentials: Creds }) =>
            svn_export(ctx, a.url_or_path, a.rev, a.dest, a.ignore_externals.unwrap_or(false), a.credentials)),
        "svn_copy_in_wc" => run!(a = args!(p, { path: String, from: String, to: String }) => svn_copy_in_wc(ctx, a.path, a.from, a.to)),
        _ => return None,
    })
}
