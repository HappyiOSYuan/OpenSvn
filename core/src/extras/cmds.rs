// RPC commands of the extras (image comparison, timeline, command log, terminal, quick look):
// argument checks and forwarding. Routed from `rpc.rs` (`dispatch`).

use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use super::cmdlog::{self, Filter};
use super::image::{self, ImageVersions, Source};
use super::preview::{self, FilePreview, QuickLooked};
use super::terminal::{self, Opened, TerminalList};
use super::timeline::{self, Lane, Start, TargetRaw, TimelineResult};
use crate::commands::{config_dir_opt, validate_wc_path, SvnProgress};
use crate::rpc::Ctx;
use crate::svn::branches::{is_not_found, target_at};
use crate::svn::error::CommandError;
use crate::svn::executor::{execute_svn_head, SvnError};
use crate::svn::net::{Credentials, NetCall, NetSession};
use crate::svn::operations::{self, normalize_diff_target};
use crate::svn::parser::parse_info_xml;
use crate::svn::rev_ops::compare_base;
use crate::svn::store;

fn encode<T: serde::Serialize>(result: Result<T, CommandError>) -> Result<Value, CommandError> {
    result.and_then(|v| serde_json::to_value(v).map_err(|e| CommandError::other(e.to_string())))
}

// ---- images ------------------------------------------------------------------------------------

/// The biggest file read for a picture.
const MAX_READ: usize = 512 * 1024 * 1024;

/// `svn cat` as bytes (also with a password on stdin); None when the file is not there.
async fn cat_bytes(net: &NetSession, verb: &[&str], target: &str, cwd: Option<&str>) -> Result<Option<Vec<u8>>, SvnError> {
    let args = net.build(verb, &[target]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    match execute_svn_head(&refs, cwd, net.stdin.as_deref(), MAX_READ).await {
        Ok((_, true)) => Err(SvnError::Refused(tr!("图片太大，无法比较"))),
        Ok((data, false)) => Ok(Some(data)),
        Err(SvnError::CommandFailed(text)) if is_missing(&text) => Ok(None),
        Err(e) => Err(e),
    }
}

fn is_missing(text: &str) -> bool {
    is_not_found(text) || ["E160013", "E170000", "W160013", "E200009", "E155010", "E195012"].iter().any(|c| text.contains(c))
}

async fn fetch_side(
    ctx: &Ctx,
    wc: Option<&str>,
    target: Option<&str>,
    source: &Source,
    credentials: &Option<Credentials>,
) -> Result<Option<Vec<u8>>, CommandError> {
    let need = |what: &str| CommandError::other(tr!("需要{what}", what));
    match source {
        Source::Working => {
            let (wc, target) = (wc.ok_or_else(|| need(&tr!("工作副本路径")))?, target.ok_or_else(|| need(&tr!("文件路径")))?);
            match std::fs::read(Path::new(wc).join(target)) {
                Ok(data) => Ok(Some(data)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(CommandError::other(tr!("无法读取 {target}：{e}", target, e))),
            }
        }
        Source::Base => {
            let (wc, target) = (wc.ok_or_else(|| need(&tr!("工作副本路径")))?, target.ok_or_else(|| need(&tr!("文件路径")))?);
            let t = normalize_diff_target(target);
            // BASE is local: any failure means the file has no base (a new file).
            Ok(cat_bytes(&NetSession::none(), &["cat", "-r", "BASE"], &t, Some(wc)).await.ok().flatten())
        }
        Source::Revision(rev) => {
            let (wc, target) = (wc.ok_or_else(|| need(&tr!("工作副本路径")))?, target.ok_or_else(|| need(&tr!("文件路径")))?);
            let info = operations::info(wc).await?;
            let (_, url) = compare_base(&info, target);
            let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), wc, credentials.as_ref()).await;
            let peg = target_at(&url, Some(*rev));
            let rev_text = rev.to_string();
            call.finish(cat_bytes(&call.session, &["cat", "-r", rev_text.as_str()], &peg, Some(wc)).await).await
        }
        Source::Url { url, rev } => {
            crate::repo::check_url(url).map_err(CommandError::from)?;
            let call = NetCall::for_url(config_dir_opt(ctx).as_deref(), url, credentials.as_ref()).await;
            let target = target_at(url, *rev);
            call.finish(cat_bytes(&call.session, &["cat"], &target, None).await).await
        }
    }
}

/// Both sides of an image: the picture (shrunk when very large), its size and what it really is.
/// A side that does not exist (a new image has no old side) comes back with `present: false`.
pub async fn image_versions(
    ctx: &Ctx,
    path: Option<String>,
    target: Option<String>,
    left: Source,
    right: Source,
    credentials: Option<Credentials>,
) -> Result<ImageVersions, CommandError> {
    let wc = path.filter(|p| !p.is_empty());
    if let Some(wc) = &wc {
        validate_wc_path(wc)?;
    }
    let target = target.filter(|t| !t.is_empty());
    if let Some(t) = &target {
        operations::check_targets(std::slice::from_ref(t))?;
    }
    let name_from = |s: &Source| match s {
        Source::Url { url, .. } => Some(preview::export_name(url)),
        _ => None,
    };
    let name = target
        .as_deref()
        .map(|t| t.rsplit('/').next().unwrap_or(t).to_string())
        .or_else(|| name_from(&left))
        .or_else(|| name_from(&right))
        .unwrap_or_default();
    let l = fetch_side(ctx, wc.as_deref(), target.as_deref(), &left, &credentials).await?;
    let r = fetch_side(ctx, wc.as_deref(), target.as_deref(), &right, &credentials).await?;
    tokio::task::spawn_blocking(move || image::assemble(&name, l, r)).await.map_err(|e| CommandError::other(e.to_string()))?
}

// ---- timeline ----------------------------------------------------------------------------------

fn not_found_lane(error: &SvnError) -> Option<String> {
    match error {
        SvnError::CommandFailed(t) | SvnError::PathNotFound(t) if is_missing(t) || t.contains("path not found") => {
            Some(tr!("这个路径在仓库里不存在"))
        }
        _ => None,
    }
}

/// The history of files and folders as lanes of points. `targets` are paths relative to `path` or
/// repository addresses; `limit` is per lane (200 by default); `before_rev` asks for the commits before
/// that one (see `next_*` of a lane for how to continue it).
pub async fn timeline(
    ctx: &Ctx,
    path: Option<String>,
    targets: Vec<TargetRaw>,
    limit: Option<u32>,
    before_rev: Option<u64>,
    credentials: Option<Credentials>,
) -> Result<TimelineResult, CommandError> {
    let wc = path.filter(|p| !p.is_empty());
    if let Some(wc) = &wc {
        validate_wc_path(wc)?;
    }
    if targets.is_empty() {
        return Err(CommandError::other(tr!("没有要看的文件或目录")));
    }
    let limit = limit.unwrap_or(timeline::DEFAULT_LIMIT).clamp(1, timeline::MAX_LIMIT);
    let config = config_dir_opt(ctx);
    let wc_info = match &wc {
        Some(w) if targets.iter().any(|t| t.0.url.is_none()) => Some(operations::info(w).await?),
        _ => None,
    };
    let mut lanes: Vec<Lane> = Vec::with_capacity(targets.len());
    for TargetRaw(spec) in targets {
        let label = spec.label();
        // The address, repository root, repository path and UUID of this lane.
        let (call, root, repo_path, url, uuid) = if let Some(url) = spec.url.clone() {
            crate::repo::check_url(&url).map_err(CommandError::from)?;
            let call = NetCall::for_url(config.as_deref(), &url, credentials.as_ref()).await;
            let target = target_at(&url, spec.peg);
            let args = call.session.build(&["info", "--xml"], &[target.as_str()]);
            let info = match call.session.run(&args, None).await.and_then(|x| parse_info_xml(&x)) {
                Ok(i) => Some(i),
                Err(e) if spec.root.is_some() && not_found_lane(&e).is_some() => None,
                Err(e) => {
                    if let Some(msg) = not_found_lane(&e) {
                        let mut lane = timeline::new_lane(&label, "", &url);
                        lane.error = Some(msg);
                        lanes.push(lane);
                        continue;
                    }
                    return Err(call.finish::<()>(Err(e)).await.unwrap_err());
                }
            };
            let root = spec.root.clone().or_else(|| info.as_ref().map(|i| i.repository_root.clone())).unwrap_or_default();
            let repo_path = spec
                .before_path
                .clone()
                .or_else(|| info.as_ref().and_then(|i| timeline::repo_path_of_url(&i.repository_root, &i.url)))
                .unwrap_or_default();
            let uuid = info.map(|i| i.uuid).unwrap_or_default();
            (call, root, repo_path, url, uuid)
        } else {
            let (Some(wc), Some(info)) = (wc.as_deref(), wc_info.as_ref()) else {
                return Err(CommandError::other(tr!("需要工作副本路径")));
            };
            let rel = spec.path.clone().unwrap_or_default();
            if !rel.is_empty() && rel != "." {
                operations::check_targets(std::slice::from_ref(&rel))?;
            }
            let (_, url) = compare_base(info, &rel);
            let call = NetCall::for_wc(config.as_deref(), wc, credentials.as_ref()).await;
            let repo_path = spec
                .before_path
                .clone()
                .or_else(|| timeline::repo_path_of_url(&info.repository_root, &url))
                .unwrap_or_default();
            (call, info.repository_root.clone(), repo_path, url, info.uuid.clone())
        };
        let mut lane = timeline::new_lane(&label, &repo_path, &url);
        lane.root = root.clone();
        if root.is_empty() || repo_path.is_empty() {
            lane.error = Some(tr!("无法确定这个路径在仓库里的位置"));
            lanes.push(lane);
            continue;
        }
        let cache = if uuid.is_empty() { None } else { config.as_deref().and_then(|c| timeline::cache_for(c, &uuid)) };
        let start = Start { root, repo_path, peg: spec.peg, before_rev, limit };
        let cwd = wc.as_deref();
        let mut result = timeline::read_lane(&call.session, &start, cache.as_ref(), cwd, &mut lane).await;
        // The file is gone from HEAD but the working copy still has it: read at the working copy's revision.
        if let (Err(e), None, None, Some(info)) = (&result, spec.peg, before_rev, wc_info.as_ref()) {
            if not_found_lane(e).is_some() && spec.url.is_none() {
                let again = Start { peg: Some(info.revision), ..start };
                lane.error = None;
                result = timeline::read_lane(&call.session, &again, None, cwd, &mut lane).await;
            }
        }
        match result {
            Ok(()) => {}
            Err(e) => match not_found_lane(&e) {
                Some(msg) => lane.error = Some(msg),
                None => return Err(call.finish::<()>(Err(e)).await.unwrap_err()),
            },
        }
        lanes.push(lane);
    }
    Ok(TimelineResult { lanes })
}

// ---- command log -------------------------------------------------------------------------------

pub fn cmdlog_list(filter: Filter, offset: u64, limit: u64) -> Result<cmdlog::Page, CommandError> {
    cmdlog::store_or_err()?.list(&filter, offset, limit).map_err(CommandError::other)
}

pub fn cmdlog_get(id: i64) -> Result<cmdlog::Entry, CommandError> {
    cmdlog::store_or_err()?.get(id).map_err(CommandError::other)?.ok_or_else(|| CommandError::other(tr!("这条记录已经被清理")))
}

pub fn cmdlog_note(id: i64, text: String) -> Result<(), CommandError> {
    if cmdlog::store_or_err()?.set_note(id, &text).map_err(CommandError::other)? {
        Ok(())
    } else {
        Err(CommandError::other(tr!("这条记录已经被清理")))
    }
}

pub fn cmdlog_export(filter: Filter, format: Option<String>) -> Result<String, CommandError> {
    cmdlog::store_or_err()?.export(&filter, format.as_deref().unwrap_or("text")).map_err(CommandError::other)
}

pub fn cmdlog_clear() -> Result<u64, CommandError> {
    cmdlog::store_or_err()?.clear().map_err(CommandError::other)
}

pub fn cmdlog_stats() -> Result<cmdlog::Stats, CommandError> {
    cmdlog::store_or_err()?.stats().map_err(CommandError::other)
}

// ---- terminal and quick look -------------------------------------------------------------------

pub async fn open_terminal(ctx: &Ctx, dir: String) -> Result<Opened, CommandError> {
    let setting = store::load_settings(&ctx.config_dir).terminal_app;
    terminal::open(setting, dir).await
}

pub fn terminal_list() -> TerminalList {
    terminal::list()
}

pub fn quick_look(paths: Vec<String>) -> Result<QuickLooked, CommandError> {
    preview::quick_look(paths)
}

#[derive(serde::Serialize)]
pub struct Exported {
    pub path: String,
    pub name: String,
    pub size: u64,
}

/// Export one repository file to a temporary folder (for quick look). Progress goes out as `svn-progress`
/// events with `op` = `quick_look`.
pub async fn quick_look_export(ctx: &Ctx, url: String, rev: Option<u64>, credentials: Option<Credentials>) -> Result<Exported, CommandError> {
    crate::repo::check_url(&url).map_err(CommandError::from)?;
    let call = NetCall::for_url(config_dir_opt(ctx).as_deref(), &url, credentials.as_ref()).await;
    let dir = preview::new_temp_dir()?;
    let name = preview::export_name(&url);
    let dest = dir.join(&name);
    let _ = ctx.emit(
        "svn-progress",
        SvnProgress { op: "quick_look", line: tr!("正在取 {name}", name), files_done: 0, phase: None, files_total: Some(1) },
    );
    let target = target_at(&url, rev);
    let dest_text = dest.to_string_lossy().into_owned();
    let args = {
        let mut a = vec!["export".to_string(), "--force".to_string()];
        a.extend(call.session.args.iter().cloned());
        a.push("--".into());
        a.push(target);
        a.push(dest_text);
        a
    };
    let result = call.session.stream(&args, None, None, |_| {}).await;
    call.finish(result).await?;
    let size = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
    let _ = ctx.emit(
        "svn-progress",
        SvnProgress { op: "quick_look", line: tr!("已取到 {name}", name), files_done: 1, phase: None, files_total: Some(1) },
    );
    Ok(Exported { path: dest.to_string_lossy().into_owned(), name, size })
}

pub fn preview_file(path: String, max_bytes: Option<usize>) -> Result<FilePreview, CommandError> {
    preview::preview_file(&path, max_bytes)
}

// ---- routing -----------------------------------------------------------------------------------

macro_rules! args {
    ($params:expr, { $($field:ident : $ty:ty),* $(,)? }) => {{
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Args { $($field: $ty),* }
        let params = if $params.is_null() { serde_json::json!({}) } else { $params };
        serde_json::from_value::<Args>(params).map_err(|e| CommandError::other(tr!("参数无效：{e}", e)))
    }};
}

/// The result of `method` when it is one of the extras' commands, None otherwise.
pub async fn dispatch(ctx: &Ctx, method: &str, p: Value) -> Option<Result<Value, CommandError>> {
    type Creds = Option<Credentials>;
    Some(match method {
        "image_versions" => match args!(p, { path: Option<String>, target: Option<String>, left: Source, right: Source, credentials: Creds }) {
            Ok(a) => encode(image_versions(ctx, a.path, a.target, a.left, a.right, a.credentials).await),
            Err(e) => Err(e),
        },
        "timeline" => match args!(p, { path: Option<String>, targets: Vec<TargetRaw>, limit: Option<u32>, before_rev: Option<u64>, credentials: Creds }) {
            Ok(a) => encode(timeline(ctx, a.path, a.targets, a.limit, a.before_rev, a.credentials).await),
            Err(e) => Err(e),
        },
        "cmdlog_list" => match args!(p, { filter: Option<Filter>, offset: Option<u64>, limit: Option<u64> }) {
            Ok(a) => encode(cmdlog_list(a.filter.unwrap_or_default(), a.offset.unwrap_or(0), a.limit.unwrap_or(100))),
            Err(e) => Err(e),
        },
        "cmdlog_get" => match args!(p, { id: i64 }) {
            Ok(a) => encode(cmdlog_get(a.id)),
            Err(e) => Err(e),
        },
        "cmdlog_note" => match args!(p, { id: i64, text: String }) {
            Ok(a) => encode(cmdlog_note(a.id, a.text)),
            Err(e) => Err(e),
        },
        "cmdlog_export" => match args!(p, { filter: Option<Filter>, format: Option<String> }) {
            Ok(a) => encode(cmdlog_export(a.filter.unwrap_or_default(), a.format)),
            Err(e) => Err(e),
        },
        "cmdlog_clear" => encode(cmdlog_clear()),
        "cmdlog_stats" => encode(cmdlog_stats()),
        "terminal_list" => encode(Ok(terminal_list())),
        "open_terminal" => match args!(p, { dir: String }) {
            Ok(a) => encode(open_terminal(ctx, a.dir).await),
            Err(e) => Err(e),
        },
        "quick_look" => match args!(p, { paths: Vec<String> }) {
            Ok(a) => encode(quick_look(a.paths)),
            Err(e) => Err(e),
        },
        "quick_look_export" => match args!(p, { url: String, rev: Option<u64>, credentials: Creds }) {
            Ok(a) => encode(quick_look_export(ctx, a.url, a.rev, a.credentials).await),
            Err(e) => Err(e),
        },
        "preview_file" => match args!(p, { path: String, max_bytes: Option<usize> }) {
            Ok(a) => encode(preview_file(a.path, a.max_bytes)),
            Err(e) => Err(e),
        },
        _ => return None,
    })
}
