// Checkout depth: a working copy that has only some of a directory, excluding a directory from
// the working copy and getting it back.

use std::path::Path;

use serde::Serialize;

use crate::files::{attr_of, clean_item, clean_rel, walk, Ev};
use crate::svn::error::{CommandError, ErrorKind, ForceItem};
use crate::svn::executor::{execute_svn, CancelHandle, SvnError};
use crate::svn::net::NetSession;
use crate::svn::operations::normalize_diff_target;
use crate::svn::parser::{parse_status_xml, slashes};

pub const DEPTHS: [&str; 4] = ["empty", "files", "immediates", "infinity"];

/// A depth for checkout or for getting a directory back.
pub fn check_depth(depth: &str) -> Result<&'static str, SvnError> {
    DEPTHS
        .iter()
        .copied()
        .find(|d| *d == depth)
        .ok_or_else(|| SvnError::InvalidArguments(format!("未知的深度：{depth}（可用 empty、files、immediates、infinity）")))
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DepthResult {
    /// The depth that was set: `empty`, `files`, `immediates`, `infinity` or `exclude`.
    pub depth: String,
    /// The revision the update ended at (None when svn did not say).
    pub revision: Option<u64>,
}

/// Local changes under `rel` that excluding it would leave behind or lose (everything `svn
/// status` lists except externals and ignored items; untracked files count: they would stay).
pub async fn local_changes(wc: &str, rel: &str) -> Result<Vec<ForceItem>, SvnError> {
    let t = normalize_diff_target(rel);
    let xml = execute_svn(&["status", "--xml", "--", t.as_str()], Some(wc)).await?;
    let mut out = Vec::new();
    for e in parse_status_xml(&xml)? {
        let status = match e.status_code.as_str() {
            "external" | "ignored" => continue,
            "normal" if e.conflict_kind.is_none() && !matches!(e.prop_status.as_str(), "modified" | "conflicted") => continue,
            "normal" if e.conflict_kind.is_some() => "conflicted".to_string(),
            "normal" => "props".to_string(),
            other => other.to_string(),
        };
        out.push(ForceItem { path: e.path, status });
    }
    Ok(out)
}

/// `svn update --set-depth DEPTH TARGET`. `exclude` takes the directory out of the working copy
/// (the content stays on the server) and is refused while it has local changes
/// (`has_local_changes`, `items`). The other depths get (more of) the directory back from the
/// server: `empty` keeps only the directory, `files` its files, `immediates` its files and empty
/// subdirectories, `infinity` everything.
pub async fn set_depth(
    wc: &str,
    target: &str,
    depth: &str,
    net: &NetSession,
    cancel: Option<&CancelHandle>,
    on_line: impl FnMut(&str),
) -> Result<DepthResult, SvnError> {
    let exclude = depth == "exclude";
    let depth_arg: &str = if exclude { "exclude" } else { check_depth(depth)? };
    let rel = if exclude { clean_item(target)? } else { clean_rel(target)? };
    if !Path::new(wc).join(&rel).exists() && !exclude {
        // An excluded directory is not on disk: the working copy still knows it.
        let known = execute_svn(&["info", "--xml", "--", normalize_diff_target(&rel).as_str()], Some(wc)).await;
        if known.is_err() {
            return Err(SvnError::PathNotFound(format!("找不到 {rel}")));
        }
    }
    if exclude {
        let items = local_changes(wc, &rel).await?;
        if !items.is_empty() {
            let n = items.len();
            return Err(SvnError::Structured(Box::new(
                CommandError::with_kind(
                    ErrorKind::HasLocalChanges,
                    format!("{rel} 里有 {n} 处没有提交的改动，排除会把它从本地删掉。先提交或还原这些改动，再排除"),
                )
                .with_file(|f| {
                    f.items = items;
                    f.target = Some(rel.clone());
                }),
            )));
        }
    }
    let t = normalize_diff_target(&rel);
    let args = net.build(&["update", "--set-depth", depth_arg], &[t.as_str()]);
    let output = net.stream(&args, Some(wc), cancel, on_line).await?;
    let revision = output
        .lines()
        .find_map(|l| l.trim().strip_prefix("Updated to revision ").or_else(|| l.trim().strip_prefix("At revision ")))
        .and_then(|r| r.trim_end_matches('.').parse::<u64>().ok());
    Ok(DepthResult { depth: depth_arg.to_string(), revision })
}

/// An item of the working copy with its checkout depth (`svn info --depth immediates`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepthEntry {
    pub path: String,
    pub kind: String,
    /// `empty`, `files`, `immediates`, `infinity` or `exclude`.
    pub depth: String,
}

pub fn parse_info_depths(xml: &str) -> Result<Vec<DepthEntry>, SvnError> {
    let mut out: Vec<DepthEntry> = Vec::new();
    walk(xml, |ev| match ev {
        Ev::Start { name: "entry", attrs, .. } => out.push(DepthEntry {
            path: slashes(attr_of(attrs, "path").unwrap_or("")),
            kind: attr_of(attrs, "kind").unwrap_or("").to_string(),
            depth: String::new(),
        }),
        Ev::Text { stack, text } if stack.last().map(String::as_str) == Some("depth") => {
            if let Some(last) = out.last_mut() {
                last.depth.push_str(text);
            }
        }
        _ => {}
    })?;
    Ok(out)
}

/// The depth of the directory `dir` and of everything directly in it (excluded items included).
pub async fn immediate_depths(wc: &str, dir: &str) -> Result<Vec<DepthEntry>, SvnError> {
    let t = normalize_diff_target(dir);
    let xml = execute_svn(&["info", "--xml", "--depth", "immediates", "--", t.as_str()], Some(wc)).await?;
    parse_info_depths(&xml)
}
