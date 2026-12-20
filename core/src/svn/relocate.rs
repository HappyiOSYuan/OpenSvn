// `svn relocate`: the server address changed. OpenSvn original code.
//
// Only the repository root is replaced; the repository itself must be the same one (same UUID).
// Nothing in the working copy files changes, so no snapshot is stored.

use std::path::Path;

use serde::Serialize;

use super::branches::peg_safe;
use super::error::CommandError;
use super::executor::SvnError;
use super::net::NetSession;
use super::operations as ops;
use super::parser::parse_info_xml;
use super::store;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RelocateOther {
    pub path: String,
    pub name: String,
    pub url: String,
    pub uuid: String,
    /// This working copy belongs to the repository the new address points to.
    pub uuid_match: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RelocateCheck {
    pub old_root: String,
    pub new_root: String,
    pub old_uuid: String,
    pub new_uuid: String,
    /// The new address is the same repository (same UUID).
    pub same_repository: bool,
    /// The working copy URL after the change.
    pub new_wc_url: String,
    /// The new address points at the place the working copy is at (only the server part differs).
    pub path_matches: bool,
    /// Other registered working copies of the same server (same old repository root).
    pub others: Vec<RelocateOther>,
    pub can_relocate: bool,
    pub reason: Option<String>,
}

fn replace_root(url: &str, old_root: &str, new_root: &str) -> String {
    let rest = url.strip_prefix(old_root.trim_end_matches('/')).unwrap_or("");
    format!("{}{rest}", new_root.trim_end_matches('/'))
}

fn same_url(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

pub async fn check(config_dir: &Path, wc: &str, new_url: &str, net: &NetSession) -> Result<RelocateCheck, SvnError> {
    let new_url = new_url.trim();
    if new_url.is_empty() || !new_url.contains("://") {
        return Err(SvnError::InvalidArguments("请输入完整的新地址（例如 https://svn.example.com/repos/project/trunk）".into()));
    }
    let current = ops::info(wc).await?;
    let target = peg_safe(new_url);
    let args = net.build(&["info", "--xml"], &[target.as_str()]);
    let new_info = parse_info_xml(&net.run(&args, Some(wc)).await?)?;
    let new_wc_url = replace_root(&current.url, &current.repository_root, &new_info.repository_root);
    let same_repository = !current.uuid.is_empty() && current.uuid == new_info.uuid;
    let path_matches = same_url(&new_wc_url, &new_info.url);
    let mut others = Vec::new();
    for workspace in store::workspaces(config_dir) {
        if workspace.path.trim_end_matches(['/', '\\']) == wc.trim_end_matches(['/', '\\']) {
            continue;
        }
        let Ok(info) = ops::info(&workspace.path).await else { continue };
        if !same_url(&info.repository_root, &current.repository_root) {
            continue;
        }
        others.push(RelocateOther {
            path: workspace.path,
            name: workspace.name,
            url: info.url,
            uuid_match: !info.uuid.is_empty() && info.uuid == new_info.uuid,
            uuid: info.uuid,
        });
    }
    let reason = if !same_repository {
        Some("新地址是另一个仓库（仓库标识不同），不能用来改地址。要换仓库请重新检出".to_string())
    } else if !path_matches {
        Some("新地址指向的位置和工作副本现在的位置不一致，只能改服务器部分，仓库里的路径要保持不变".to_string())
    } else {
        None
    };
    Ok(RelocateCheck {
        old_root: current.repository_root,
        new_root: new_info.repository_root,
        old_uuid: current.uuid,
        new_uuid: new_info.uuid,
        same_repository,
        new_wc_url,
        path_matches,
        others,
        can_relocate: reason.is_none(),
        reason,
    })
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RelocateOutcome {
    pub path: String,
    pub ok: bool,
    pub error: Option<CommandError>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RelocateResult {
    /// The working copy URL now.
    pub url: String,
    /// The working copy asked for first, then the other ones.
    pub outcomes: Vec<RelocateOutcome>,
}

async fn relocate_one(wc: &str, old_root: &str, new_root: &str, net: &NetSession) -> Result<(), SvnError> {
    let args = net.build(&["relocate"], &[old_root, new_root]);
    net.run(&args, Some(wc)).await.map(|_| ())
}

/// Change the address of `wc` and of the chosen `others`. The first working copy failing fails
/// the call; a failing other working copy is reported in its outcome.
pub async fn relocate(
    config_dir: &Path,
    wc: &str,
    new_url: &str,
    others: &[String],
    net: &NetSession,
) -> Result<RelocateResult, SvnError> {
    let checked = check(config_dir, wc, new_url, net).await?;
    if !checked.same_repository {
        return Err(SvnError::UuidMismatch(
            checked.reason.unwrap_or_else(|| "新地址是另一个仓库（仓库标识不同）".into()),
        ));
    }
    if !checked.path_matches {
        return Err(SvnError::InvalidArguments(checked.reason.unwrap_or_default()));
    }
    relocate_one(wc, &checked.old_root, &checked.new_root, net).await?;
    let mut outcomes = vec![RelocateOutcome { path: wc.to_string(), ok: true, error: None }];
    for path in others {
        let outcome = match checked.others.iter().find(|o| o.path.trim_end_matches(['/', '\\']) == path.trim_end_matches(['/', '\\'])) {
            None => Err(SvnError::InvalidArguments("这个工作副本不在同一台服务器的已登记列表里".into())),
            Some(o) if !o.uuid_match => Err(SvnError::UuidMismatch("这个工作副本属于另一个仓库（仓库标识不同），没有改".into())),
            Some(o) => relocate_one(&o.path, &checked.old_root, &checked.new_root, net).await,
        };
        outcomes.push(match outcome {
            Ok(()) => RelocateOutcome { path: path.clone(), ok: true, error: None },
            Err(e) => RelocateOutcome { path: path.clone(), ok: false, error: Some(CommandError::from(e)) },
        });
    }
    Ok(RelocateResult { url: checked.new_wc_url, outcomes })
}
