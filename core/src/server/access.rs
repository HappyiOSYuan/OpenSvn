// OpenSvn original code. What one account may do in every repository of a node, and what
// disabling an account would take away. The judging itself is `authz::effective`.

use std::collections::{BTreeSet, HashMap};

use serde::Serialize;

use super::authz::{self, Effective, Parsed, Rule, SectionIndex};
use super::env::{normalize, Env};
use super::node::NodeResult;
use super::{repos, users};
use crate::svn::error::CommandError;

/// The parts of one repository's `svnserve.conf` that decide who may do what.
#[derive(Debug, Clone)]
pub struct RepoSettings {
    pub name: String,
    /// It reads the node's shared passwd / authz file.
    pub shared_passwd: bool,
    pub shared_authz: bool,
    /// Another authz file it points at.
    own_authz: Option<std::path::PathBuf>,
    pub authz_db: Option<String>,
    pub anon_access: String,
    pub auth_access: String,
    pub sasl: bool,
}

/// Every repository's settings; each `svnserve.conf` is read once.
pub fn repo_settings(env: &Env) -> NodeResult<Vec<RepoSettings>> {
    let passwd = normalize(&env.passwd_path());
    let shared = normalize(&env.authz_path());
    Ok(repos::list_names(env)?
        .into_iter()
        .map(|name| {
            let path = env.repo_path(&name);
            let conf = repos::conf_of(env, &path);
            let file = |key: &str| conf.get(key).filter(|v| !v.is_empty()).map(|v| repos::resolve_conf_path(&path, v));
            let authz = file("authz-db");
            RepoSettings {
                shared_passwd: file("password-db").is_some_and(|p| p == passwd),
                shared_authz: authz.as_ref().is_some_and(|p| *p == shared),
                own_authz: authz.filter(|p| *p != shared),
                authz_db: conf.get("authz-db").cloned(),
                // svnserve's defaults.
                anon_access: conf.get("anon-access").cloned().unwrap_or_else(|| "read".into()),
                auth_access: conf.get("auth-access").cloned().unwrap_or_else(|| "write".into()),
                sasl: conf.get("use-sasl").is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "true" | "yes" | "on" | "1")),
                name,
            }
        })
        .collect())
}

pub fn sasl_repos(settings: &[RepoSettings]) -> Vec<String> {
    settings.iter().filter(|s| s.sasl).map(|s| s.name.clone()).collect()
}

fn rank(access: &str) -> u8 {
    match access {
        "rw" | "write" => 2,
        "r" | "read" => 1,
        _ => 0,
    }
}

fn access_of(rank: u8) -> &'static str {
    match rank {
        2 => "rw",
        1 => "r",
        _ => "",
    }
}

/// The most `svnserve.conf` lets a logged-in user do (anonymous rights need no login).
fn server_limit(s: &RepoSettings) -> u8 {
    rank(&s.auth_access).max(rank(&s.anon_access))
}

fn read_authz(env: &Env, path: &std::path::Path) -> Option<Parsed> {
    env.node.exists(path).then(|| env.read_text(path).ok()).flatten().map(|t| authz::parse(&t))
}

/// Repositories of the shared passwd whose `/` some account in `before` can write and no
/// account in `after` can.
pub fn repos_losing_every_writer(
    env: &Env,
    settings: &[RepoSettings],
    before: &[String],
    after: &[String],
) -> NodeResult<Vec<String>> {
    let shared = read_authz(env, &env.authz_path()).unwrap_or_default();
    let shared = SectionIndex::new(&shared);
    let mut lost = Vec::new();
    for s in settings.iter().filter(|s| s.shared_passwd && !s.sasl && rank(&s.auth_access) == 2) {
        let own = match &s.own_authz {
            // A file that cannot be read cannot be judged.
            Some(path) => match read_authz(env, path) {
                Some(p) => Some(p),
                None => continue,
            },
            None => None,
        };
        let own = own.as_ref().map(SectionIndex::new);
        let index = if s.shared_authz { Some(&shared) } else { own.as_ref() };
        let writes = |names: &[String]| {
            names.iter().any(|u| index.is_none_or(|i| i.effective(Some(u), &s.name, "/").access == "rw"))
        };
        if writes(before) && !writes(after) {
            lost.push(s.name.clone());
        }
    }
    Ok(lost)
}

// ------------------------------------------------------------------ one account

/// The rules that decided an access.
#[derive(Debug, Clone, Serialize)]
pub struct Source {
    /// The path of the section, e.g. `/trunk`.
    pub section_path: String,
    /// `repo` (`[name:/path]`) or `global` (`[/path]`).
    pub scope: &'static str,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PathAccess {
    pub path: String,
    /// `rw`, `r` or empty.
    pub access: String,
    pub source: Option<Source>,
    /// authz has a `[this repository:/path]` section (not only the `[/path]` every repository reads).
    pub own_section: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RepoAccess {
    pub repo: String,
    /// `authz`: judged by the shared authz file. `server_conf`: the repository does not use it,
    /// so only `auth-access` / `anon-access` are known.
    pub judged_by: &'static str,
    /// What the account may do at `/`: `rw`, `r` or empty.
    pub access: String,
    /// `mixed` (directories differ), `rw`, `r` or `none`.
    pub summary: &'static str,
    /// The rules behind `access`; none when no rule applies.
    pub source: Option<Source>,
    /// Paths with rules where the access differs from that of `/`.
    pub paths: Vec<PathAccess>,
    pub auth_access: String,
    pub anon_access: String,
    pub authz_db: Option<String>,
    /// False: it reads another passwd file, so this account may not be able to log in.
    pub uses_passwd: bool,
    /// `use-sasl`: passwd is not read, disabling changes nothing here.
    pub sasl: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserAccess {
    pub name: String,
    pub disabled: bool,
    pub repos: Vec<RepoAccess>,
}

fn source_of(e: Effective) -> Option<Source> {
    let section = e.section?;
    let (scope, path) = match section.split_once(':') {
        Some((_, path)) if !section.starts_with('/') => ("repo", path.to_string()),
        _ => ("global", section.clone()),
    };
    Some(Source { section_path: path, scope, rules: e.matched })
}

pub fn user_access(env: &Env, name: &str) -> NodeResult<UserAccess> {
    let (name, disabled) = users::find_account(env, name)?;
    let settings = repo_settings(env)?;
    let parsed = if settings.iter().any(|s| s.shared_authz) {
        let (text, _) = authz::read_current(env)?;
        let parsed = authz::parse(&text);
        // svnserve refuses everybody when the file is broken: a half-read answer would mislead.
        if !parsed.errors.is_empty() {
            return Err(CommandError::with_kind(
                crate::svn::error::ErrorKind::AuthzInvalid,
                tr!("权限文件 conf/authz 有错误，修好后才能查看个人权限"),
            ));
        }
        parsed
    } else {
        Parsed::default()
    };
    let index = SectionIndex::new(&parsed);
    let mut global: BTreeSet<&str> = BTreeSet::new();
    let mut own: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for s in &parsed.sections {
        match &s.repo {
            Some(r) => own.entry(r.as_str()).or_default().insert(s.path.as_str()),
            None => global.insert(s.path.as_str()),
        };
    }
    let repos = settings
        .into_iter()
        .map(|s| {
            let limit = server_limit(&s);
            let mut source = None;
            let mut paths = Vec::new();
            let access = if s.shared_authz {
                let root = index.effective(Some(&name), &s.name, "/");
                let access = access_of(rank(&root.access).min(limit));
                source = source_of(root);
                let mut here = global.clone();
                here.extend(own.get(s.name.as_str()).into_iter().flatten());
                for path in here.into_iter().filter(|p| *p != "/") {
                    let at = index.effective(Some(&name), &s.name, path);
                    let at_access = access_of(rank(&at.access).min(limit));
                    if at_access != access {
                        let own_section = own.get(s.name.as_str()).is_some_and(|o| o.contains(path));
                        paths.push(PathAccess { path: path.to_string(), access: at_access.into(), source: source_of(at), own_section });
                    }
                }
                access
            } else {
                access_of(limit)
            };
            let summary = match access {
                _ if !paths.is_empty() => "mixed",
                "rw" => "rw",
                "r" => "r",
                _ => "none",
            };
            RepoAccess {
                repo: s.name,
                judged_by: if s.shared_authz { "authz" } else { "server_conf" },
                access: access.into(),
                summary,
                source,
                paths,
                auth_access: s.auth_access,
                anon_access: s.anon_access,
                authz_db: s.authz_db,
                uses_passwd: s.shared_passwd,
                sasl: s.sasl,
            }
        })
        .collect();
    Ok(UserAccess { name, disabled, repos })
}
