// OpenSvn original code. The repositories under the node's root directory: list, create, delete.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::authz::DEFAULT_AUTHZ;
use super::env::{file_url, normalize, valid_repo_name, Env};
use super::node::NodeResult;
use super::timeutil::{format_utc, parse_svnlook_date};
use super::users::DEFAULT_PASSWD;
use crate::svn::error::{CommandError, ErrorKind};

#[derive(Debug, Clone, Serialize)]
pub struct RepoSummary {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub youngest: Option<u64>,
    /// UTC, `2026-12-19T15:02:01Z`; none while the repository has no commit.
    pub last_date: Option<String>,
    pub last_author: Option<String>,
    pub last_message: Option<String>,
    pub uuid: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RepoInfo {
    #[serde(flatten)]
    pub summary: RepoSummary,
    /// FSFS format number from `db/format` (the second line says `layout sharded N`).
    pub fs_format: Option<u32>,
    pub anon_access: Option<String>,
    pub auth_access: Option<String>,
    pub password_db: Option<String>,
    pub authz_db: Option<String>,
    pub has_hooks: Vec<String>,
}

/// A repository directory: has `format`, `db` and `conf`.
pub fn is_repo(env: &Env, path: &Path) -> bool {
    env.node.exists(&path.join("format")) && env.node.is_dir(&path.join("db")) && env.node.is_dir(&path.join("conf"))
}

pub fn require_repo(env: &Env, name: &str) -> NodeResult<PathBuf> {
    if !valid_repo_name(name) {
        return Err(CommandError::with_kind(ErrorKind::InvalidName, tr!("仓库名无效：{name}", name)));
    }
    let path = env.repo_path(name);
    if !is_repo(env, &path) {
        return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("没有仓库 {name}", name)));
    }
    Ok(path)
}

fn summarize(env: &Env, name: &str) -> RepoSummary {
    let path = env.repo_path(name);
    let p = path.to_string_lossy().into_owned();
    let look = |args: &[&str]| -> Option<String> {
        let mut full: Vec<&str> = args.to_vec();
        full.push(&p);
        let out = env.run_tool("svnlook", &full).ok()?;
        out.success().then_some(out.stdout)
    };
    let youngest = look(&["youngest"]).and_then(|t| t.trim().parse::<u64>().ok());
    let uuid = look(&["uuid"]).map(|t| t.trim().to_string());
    let (mut last_date, mut last_author, mut last_message) = (None, None, None);
    if youngest.unwrap_or(0) > 0 {
        // `svnlook info`: author, date, log size, then the log.
        if let Some(info) = look(&["info"]) {
            let mut lines = info.lines();
            let author = lines.next().unwrap_or("").trim().to_string();
            let date = lines.next().unwrap_or("");
            let _size = lines.next();
            let message = lines.collect::<Vec<_>>().join("\n").trim().to_string();
            last_author = (!author.is_empty()).then_some(author);
            last_date = parse_svnlook_date(date).map(format_utc);
            last_message = (!message.is_empty()).then_some(message);
        }
    }
    RepoSummary {
        name: name.to_string(),
        size_bytes: env.node.dir_size(&path),
        path: env.shown(&path),
        youngest,
        last_date,
        last_author,
        last_message,
        uuid,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TreeEntry {
    pub name: String,
    /// `/trunk/src`
    pub path: String,
}

fn check_tree_path(path: &str) -> NodeResult<String> {
    if path.contains(['\n', '\r']) || path.split('/').any(|c| c == "..") {
        return Err(CommandError::with_kind(ErrorKind::InvalidName, tr!("路径无效：{path}", path)));
    }
    Ok(format!("/{}", path.trim_matches('/')))
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PathKind {
    /// As it was asked for.
    pub path: String,
    /// `dir`, `file`, or none when HEAD has no such path.
    pub kind: Option<&'static str>,
}

/// The children of a folder by name: `dir` or `file`.
pub(crate) type Listing = HashMap<String, &'static str>;

/// `{U+4E2D}` back to the character: how svnlook writes what the locale cannot carry. Anything that
/// is not such an escape stays as it is.
fn unescape_name(name: &str) -> String {
    let mut out = String::new();
    let mut rest = name;
    while let Some(at) = rest.find("{U+") {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 3..];
        let decoded = tail.find('}').filter(|n| (4..=6).contains(n)).and_then(|n| {
            let hex = &tail[..n];
            let code = hex.chars().all(|c| c.is_ascii_hexdigit()).then(|| u32::from_str_radix(hex, 16).ok())??;
            Some((char::from_u32(code)?, n))
        });
        match decoded {
            Some((c, n)) => {
                out.push(c);
                rest = &tail[n + 1..];
            }
            None => {
                out.push_str("{U+");
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The output of `svnlook tree --non-recursive`: the first line is the folder itself, its children
/// are indented by one space, folders end with a slash. A `?\228` escape is a byte that cannot be
/// put back reliably: an error, so nothing is taken for missing.
pub(crate) fn parse_listing(stdout: &str) -> NodeResult<Vec<(String, &'static str)>> {
    stdout
        .lines()
        .skip(1)
        .map(|line| {
            if line.as_bytes().windows(5).any(|w| w.starts_with(b"?\\") && w[2..].iter().all(u8::is_ascii_digit)) {
                return Err(CommandError::other(tr!("svnlook 失败：{text}", text = line.trim())));
            }
            let name = line.strip_prefix(' ').unwrap_or(line);
            Ok(match name.strip_suffix('/') {
                Some(dir) => (unescape_name(dir), "dir"),
                None => (unescape_name(name), "file"),
            })
        })
        .collect()
}

/// What each of `paths` is in HEAD, in the order given. Asked for up to a thousand paths at once, so
/// folders are listed from the root down, each only once, and nothing below a missing one is asked.
/// A listing that fails is an error, never "not there".
pub fn path_kinds(env: &Env, repo: &str, paths: &[String]) -> NodeResult<Vec<PathKind>> {
    let repo_text = require_repo(env, repo)?.to_string_lossy().into_owned();
    kinds_by_listing(paths, |dir| {
        let out = env.run_tool("svnlook", &["tree", "--non-recursive", &repo_text, dir])?;
        if !out.success() {
            let text = out.failure_text();
            // E160016: a parent of `dir` is a file, so there is no such path either.
            if is_not_found(&text) || text.contains("E160016") {
                return Ok(None);
            }
            return Err(CommandError::other(tr!("svnlook 失败：{text}", text)));
        }
        Ok(Some(parse_listing(&out.stdout)?.into_iter().collect()))
    })
}

/// `list` gives the children of a folder (`/`, `/trunk`), or none when there is no such path.
pub(crate) fn kinds_by_listing(
    paths: &[String],
    mut list: impl FnMut(&str) -> NodeResult<Option<Listing>>,
) -> NodeResult<Vec<PathKind>> {
    let mut listed: HashMap<String, Listing> = HashMap::new();
    // Without a UTF-8 locale a listing can also lose accents without any escape. Before the first
    // non-ASCII name counts as missing, svnlook is asked for it by name, which fails in that case.
    let mut names_trusted = false;
    paths
        .iter()
        .map(|path| {
            let base = check_tree_path(path)?;
            let mut dir = "/".to_string();
            let mut kind = Some("dir");
            // The root is listed even when only `/` is asked, so an unreadable repository is an error.
            if !listed.contains_key(&dir) {
                let root = list(&dir)?.ok_or_else(|| CommandError::other(tr!("svnlook 失败：{text}", text = dir)))?;
                listed.insert(dir.clone(), root);
            }
            for name in base.split('/').filter(|c| !c.is_empty()) {
                if kind != Some("dir") {
                    kind = None;
                    break;
                }
                if !listed.contains_key(&dir) {
                    let children = list(&dir)?.ok_or_else(|| CommandError::other(tr!("svnlook 失败：{text}", text = dir)))?;
                    listed.insert(dir.clone(), children);
                }
                kind = listed[&dir].get(name).copied();
                let child = format!("{}/{name}", dir.trim_end_matches('/'));
                if kind.is_none() && !names_trusted && !name.is_ascii() {
                    if list(&child)?.is_some() {
                        return Err(CommandError::other(tr!("svnlook 失败：{text}", text = child)));
                    }
                    names_trusted = true;
                }
                dir = child;
            }
            Ok(PathKind { path: path.clone(), kind })
        })
        .collect()
}

fn is_not_found(text: &str) -> bool {
    text.contains("E160013") || text.contains("File not found")
}

/// The directories directly under `path` in HEAD (one level; files are left out).
pub fn tree(env: &Env, repo: &str, path: &str) -> NodeResult<Vec<TreeEntry>> {
    let repo_path = require_repo(env, repo)?;
    let base = check_tree_path(path)?;
    let repo_text = repo_path.to_string_lossy().into_owned();
    // An empty repository has no HEAD tree to list.
    let out = env.run_tool("svnlook", &["tree", "--non-recursive", &repo_text, &base])?;
    if !out.success() {
        let text = out.failure_text();
        if is_not_found(&text) {
            return Ok(vec![]);
        }
        return Err(CommandError::other(tr!("svnlook 失败：{text}", text)));
    }
    let prefix = if base == "/" { String::new() } else { base.clone() };
    let mut entries: Vec<TreeEntry> = parse_listing(&out.stdout)?
        .into_iter()
        .filter(|(name, kind)| *kind == "dir" && !name.is_empty())
        .map(|(name, _)| TreeEntry { path: format!("{prefix}/{name}"), name })
        .collect();
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

pub fn list_names(env: &Env) -> NodeResult<Vec<String>> {
    let root = env.root();
    if !env.node.is_dir(&root) {
        return Ok(vec![]);
    }
    let mut names = Vec::new();
    for e in env.node.list_dir(&root)? {
        if e.is_dir && !e.name.starts_with('.') && e.name != "conf" && is_repo(env, &root.join(&e.name)) {
            names.push(e.name);
        }
    }
    Ok(names)
}

pub fn list(env: &Env) -> NodeResult<Vec<RepoSummary>> {
    Ok(list_names(env)?.iter().map(|n| summarize(env, n)).collect())
}

/// `key = value` pairs of the active lines of an svnserve.conf.
pub fn parse_svnserve_conf(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with(';') || t.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    map
}

pub fn conf_of(env: &Env, repo_path: &Path) -> HashMap<String, String> {
    env.read_text(&repo_path.join("conf").join("svnserve.conf"))
        .map(|t| parse_svnserve_conf(&t))
        .unwrap_or_default()
}

/// A file named in a repository's `svnserve.conf`: relative names start at its `conf` directory.
pub fn resolve_conf_path(repo_path: &Path, value: &str) -> PathBuf {
    let p = Path::new(value);
    let resolved = if p.is_absolute() { p.to_path_buf() } else { repo_path.join("conf").join(p) };
    normalize(&resolved)
}

/// Repositories whose `svnserve.conf` has `key` (`password-db` / `authz-db`) pointing at `target`.
pub fn shared_users(env: &Env, key: &str, target: &Path) -> Vec<String> {
    let target = normalize(target);
    let Ok(names) = list_names(env) else { return vec![] };
    names
        .into_iter()
        .filter(|name| {
            let repo = env.repo_path(name);
            let Some(value) = conf_of(env, &repo).get(key).cloned() else { return false };
            resolve_conf_path(&repo, &value) == target
        })
        .collect()
}

pub fn info(env: &Env, name: &str) -> NodeResult<RepoInfo> {
    let path = require_repo(env, name)?;
    let conf = conf_of(env, &path);
    let fs_format = env
        .read_text(&path.join("db").join("format"))
        .ok()
        .and_then(|t| t.lines().next().and_then(|l| l.trim().parse().ok()));
    let hooks_dir = path.join("hooks");
    let has_hooks = env
        .node
        .list_dir(&hooks_dir)
        .map(|v| v.into_iter().filter(|e| !e.is_dir && !e.name.ends_with(".tmpl")).map(|e| e.name).collect())
        .unwrap_or_default();
    Ok(RepoInfo {
        summary: summarize(env, name),
        fs_format,
        anon_access: conf.get("anon-access").cloned(),
        auth_access: conf.get("auth-access").cloned(),
        password_db: conf.get("password-db").cloned(),
        authz_db: conf.get("authz-db").cloned(),
        has_hooks,
    })
}

/// The svnserve.conf of a new repository: the node's shared passwd and authz, no anonymous access.
pub fn svnserve_conf_text() -> String {
    "[general]\n\
anon-access = none\n\
auth-access = write\n\
password-db = ../../conf/passwd\n\
authz-db = ../../conf/authz\n"
        .to_string()
}

/// Create the node-level `conf/passwd` and `conf/authz` when they are missing.
pub fn ensure_node_conf(env: &Env) -> NodeResult<()> {
    env.node.mkdir_all(&env.conf_dir())?;
    if !env.node.exists(&env.passwd_path()) {
        env.node.write_atomic(&env.passwd_path(), DEFAULT_PASSWD.as_bytes())?;
        env.node.set_private(&env.passwd_path())?;
    }
    if !env.node.exists(&env.authz_path()) {
        env.node.write_atomic(&env.authz_path(), DEFAULT_AUTHZ.as_bytes())?;
    }
    Ok(())
}

/// The commit message of the standard folders, in the language of the moment the repository is made.
pub fn layout_message() -> String {
    tr!("OpenSvn：创建标准目录 trunk、branches、tags")
}

pub fn create(env: &Env, name: &str, standard_layout: bool) -> NodeResult<RepoSummary> {
    if !valid_repo_name(name) {
        return Err(CommandError::with_kind(
            ErrorKind::InvalidName,
            tr!("仓库名只能用字母、数字、- _ .，不能以 . 开头，也不能叫 conf"),
        ));
    }
    let root = env.root();
    env.node.mkdir_all(&root)?;
    // Names that differ only in case are the same directory on macOS and Windows.
    let existing = env.node.list_dir(&root)?;
    if existing.iter().any(|e| e.name.eq_ignore_ascii_case(name)) {
        return Err(CommandError::with_kind(ErrorKind::DuplicateName, tr!("已经有叫 {name} 的仓库或目录", name)));
    }
    ensure_node_conf(env)?;
    let path = env.repo_path(name);
    let p = path.to_string_lossy().into_owned();
    env.run_tool_ok("svnadmin", &["create", &p])?;
    env.node.write_atomic(&path.join("conf").join("svnserve.conf"), svnserve_conf_text().as_bytes())?;
    if standard_layout {
        let url = file_url(&path);
        let (trunk, branches, tags) = (format!("{url}/trunk"), format!("{url}/branches"), format!("{url}/tags"));
        let result = if super::tools::find(env.node.as_ref(), "svnmucc", false).is_some() {
            env.run_tool_ok(
                "svnmucc",
                &["--non-interactive", "-m", &layout_message(), "mkdir", &trunk, "mkdir", &branches, "mkdir", &tags],
            )
            .map(|_| ())
        } else {
            let svn = crate::svn::executor::configured_svn_executable();
            let args: Vec<String> = ["--non-interactive", "mkdir", "-m", &layout_message(), &trunk, &branches, &tags]
                .iter()
                .map(|s| s.to_string())
                .collect();
            let out = env.node.run(&svn, &args, None, super::node::RUN_TIMEOUT, &mut |_| {})?;
            if out.success() {
                Ok(())
            } else {
                Err(CommandError::other(tr!("svn mkdir 失败：{error}", error = out.failure_text())))
            }
        };
        if let Err(e) = result {
            // A half-made repository is worse than none.
            let _ = env.node.remove_dir_all(&path);
            return Err(e);
        }
    }
    Ok(summarize(env, name))
}

#[derive(Debug, Clone, Serialize)]
pub struct DeleteResult {
    /// The backup made first (remote nodes have no trash).
    pub backup: Option<super::backup::BackupEntry>,
}

/// Local: move the repository to the trash. Remote: there is no trash, so back it up first
/// (`backup_first`, on by default) and then remove it. `confirm` must be the repository's name.
pub fn delete(env: &Env, name: &str, confirm: &str, backup_first: bool) -> NodeResult<DeleteResult> {
    if confirm != name {
        return Err(CommandError::with_kind(ErrorKind::ConfirmMismatch, tr!("输入的仓库名和要删除的不一致，没有删除")));
    }
    let path = require_repo(env, name)?;
    let _checking = super::verify::guard_change(env, name, None, &tr!("删除"))?;
    super::dump::ensure_idle(env, name, &tr!("删除"))?;
    let _scheduled = super::cron::hold(env, name, &tr!("删除"))?;
    if env.node.is_local() {
        env.node.trash(&path)?;
        forget(env, name);
        return Ok(DeleteResult { backup: None });
    }
    let backup = if backup_first {
        // A failed backup stops here: nothing is removed.
        Some(super::backup::create(env, name, "before-delete", &|_| {})?)
    } else {
        None
    };
    env.node.remove_dir_all(&path)?;
    forget(env, name);
    Ok(DeleteResult { backup })
}

/// The note and check result of a deleted repository (the repository is gone either way).
fn forget(env: &Env, name: &str) {
    let _ = super::notes::forget(env, super::notes::Kind::Repo, name);
    let _ = super::verify::forget_repo(env, name);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svnserve_conf_parses_active_lines_only() {
        let map = parse_svnserve_conf("[general]\n# anon-access = read\nanon-access = none\n auth-access = write \npassword-db = ../../conf/passwd\n");
        assert_eq!(map.get("anon-access").map(String::as_str), Some("none"));
        assert_eq!(map.get("auth-access").map(String::as_str), Some("write"));
        assert_eq!(map.get("password-db").map(String::as_str), Some("../../conf/passwd"));
    }
}
