// Versioned properties of one item: set and delete, with the common values checked first.

use serde::Serialize;

use super::{clean_rel, temp_file_with};
use crate::snapshot::capture::{norm, Planned};
use crate::snapshot::protect::run_protected;
use crate::snapshot::Env;
use crate::svn::error::{CommandError, ErrorKind};
use crate::svn::executor::{execute_svn, SvnError};
use crate::svn::operations::normalize_diff_target;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PropResult {
    pub snapshot_id: Option<String>,
}

fn invalid_value(message: String, target: &str) -> SvnError {
    SvnError::Structured(Box::new(
        CommandError::with_kind(ErrorKind::InvalidValue, message).with_file(|f| f.target = Some(target.to_string())),
    ))
}

fn check_name(name: &str) -> Result<(), SvnError> {
    let mut chars = name.chars();
    let ok = chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == ':')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '.' | '-'));
    if ok {
        Ok(())
    } else {
        Err(SvnError::InvalidName(tr!("无效的属性名：{name}（只能含字母、数字、下划线、冒号、点和连字符）", name)))
    }
}

/// The values OpenSvn checks itself; everything else (svn:externals, svn:mime-type, custom
/// properties) is left to `svn propset`.
fn check_value(name: &str, value: &str, target: &str) -> Result<(), SvnError> {
    match name {
        "svn:eol-style" if !matches!(value, "native" | "LF" | "CRLF" | "CR") => Err(invalid_value(
            tr!("svn:eol-style 只能是 native、LF、CRLF 或 CR，不能是“{value}”", value),
            target,
        )),
        "svn:executable" | "svn:needs-lock" if value != "*" => {
            Err(invalid_value(tr!("{name} 的值要写成 *（星号），不能是“{value}”", name, value), target))
        }
        _ => Ok(()),
    }
}

fn planned(wc: &str, rel: &str) -> Planned {
    let is_dir = std::path::Path::new(wc).join(rel).is_dir();
    Planned {
        path: norm(rel),
        node: if is_dir { "dir" } else { "file" },
        status: "normal".into(),
        history: false,
        want_props: true,
        source: None,
        mine: false,
        conflict_kind: None,
        changelist: None,
    }
}

/// Set a property (the value goes through `-F`, so it may span lines).
pub async fn set(env: &Env, wc: &str, target: &str, name: &str, value: &str) -> Result<PropResult, SvnError> {
    // The working copy root is allowed: its svn:ignore, svn:global-ignores and svn:externals are edited here.
    let rel = clean_rel(target)?;
    check_name(name)?;
    check_value(name, value, &rel)?;
    let t = normalize_diff_target(&rel);
    let op = async {
        let temp = temp_file_with(value)?;
        let tmp = temp.path().to_string_lossy().into_owned();
        execute_svn(&["propset", name, "-F", tmp.as_str(), "--", t.as_str()], Some(wc)).await
    };
    let (_, snapshot_id) =
        run_protected(env, wc, "prop", tr!("修改属性 {name}", name), vec![planned(wc, &rel)], false, op, |_, _| true).await?;
    Ok(PropResult { snapshot_id })
}

/// Delete a property.
pub async fn delete(env: &Env, wc: &str, target: &str, name: &str) -> Result<PropResult, SvnError> {
    // The working copy root is allowed: its svn:ignore, svn:global-ignores and svn:externals are edited here.
    let rel = clean_rel(target)?;
    check_name(name)?;
    let t = normalize_diff_target(&rel);
    let op = async { execute_svn(&["propdel", name, "--", t.as_str()], Some(wc)).await };
    let (_, snapshot_id) =
        run_protected(env, wc, "prop", tr!("删除属性 {name}", name), vec![planned(wc, &rel)], false, op, |_, _| true).await?;
    Ok(PropResult { snapshot_id })
}
