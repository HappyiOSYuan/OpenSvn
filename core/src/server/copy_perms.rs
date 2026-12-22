// OpenSvn original code. Copy one repository's own rules (`[source:/path]`) to other
// repositories. `[/path]` sections already count for every repository and are left alone.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::authz::{self, Parsed, Rule, SaveOptions};
use super::env::Env;
use super::node::NodeResult;
use super::repos;
use crate::svn::error::{CommandError, ErrorKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// The target's rules become the source's.
    Replace,
    /// The source's rules are added to the target's.
    Merge,
}

/// Whose access stays when both have a rule for the same name at the same path (merge).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Prefer {
    #[default]
    Target,
    Source,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyParams {
    pub node: String,
    pub source: String,
    pub targets: Vec<String>,
    pub mode: Mode,
    #[serde(default)]
    pub prefer: Prefer,
    /// Apply only: the `base_sha256` of the preview.
    pub base_sha256: Option<String>,
    /// Apply only: agree that `replace` from a source without rules empties the targets.
    #[serde(default)]
    pub confirm_clear: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub principal: String,
    /// `added`, `modified` or `removed`.
    pub kind: &'static str,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Target {
    pub repo: String,
    /// False: its `svnserve.conf` does not point at this authz file, so the copy has no effect.
    pub uses_authz: bool,
    pub changes: Vec<Change>,
    /// Paths of the source's rules that this repository does not have.
    pub missing_paths: Vec<String>,
    /// `replace` from a source without rules: everything this repository had goes.
    pub cleared: bool,
    /// The copy leaves no account that can write its `/`.
    pub locked: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SharedSection {
    pub path: String,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CopyPreview {
    pub source: String,
    pub mode: Mode,
    pub prefer: Prefer,
    pub source_has_rules: bool,
    /// `[/path]` sections: they count for the source and the targets alike and are not copied.
    pub shared_sections: Vec<SharedSection>,
    pub targets: Vec<Target>,
    pub needs_confirm_clear: bool,
    /// Sections whose repository name differs from one of the chosen ones only in case: svn
    /// does not apply them to it.
    pub case_mismatch_sections: Vec<String>,
    pub base_sha256: String,
    pub text: String,
    #[serde(flatten)]
    pub file: authz::Preview,
}

fn invalid(message: impl Into<String>) -> CommandError {
    CommandError::with_kind(ErrorKind::InvalidValue, message)
}

/// The repository must exist under exactly this name (svn matches section names by case, while
/// the file system may not).
fn require_exact(names: &[String], name: &str) -> NodeResult<()> {
    if names.iter().any(|n| n == name) {
        return Ok(());
    }
    let close = names.iter().find(|n| n.eq_ignore_ascii_case(name));
    let hint = close.map(|n| tr!("。仓库名区分大小写，是不是 {n}？", n)).unwrap_or_default();
    Err(CommandError::with_kind(ErrorKind::NotFound, tr!("没有仓库 {name}{hint}", name, hint)))
}

/// The rules of one repository by path, in file order. Empty sections have no effect.
fn own_rules(parsed: &Parsed, repo: &str) -> Vec<(String, Vec<Rule>)> {
    let mut out: Vec<(String, Vec<Rule>)> = Vec::new();
    for s in parsed.sections.iter().filter(|s| s.repo.as_deref() == Some(repo) && !s.rules.is_empty()) {
        match out.iter_mut().find(|(p, _)| *p == s.path) {
            Some((_, rules)) => rules.extend(s.rules.iter().cloned()),
            None => out.push((s.path.clone(), s.rules.clone())),
        }
    }
    out
}

/// What a path's rules become.
fn combined(source: &[Rule], target: &[Rule], mode: Mode, prefer: Prefer) -> Vec<Rule> {
    if mode == Mode::Replace {
        return source.to_vec();
    }
    let mut out = target.to_vec();
    for r in source {
        match out.iter_mut().find(|x| x.principal == r.principal) {
            Some(x) if prefer == Prefer::Source => x.access = r.access.clone(),
            Some(_) => {}
            None => out.push(r.clone()),
        }
    }
    out
}

fn differences(path: &str, old: &[Rule], new: &[Rule]) -> Vec<Change> {
    let access = |rules: &[Rule], name: &str| rules.iter().find(|r| r.principal == name).map(|r| r.access.clone());
    let mut seen = HashSet::new();
    old.iter()
        .chain(new)
        .filter(|r| seen.insert(r.principal.as_str()))
        .filter_map(|r| {
            let (before, after) = (access(old, &r.principal), access(new, &r.principal));
            let kind = match (&before, &after) {
                (None, _) => "added",
                (_, None) => "removed",
                _ if before != after => "modified",
                _ => return None,
            };
            Some(Change { path: path.to_string(), principal: r.principal.clone(), kind, before, after })
        })
        .collect()
}

struct Built {
    text: String,
    targets: Vec<Target>,
    source_rules: Vec<(String, Vec<Rule>)>,
}

fn build(env: &Env, params: &CopyParams, current: &str, parsed: &Parsed) -> NodeResult<Built> {
    let names = repos::list_names(env)?;
    require_exact(&names, &params.source)?;
    let mut chosen: Vec<&str> = Vec::new();
    for t in &params.targets {
        require_exact(&names, t)?;
        if *t == params.source {
            return Err(invalid(tr!("目标仓库不能和来源仓库相同")));
        }
        if !chosen.contains(&t.as_str()) {
            chosen.push(t);
        }
    }
    if chosen.is_empty() {
        return Err(invalid(tr!("请至少选一个目标仓库")));
    }
    if !parsed.errors.is_empty() {
        return Err(CommandError::with_kind(ErrorKind::AuthzInvalid, tr!("权限文件 conf/authz 有错误，修好后才能复制权限")));
    }
    let source_rules = own_rules(parsed, &params.source);
    let users_of_file = repos::shared_users(env, "authz-db", &env.authz_path());
    let mut text = current.to_string();
    let mut targets = Vec::new();
    for repo in chosen {
        let old = own_rules(parsed, repo);
        let mut paths: Vec<&String> = source_rules.iter().map(|(p, _)| p).collect();
        if params.mode == Mode::Replace {
            paths.extend(old.iter().map(|(p, _)| p).filter(|p| !source_rules.iter().any(|(s, _)| s == *p)));
        }
        let of = |list: &[(String, Vec<Rule>)], path: &str| {
            list.iter().find(|(p, _)| p == path).map(|(_, r)| r.clone()).unwrap_or_default()
        };
        let mut changes = Vec::new();
        for path in paths {
            let before = of(&old, path);
            let after = combined(&of(&source_rules, path), &before, params.mode, params.prefer);
            let here = differences(path, &before, &after);
            if here.is_empty() {
                // Untouched sections keep their comments.
                continue;
            }
            changes.extend(here);
            let repo = Some(repo.to_string());
            let sections = parsed.sections.iter().filter(|s| s.repo == repo && s.path == *path).count();
            // A section written twice (svn refuses that) or one that goes: take every copy out.
            if after.is_empty() || sections > 1 {
                for _ in 0..sections {
                    text = authz::set_section(&text, &repo, path, None);
                }
            }
            if !after.is_empty() {
                text = authz::set_section(&text, &repo, path, Some(&after));
            }
        }
        let repo_path = env.repo_path(repo).to_string_lossy().into_owned();
        let missing_paths = source_rules
            .iter()
            .map(|(p, _)| p)
            .filter(|p| *p != "/")
            // `proplist` answers for files and directories alike.
            .filter(|p| !env.run_tool("svnlook", &["proplist", &repo_path, p]).is_ok_and(|o| o.success()))
            .cloned()
            .collect();
        targets.push(Target {
            uses_authz: users_of_file.iter().any(|n| n == repo),
            cleared: params.mode == Mode::Replace && source_rules.is_empty() && !old.is_empty(),
            locked: false,
            missing_paths,
            changes,
            repo: repo.to_string(),
        });
    }
    Ok(Built { text, targets, source_rules })
}

pub fn preview(env: &Env, params: &CopyParams) -> NodeResult<CopyPreview> {
    let (current, _) = authz::read_current(env)?;
    let parsed = authz::parse(&current);
    let mut built = build(env, params, &current, &parsed)?;
    let file = authz::preview(env, &built.text, None)?;
    for t in &mut built.targets {
        t.locked = file.locked_out && file.locked_repos.contains(&t.repo);
    }
    let chosen: Vec<&String> = std::iter::once(&params.source).chain(&params.targets).collect();
    let mut case_mismatch_sections: Vec<String> = parsed
        .sections
        .iter()
        .filter_map(|s| {
            let repo = s.repo.as_ref()?;
            chosen.iter().any(|c| *c != repo && c.eq_ignore_ascii_case(repo)).then(|| format!("{repo}:{}", s.path))
        })
        .collect();
    case_mismatch_sections.dedup();
    Ok(CopyPreview {
        source: params.source.clone(),
        mode: params.mode,
        prefer: params.prefer,
        source_has_rules: !built.source_rules.is_empty(),
        shared_sections: parsed
            .sections
            .iter()
            .filter(|s| s.repo.is_none() && !s.rules.is_empty())
            .map(|s| SharedSection { path: s.path.clone(), rules: s.rules.clone() })
            .collect(),
        needs_confirm_clear: built.targets.iter().any(|t| t.cleared),
        targets: built.targets,
        case_mismatch_sections,
        base_sha256: authz::sha_of(&current),
        text: built.text,
        file,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct CopyResult {
    pub sha256: String,
    /// None when nothing had to change.
    pub backup: Option<String>,
    pub targets: Vec<Target>,
}

pub fn apply(env: &Env, params: &CopyParams) -> NodeResult<CopyResult> {
    let base = params.base_sha256.as_deref().ok_or_else(|| invalid(tr!("缺少预览时的指纹，请先预览")))?;
    let (current, _) = authz::read_current(env)?;
    if authz::sha_of(&current) != base {
        return Err(CommandError::with_kind(ErrorKind::AuthzChanged, tr!("权限文件在预览之后被改过了。请重新预览，再复制。")));
    }
    let built = build(env, params, &current, &authz::parse(&current))?;
    if !params.confirm_clear && built.targets.iter().any(|t| t.cleared) {
        return Err(CommandError::with_kind(
            ErrorKind::ConfirmMismatch,
            tr!("来源仓库 {source} 没有自己的规则，替换会清空目标仓库的规则。需要另外确认。", source = params.source),
        ));
    }
    if built.text == current {
        return Ok(CopyResult { sha256: base.to_string(), backup: None, targets: built.targets });
    }
    let saved = authz::save_text(env, &built.text, SaveOptions { base_sha: Some(base), check_lockout: true })?;
    Ok(CopyResult { sha256: saved.sha256, backup: saved.backup, targets: built.targets })
}
