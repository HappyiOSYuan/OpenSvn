// OpenSvn original code. svnserve's authz file: parse it, work out what a user may do, and
// change it safely (checks, backup, temp file, atomic replace).

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use similar::TextDiff;

use super::env::Env;
use super::node::NodeResult;
use super::repos;
use super::timeutil::{parse_stamp_local, stamp_local, unix_now};
use crate::svn::conflict::sha256_hex;
use crate::svn::error::{CommandError, ErrorKind};

/// Serializes writes to the shared passwd / authz files inside this process.
pub static CONF_LOCK: Mutex<()> = Mutex::new(());

pub const BACKUP_PREFIX: &str = "authz.bak-";
pub const BACKUPS_KEPT: usize = 20;
pub const DEFAULT_AUTHZ: &str = "[groups]\nadmins =\n\n[/]\n@admins = rw\n";

// ------------------------------------------------------------------ the parsed file

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Rule {
    /// `user`, `@group`, `&alias`, `*`, `$authenticated`, `$anonymous`, optionally `~`-negated.
    pub principal: String,
    /// `rw`, `r`, or empty for no access.
    pub access: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Section {
    pub repo: Option<String>,
    pub path: String,
    pub rules: Vec<Rule>,
    /// 1-based line of the `[...]` header.
    pub line: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    pub members: Vec<String>,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct Parsed {
    pub groups: Vec<Group>,
    pub aliases: Vec<(String, String)>,
    pub sections: Vec<Section>,
    pub errors: Vec<ParseError>,
    /// Accounts that cannot log in (disabled): the lock-out checks do not count them as writers.
    #[serde(skip)]
    pub excluded: Vec<String>,
}

enum Mode {
    None,
    Groups,
    Aliases,
    Rules(usize),
}

fn section_label(repo: &Option<String>, path: &str) -> String {
    match repo {
        Some(r) => format!("{r}:{path}"),
        None => path.to_string(),
    }
}

pub fn parse(text: &str) -> Parsed {
    let mut parsed = Parsed::default();
    let mut mode = Mode::None;
    // The last `key = value` entry, so indented continuation lines can extend it.
    let mut last: Option<(usize, String)> = None;
    for (index, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line_no = index + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if raw.starts_with([' ', '\t']) && last.is_some() && !trimmed.starts_with('[') {
            // Continuation of the previous value (a long member list).
            if let (Mode::Groups, Some((gi, _))) = (&mode, &last) {
                let more: Vec<String> =
                    trimmed.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                if let Some(g) = parsed.groups.get_mut(*gi) {
                    g.members.extend(more);
                }
            }
            continue;
        }
        last = None;
        if let Some(inner) = trimmed.strip_prefix('[') {
            let Some(name) = inner.strip_suffix(']') else {
                parsed.errors.push(ParseError { line: line_no, message: tr!("段标题缺少右方括号 ]") });
                mode = Mode::None;
                continue;
            };
            let name = name.trim();
            if name == "groups" {
                mode = Mode::Groups;
            } else if name == "aliases" {
                mode = Mode::Aliases;
            } else if let Some((repo, path)) = split_section(name) {
                if path.contains("//") || path.split('/').any(|c| c == "..") {
                    parsed.errors.push(ParseError { line: line_no, message: tr!("路径无效：{path}", path) });
                }
                parsed.sections.push(Section { repo, path, rules: vec![], line: line_no });
                mode = Mode::Rules(parsed.sections.len() - 1);
            } else {
                parsed.errors.push(ParseError {
                    line: line_no,
                    message: tr!("无法识别的段名：[{name}]（应为 [/路径] 或 [仓库:/路径]）", name),
                });
                mode = Mode::None;
            }
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            parsed.errors.push(ParseError { line: line_no, message: tr!("这一行缺少 =：{trimmed}", trimmed) });
            continue;
        };
        let (key, value) = (key.trim().to_string(), value.trim().to_string());
        if key.is_empty() {
            parsed.errors.push(ParseError { line: line_no, message: tr!("= 左边不能为空") });
            continue;
        }
        match mode {
            Mode::None => parsed.errors.push(ParseError { line: line_no, message: tr!("这一行不在任何段里") }),
            Mode::Groups => {
                if key.starts_with('@') || key.contains(char::is_whitespace) {
                    parsed.errors.push(ParseError { line: line_no, message: tr!("组名无效：{key}", key) });
                } else if parsed.groups.iter().any(|g| g.name == key) {
                    parsed.errors.push(ParseError { line: line_no, message: tr!("组 {key} 重复定义", key) });
                } else {
                    let members = value.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                    parsed.groups.push(Group { name: key, members, line: line_no });
                    last = Some((parsed.groups.len() - 1, String::new()));
                }
            }
            Mode::Aliases => parsed.aliases.push((key, value)),
            Mode::Rules(si) => {
                let access = match value.as_str() {
                    "r" | "rw" | "" => value.clone(),
                    other => {
                        parsed.errors.push(ParseError {
                            line: line_no,
                            message: tr!("权限只能是 r、rw 或留空，这里是「{other}」", other),
                        });
                        continue;
                    }
                };
                if let Some(section) = parsed.sections.get_mut(si) {
                    section.rules.push(Rule { principal: key, access });
                }
            }
        }
    }
    check_references(&mut parsed);
    parsed
}

fn split_section(name: &str) -> Option<(Option<String>, String)> {
    if name.starts_with('/') {
        return Some((None, name.to_string()));
    }
    let (repo, path) = name.split_once(":/")?;
    if repo.is_empty() || repo.contains(['[', ']', ':']) {
        return None;
    }
    Some((Some(repo.to_string()), format!("/{path}")))
}

/// A rule or group member that names a group which is not defined is an error in svn.
fn check_references(parsed: &mut Parsed) {
    let defined: BTreeSet<&str> = parsed.groups.iter().map(|g| g.name.as_str()).collect();
    let mut errors = Vec::new();
    for g in &parsed.groups {
        for m in &g.members {
            if let Some(sub) = m.strip_prefix('@') {
                if !defined.contains(sub) {
                    errors.push(ParseError { line: g.line, message: tr!("组 {name} 里引用了没有定义的组 @{sub}", name = g.name, sub) });
                }
            }
        }
    }
    for s in &parsed.sections {
        for r in &s.rules {
            let name = r.principal.trim_start_matches('~');
            if let Some(group) = name.strip_prefix('@') {
                if !defined.contains(group) {
                    errors.push(ParseError {
                        line: s.line,
                        message: tr!("[{name}] 里引用了没有定义的组 @{group}", name = section_label(&s.repo, &s.path), group),
                    });
                }
            }
        }
    }
    parsed.errors.extend(errors);
}

// ------------------------------------------------------------------ effective access

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Effective {
    /// `rw`, `r` or empty (no access).
    pub access: String,
    /// The section whose rules decided it, e.g. `/trunk` or `repo:/trunk`; none when nothing matched.
    pub section: Option<String>,
    /// The rules in that section that apply to the user.
    pub matched: Vec<Rule>,
}

fn is_member(parsed: &Parsed, group: &str, user: &str, seen: &mut Vec<String>) -> bool {
    if seen.iter().any(|g| g == group) {
        return false;
    }
    seen.push(group.to_string());
    let Some(g) = parsed.groups.iter().find(|g| g.name == group) else { return false };
    g.members.iter().any(|m| {
        if let Some(sub) = m.strip_prefix('@') {
            is_member(parsed, sub, user, seen)
        } else if let Some(alias) = m.strip_prefix('&') {
            parsed.aliases.iter().any(|(n, v)| n == alias && v == user)
        } else {
            m == user
        }
    })
}

fn principal_matches(parsed: &Parsed, principal: &str, user: Option<&str>) -> bool {
    if let Some(inner) = principal.strip_prefix('~') {
        return !principal_matches(parsed, inner, user);
    }
    match principal {
        "*" => true,
        "$authenticated" => user.is_some(),
        "$anonymous" => user.is_none(),
        p => {
            let Some(user) = user else { return false };
            if let Some(group) = p.strip_prefix('@') {
                is_member(parsed, group, user, &mut Vec::new())
            } else if let Some(alias) = p.strip_prefix('&') {
                parsed.aliases.iter().any(|(n, v)| n == alias && v == user)
            } else {
                p == user
            }
        }
    }
}

fn parent_path(path: &str) -> String {
    match path.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => path[..i].to_string(),
    }
}

fn clean_path(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for c in path.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    format!("/{}", parts.join("/"))
}

/// What `user` (None: anonymous) may do at `path` of repository `repo`, by svn's rules: the
/// closest path with any rule that applies to the user decides; in that section the
/// user's own entries, their groups' entries and `*` add up (the union).
pub fn effective(parsed: &Parsed, user: Option<&str>, repo: &str, path: &str) -> Effective {
    effective_from(parsed, |at| parsed.sections.iter().filter(|s| s.path == at).collect(), user, repo, path)
}

/// The sections of a file by their path: the same answers as `effective`, without a walk over
/// every section for every question.
pub struct SectionIndex<'a> {
    parsed: &'a Parsed,
    by_path: HashMap<&'a str, Vec<&'a Section>>,
}

impl<'a> SectionIndex<'a> {
    pub fn new(parsed: &'a Parsed) -> SectionIndex<'a> {
        let mut by_path: HashMap<&str, Vec<&Section>> = HashMap::new();
        for s in &parsed.sections {
            by_path.entry(s.path.as_str()).or_default().push(s);
        }
        SectionIndex { parsed, by_path }
    }

    pub fn effective(&self, user: Option<&str>, repo: &str, path: &str) -> Effective {
        effective_from(self.parsed, |at| self.by_path.get(at).cloned().unwrap_or_default(), user, repo, path)
    }
}

fn effective_from<'a>(
    parsed: &Parsed,
    sections_at: impl Fn(&str) -> Vec<&'a Section>,
    user: Option<&str>,
    repo: &str,
    path: &str,
) -> Effective {
    let mut current = clean_path(path);
    loop {
        let here = sections_at(&current);
        for specific in [true, false] {
            for section in &here {
                let applies = match (&section.repo, specific) {
                    (Some(r), true) => r == repo,
                    (None, false) => true,
                    _ => false,
                };
                if !applies {
                    continue;
                }
                let matched: Vec<Rule> = section
                    .rules
                    .iter()
                    .filter(|r| principal_matches(parsed, &r.principal, user))
                    .cloned()
                    .collect();
                if matched.is_empty() {
                    continue;
                }
                let access = if matched.iter().any(|r| r.access == "rw") {
                    "rw"
                } else if matched.iter().any(|r| r.access == "r") {
                    "r"
                } else {
                    ""
                };
                return Effective {
                    access: access.into(),
                    section: Some(section_label(&section.repo, &section.path)),
                    matched,
                };
            }
        }
        if current == "/" {
            return Effective { access: String::new(), section: None, matched: vec![] };
        }
        current = parent_path(&current);
    }
}

/// Every account a rule could be about, plus one that no rule names.
fn known_users(parsed: &Parsed, passwd_users: &[String]) -> BTreeSet<String> {
    let mut users: BTreeSet<String> = passwd_users.iter().cloned().collect();
    for g in &parsed.groups {
        for m in &g.members {
            if !m.starts_with('@') && !m.starts_with('&') {
                users.insert(m.clone());
            }
        }
    }
    for s in &parsed.sections {
        for r in &s.rules {
            let p = r.principal.trim_start_matches('~');
            if !p.starts_with(['@', '&', '$', '*']) {
                users.insert(p.to_string());
            }
        }
    }
    // Somebody who is in no group and has no entry of their own: only `*` and
    // `$authenticated` rules reach them.
    users.insert("\u{1}anybody".into());
    for name in &parsed.excluded {
        users.remove(name);
    }
    users
}

/// True when no account can write anywhere: everybody would be locked out of every commit.
pub fn nobody_writes(parsed: &Parsed, passwd_users: &[String]) -> bool {
    let users = known_users(parsed, passwd_users);
    !parsed.sections.iter().any(|s| {
        let repo = s.repo.clone().unwrap_or_default();
        users.iter().any(|u| effective(parsed, Some(u), &repo, &s.path).access == "rw")
    })
}

/// The repositories whose `/` no account can write: each of `repos`, and as `""` a repository
/// that has no section of its own yet (a new one).
pub fn locked_repos(parsed: &Parsed, passwd_users: &[String], repos: &[String]) -> Vec<String> {
    let users = known_users(parsed, passwd_users);
    repos
        .iter()
        .map(String::as_str)
        .chain([""])
        .filter(|repo| !users.iter().any(|u| effective(parsed, Some(u), repo, "/").access == "rw"))
        .map(str::to_string)
        .collect()
}

pub fn locked_out(parsed: &Parsed, passwd_users: &[String], repos: &[String]) -> bool {
    !locked_repos(parsed, passwd_users, repos).is_empty()
}

/// Whether replacing `current` by `new` locks somebody out: nobody can write anywhere, or a `/`
/// that had a writer loses the last one. A `/` that was read-only before does not block a save.
pub fn locks_more(current: &Parsed, new: &Parsed, passwd_users: &[String], repos: &[String]) -> bool {
    let before = locked_repos(current, passwd_users, repos);
    nobody_writes(new, passwd_users) || locked_repos(new, passwd_users, repos).iter().any(|r| !before.contains(r))
}

// ------------------------------------------------------------------ text edits (keep comments)

fn header_matches(line: &str, repo: &Option<String>, path: &str) -> bool {
    let t = line.trim();
    t.strip_prefix('[')
        .and_then(|i| i.strip_suffix(']'))
        .map(|name| split_section(name.trim()) == Some((repo.clone(), path.to_string())))
        .unwrap_or(false)
}

fn is_header(line: &str) -> bool {
    line.trim().starts_with('[')
}

/// Replace (or add, or with `None` remove) the section `[repo:path]`.
pub fn set_section(text: &str, repo: &Option<String>, path: &str, rules: Option<&[Rule]>) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.iter().position(|l| header_matches(l, repo, path));
    let body = |rules: &[Rule]| -> Vec<String> {
        let mut out = vec![format!("[{}]", section_label(repo, path))];
        out.extend(rules.iter().map(|r| format!("{} = {}", r.principal, r.access)));
        out
    };
    let mut out: Vec<String> = Vec::new();
    match start {
        Some(start) => {
            let mut end = start + 1;
            while end < lines.len() && !is_header(lines[end]) {
                end += 1;
            }
            // Keep the blank lines before the next section out of the replaced block.
            let mut block_end = end;
            while block_end > start + 1 && lines[block_end - 1].trim().is_empty() {
                block_end -= 1;
            }
            out.extend(lines[..start].iter().map(|s| s.to_string()));
            match rules {
                Some(rules) => {
                    out.extend(body(rules));
                    out.extend(lines[block_end..].iter().map(|s| s.to_string()));
                }
                None => {
                    out.extend(lines[end..].iter().map(|s| s.to_string()));
                    while end >= lines.len() && out.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
                        out.pop();
                    }
                }
            }
        }
        None => {
            out.extend(lines.iter().map(|s| s.to_string()));
            if let Some(rules) = rules {
                if out.last().map(|l| !l.trim().is_empty()).unwrap_or(false) {
                    out.push(String::new());
                }
                out.extend(body(rules));
            }
        }
    }
    finish(out)
}

fn finish(lines: Vec<String>) -> String {
    let mut text = lines.join("\n");
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

/// Set a group's members (`None` removes the group), in the `[groups]` section.
pub fn set_group(text: &str, name: &str, members: Option<&[String]>) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let groups_at = lines.iter().position(|l| l.trim() == "[groups]");
    let new_line = members.map(|m| format!("{name} = {}", m.join(", ")));
    let Some(gs) = groups_at else {
        let Some(new_line) = new_line else { return text.to_string() };
        let mut out = vec!["[groups]".to_string(), new_line, String::new()];
        out.extend(lines.iter().map(|s| s.to_string()));
        return finish(out);
    };
    let mut end = gs + 1;
    while end < lines.len() && !is_header(lines[end]) {
        end += 1;
    }
    // The entry of this group inside the section, with its continuation lines.
    let mut found: Option<(usize, usize)> = None;
    let mut i = gs + 1;
    while i < end {
        let l = lines[i];
        let key = l.split_once('=').map(|(k, _)| k.trim());
        if !l.starts_with([' ', '\t']) && key == Some(name) {
            let mut stop = i + 1;
            while stop < end && lines[stop].starts_with([' ', '\t']) && !lines[stop].trim().is_empty() {
                stop += 1;
            }
            found = Some((i, stop));
            break;
        }
        i += 1;
    }
    let mut out: Vec<String> = lines[..=gs].iter().map(|s| s.to_string()).collect();
    match found {
        Some((from, to)) => {
            out.extend(lines[gs + 1..from].iter().map(|s| s.to_string()));
            out.extend(new_line);
            out.extend(lines[to..].iter().map(|s| s.to_string()));
        }
        None => {
            // After the last non-blank line of the section.
            let mut insert_at = end;
            while insert_at > gs + 1 && lines[insert_at - 1].trim().is_empty() {
                insert_at -= 1;
            }
            out.extend(lines[gs + 1..insert_at].iter().map(|s| s.to_string()));
            out.extend(new_line);
            out.extend(lines[insert_at..].iter().map(|s| s.to_string()));
        }
    }
    finish(out)
}

// ------------------------------------------------------------------ reading and checking

#[derive(Debug, Clone, Serialize)]
pub struct AuthzSnapshot {
    pub path: String,
    pub exists: bool,
    pub text: String,
    pub sha256: String,
    pub parsed: Parsed,
    /// Repositories whose `svnserve.conf` points at this file.
    pub shared_by: Vec<String>,
}

pub fn read_current(env: &Env) -> NodeResult<(String, bool)> {
    let path = env.authz_path();
    if env.node.exists(&path) {
        Ok((env.read_text(&path)?, true))
    } else {
        Ok((String::new(), false))
    }
}

pub fn sha_of(text: &str) -> String {
    sha256_hex(text.as_bytes())
}

pub fn get(env: &Env) -> NodeResult<AuthzSnapshot> {
    let (text, exists) = read_current(env)?;
    Ok(AuthzSnapshot {
        path: env.shown(&env.authz_path()),
        exists,
        sha256: sha_of(&text),
        parsed: parse(&text),
        shared_by: repos::shared_users(env, "authz-db", &env.authz_path()),
        text,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    pub changed: bool,
    /// Unified diff of the file.
    pub diff: String,
    pub errors: Vec<ParseError>,
    /// What `svnauthz validate` said, when it found a problem.
    pub validate_output: Option<String>,
    /// Syntax is fine (own parse and, when there is one, `svnauthz validate`).
    pub valid: bool,
    pub locked_out: bool,
    /// Repositories whose `/` no account can write in the new text; `""` stands for a new one.
    pub locked_repos: Vec<String>,
    /// The file changed on the server after `base_sha256` was read.
    pub changed_since_read: bool,
    pub current_sha256: String,
    pub new_sha256: String,
    pub parsed: Parsed,
}

pub fn unified_diff(old: &str, new: &str) -> String {
    TextDiff::from_lines(old, new)
        .unified_diff()
        .context_radius(3)
        .header(&tr!("conf/authz（当前）"), &tr!("conf/authz（保存后）"))
        .to_string()
}

/// Run `svnauthz validate` on `text` through a temporary file next to the real one.
fn svnauthz_validate(env: &Env, text: &str) -> Option<String> {
    let dir = env.conf_dir();
    if !env.node.is_dir(&dir) || super::tools::find(env.node.as_ref(), "svnauthz", false).is_none() {
        return None;
    }
    let tmp = dir.join(format!(".authz.opensvn-check-{}", unix_now()));
    env.node.write_atomic(&tmp, text.as_bytes()).ok()?;
    let out = env.run_tool("svnauthz", &["validate", &tmp.to_string_lossy()]);
    let _ = env.node.remove_file(&tmp);
    match out {
        Ok(o) if !o.success() => Some(o.failure_text().replace(&tmp.to_string_lossy().into_owned(), "authz")),
        _ => None,
    }
}

pub fn preview(env: &Env, new_text: &str, base_sha: Option<&str>) -> NodeResult<Preview> {
    let (current, _) = read_current(env)?;
    let current_sha = sha_of(&current);
    let mut parsed = parse(new_text);
    let validate_output = if parsed.errors.is_empty() { svnauthz_validate(env, new_text) } else { None };
    let (users, disabled) = super::users::login_names(env).unwrap_or_default();
    parsed.excluded = disabled;
    // Every repository that reads this file.
    let repo_names = repos::shared_users(env, "authz-db", &env.authz_path());
    let checked = parsed.errors.is_empty();
    let mut before = parse(&current);
    before.excluded = parsed.excluded.clone();
    let is_locked = checked && locks_more(&before, &parsed, &users, &repo_names);
    let locked = if checked { locked_repos(&parsed, &users, &repo_names) } else { vec![] };
    Ok(Preview {
        changed: current != new_text,
        diff: if current == new_text { String::new() } else { unified_diff(&current, new_text) },
        valid: parsed.errors.is_empty() && validate_output.is_none(),
        errors: parsed.errors.clone(),
        validate_output,
        locked_out: is_locked,
        locked_repos: locked,
        changed_since_read: base_sha.map(|b| b != current_sha).unwrap_or(false),
        current_sha256: current_sha,
        new_sha256: sha_of(new_text),
        parsed,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct SaveResult {
    pub sha256: String,
    /// The backup of the file as it was (none when there was no file).
    pub backup: Option<String>,
}

pub struct SaveOptions<'a> {
    pub base_sha: Option<&'a str>,
    pub check_lockout: bool,
}

fn invalid_error(p: &Preview) -> CommandError {
    let mut lines: Vec<String> = p.errors.iter().map(|e| tr!("第 {line} 行：{message}", line = e.line, message = e.message)).collect();
    if let Some(v) = &p.validate_output {
        lines.push(v.clone());
    }
    CommandError::with_kind(ErrorKind::AuthzInvalid, tr!("权限文件有错误，没有保存：\n{names}", names = lines.join("\n")))
}

/// Back up `path` as `<prefix><time>` next to it and keep the newest `keep`.
pub fn backup_file(env: &Env, path: &Path, prefix: &str, keep: usize) -> NodeResult<Option<String>> {
    if !env.node.exists(path) {
        return Ok(None);
    }
    let dir = path.parent().ok_or_else(|| CommandError::other(tr!("路径无效")))?;
    let base = stamp_local(unix_now());
    let mut name = format!("{prefix}{base}");
    let mut n = 2;
    while env.node.exists(&dir.join(&name)) {
        name = format!("{prefix}{base}-{n}");
        n += 1;
    }
    env.node.copy_file(path, &dir.join(&name))?;
    prune_backups(env, dir, prefix, keep);
    Ok(Some(name))
}

fn prune_backups(env: &Env, dir: &Path, prefix: &str, keep: usize) {
    let Ok(entries) = env.node.list_dir(dir) else { return };
    let mut names: Vec<String> =
        entries.into_iter().filter(|e| !e.is_dir && e.name.starts_with(prefix)).map(|e| e.name).collect();
    // Time stamps sort as text; a `-n` suffix only breaks ties inside one second.
    names.sort();
    while names.len() > keep {
        let old = names.remove(0);
        let _ = env.node.remove_file(&dir.join(old));
    }
}

/// The save pipeline: checks, concurrency, backup, temp file, validation, atomic replace.
pub fn save_text(env: &Env, new_text: &str, options: SaveOptions) -> NodeResult<SaveResult> {
    let guard = CONF_LOCK.lock().map_err(|_| CommandError::other(tr!("权限文件锁已损坏")))?;
    save_text_locked(env, new_text, options, &guard)
}

/// `save_text` for a caller that holds `CONF_LOCK` across several files.
pub(crate) fn save_text_locked(
    env: &Env,
    new_text: &str,
    options: SaveOptions,
    _guard: &std::sync::MutexGuard<'_, ()>,
) -> NodeResult<SaveResult> {
    let (current, exists) = read_current(env)?;
    let current_sha = sha_of(&current);
    if let Some(base) = options.base_sha {
        if base != current_sha {
            return Err(CommandError::with_kind(
                ErrorKind::AuthzChanged,
                tr!("权限文件在你打开之后被别人改过了。请重新载入，再重新做一遍修改。"),
            ));
        }
    }
    let p = preview(env, new_text, None)?;
    if !p.valid {
        return Err(invalid_error(&p));
    }
    if options.check_lockout && p.locked_out {
        return Err(CommandError::with_kind(
            ErrorKind::AuthzLockedOut,
            tr!("保存后会有仓库没有任何账号能写入 /（{names}）。请至少让一个组或用户对它的 / 有读写权限。", names = crate::i18n::list(&p.locked_repos.iter().map(|r| if r.is_empty() { tr!("以后新建的仓库") } else { r.clone() }).collect::<Vec<_>>())),
        ));
    }
    env.node.mkdir_all(&env.conf_dir())?;
    let backup = if exists { backup_file(env, &env.authz_path(), BACKUP_PREFIX, BACKUPS_KEPT)? } else { None };
    // Write next to the target, check that copy, then replace the target in one step.
    let tmp = env.conf_dir().join(format!("authz.opensvn-new-{}", unix_now()));
    env.node.write_atomic(&tmp, new_text.as_bytes())?;
    let tmp_text = env.read_text(&tmp)?;
    if tmp_text != new_text {
        let _ = env.node.remove_file(&tmp);
        return Err(CommandError::other(tr!("临时文件内容和要保存的不一致，没有保存")));
    }
    if let Some(problem) = svnauthz_validate(env, &tmp_text) {
        let _ = env.node.remove_file(&tmp);
        return Err(CommandError::with_kind(ErrorKind::AuthzInvalid, tr!("svnauthz validate 没有通过：{problem}", problem)));
    }
    if let Err(e) = env.node.rename(&tmp, &env.authz_path()) {
        let _ = env.node.remove_file(&tmp);
        return Err(e);
    }
    let (after, _) = read_current(env)?;
    if after != new_text {
        return Err(CommandError::other(tr!("保存后重新读取的内容和预期不一致，请检查 conf/authz")));
    }
    Ok(SaveResult { sha256: sha_of(&after), backup })
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthzBackup {
    pub id: String,
    pub time: Option<i64>,
    pub size_bytes: usize,
}

pub fn backups(env: &Env) -> NodeResult<Vec<AuthzBackup>> {
    let dir = env.conf_dir();
    if !env.node.is_dir(&dir) {
        return Ok(vec![]);
    }
    let mut out: Vec<AuthzBackup> = Vec::new();
    for e in env.node.list_dir(&dir)? {
        if e.is_dir || !e.name.starts_with(BACKUP_PREFIX) {
            continue;
        }
        let size = env.node.read(&dir.join(&e.name)).map(|b| b.len()).unwrap_or(0);
        out.push(AuthzBackup {
            time: parse_stamp_local(&e.name[BACKUP_PREFIX.len()..]),
            id: e.name,
            size_bytes: size,
        });
    }
    out.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(out)
}

pub fn valid_backup_id(id: &str) -> bool {
    id.starts_with(BACKUP_PREFIX)
        && id.len() <= 64
        && id[BACKUP_PREFIX.len()..].chars().all(|c| c.is_ascii_digit() || c == '-')
}

/// The text of one backup (for the review before a rollback).
pub fn backup_text(env: &Env, id: &str) -> NodeResult<String> {
    if !valid_backup_id(id) {
        return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("没有这份备份")));
    }
    let path = env.conf_dir().join(id);
    if !env.node.exists(&path) {
        return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("没有这份备份")));
    }
    env.read_text(&path)
}

pub fn rollback(env: &Env, id: &str, base_sha: Option<&str>) -> NodeResult<SaveResult> {
    let text = backup_text(env, id)?;
    save_text(env, &text, SaveOptions { base_sha, check_lockout: true })
}

// ------------------------------------------------------------------ protect-branch preset

#[derive(Debug, Clone, Deserialize)]
pub struct ProtectParams {
    #[serde(default)]
    pub repo: Option<String>,
    /// The directory to protect, e.g. `/trunk`.
    pub target: String,
    pub admin_group: String,
    /// Directories (or files) under the target that stay writable; a bare name means
    /// `<target>/<name>`.
    #[serde(default)]
    pub writable: Vec<String>,
    /// Groups that get `rw` on those; empty means everybody (`*`).
    #[serde(default)]
    pub restricted_groups: Vec<String>,
}

pub fn protect_side_effects() -> [String; 3] {
    [
    tr!("普通账号也改不了目标目录根上的任何属性，例如 svn:ignore、svn:externals。"),
    tr!("以后在目标目录根新加的文件或目录，普通账号建不了，要管理员先加一条规则。"),
    tr!("已经检出的工作副本不受影响，下次提交时生效。"),
    ]
}

pub fn protect_path(target: &str) -> Result<String, CommandError> {
    let t = target.trim();
    if !t.starts_with('/') || t.contains(['\n', '\r', '[', ']', '=']) || t.split('/').any(|c| c == "..") {
        return Err(CommandError::with_kind(ErrorKind::InvalidName, tr!("目录要写成 /trunk 这样的仓库内路径")));
    }
    let cleaned = clean_path(t);
    if cleaned == "/" {
        return Err(CommandError::with_kind(ErrorKind::InvalidName, tr!("请选择具体的目录，不能是仓库根 /")));
    }
    Ok(cleaned)
}

/// The new authz text with the protection rules applied to `base`.
pub fn protect_text(base: &str, p: &ProtectParams) -> Result<String, CommandError> {
    let target = protect_path(&p.target)?;
    let parsed = parse(base);
    let group_exists = |g: &str| parsed.groups.iter().any(|x| x.name == g);
    if !group_exists(&p.admin_group) {
        return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("管理员组 {admin_group} 不存在", admin_group = p.admin_group)));
    }
    for g in &p.restricted_groups {
        if !group_exists(g) {
            return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("组 {g} 不存在", g)));
        }
    }
    let mut text = set_section(
        base,
        &p.repo,
        &target,
        Some(&[
            Rule { principal: format!("@{}", p.admin_group), access: "rw".into() },
            Rule { principal: "*".into(), access: "r".into() },
        ]),
    );
    for sub in &p.writable {
        let sub = sub.trim();
        let full = if sub.starts_with('/') { clean_path(sub) } else { clean_path(&format!("{target}/{sub}")) };
        if full == target || !full.starts_with(&format!("{target}/")) {
            return Err(CommandError::with_kind(ErrorKind::InvalidName, tr!("{sub} 不在 {target} 下面", sub, target)));
        }
        if sub.contains(['\n', '\r', '[', ']', '=']) {
            return Err(CommandError::with_kind(ErrorKind::InvalidName, tr!("路径无效：{sub}", sub)));
        }
        let rules: Vec<Rule> = if p.restricted_groups.is_empty() {
            vec![Rule { principal: "*".into(), access: "rw".into() }]
        } else {
            p.restricted_groups.iter().map(|g| Rule { principal: format!("@{g}"), access: "rw".into() }).collect()
        };
        text = set_section(&text, &p.repo, &full, Some(&rules));
    }
    Ok(text)
}

/// A list of edits to the rules, applied to the file text keeping everything else as it is.
#[derive(Debug, Clone, Deserialize)]
pub struct RuleEdit {
    #[serde(default)]
    pub repo: Option<String>,
    pub path: String,
    /// The new rules of the section; null removes the section.
    pub rules: Option<Vec<Rule>>,
}

pub fn apply_edits(base: &str, edits: &[RuleEdit]) -> Result<String, CommandError> {
    let mut text = base.to_string();
    for e in edits {
        let path = clean_path(&e.path);
        if e.path.contains(['\n', '\r', '[', ']']) {
            return Err(CommandError::with_kind(ErrorKind::InvalidName, tr!("路径无效：{path}", path = e.path)));
        }
        if let Some(rules) = &e.rules {
            for r in rules {
                if r.principal.is_empty()
                    || r.principal.contains(['\n', '\r', '=', '#'])
                    || !matches!(r.access.as_str(), "r" | "rw" | "")
                {
                    return Err(CommandError::with_kind(ErrorKind::InvalidName, tr!("规则无效：{principal}", principal = r.principal)));
                }
            }
        }
        text = set_section(&text, &e.repo, &path, e.rules.as_deref());
    }
    Ok(text)
}

/// Somebody whose access to the path differs after a move to one repository.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AccessChange {
    pub user: String,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Moved {
    pub text: String,
    /// Accounts whose access at this path in this repository is not what it was (only possible
    /// when both sections existed and were merged).
    pub changed: Vec<AccessChange>,
}

/// Turn `[/path]` into `[repo:/path]`. An existing repository section keeps its rules and takes
/// over the others; rules it already hid from everybody are dropped, so nobody gains by them.
pub fn move_to_repo(base: &str, repo: &str, path: &str) -> Result<Moved, CommandError> {
    let path = clean_path(path);
    let parsed = parse(base);
    let target = Some(repo.to_string());
    if repo.is_empty() || repo.contains(['\n', '\r', '[', ']', ':']) {
        return Err(CommandError::with_kind(ErrorKind::InvalidName, tr!("仓库名无效：{repo}", repo)));
    }
    let Some(global) = parsed.sections.iter().find(|s| s.repo.is_none() && s.path == path) else {
        return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("没有 [{path}] 这一段", path)));
    };
    let Some(own) = parsed.sections.iter().find(|s| s.repo == target && s.path == path) else {
        // Only the header changes, so comments inside the section stay.
        let mut lines: Vec<String> = base.lines().map(str::to_string).collect();
        if let Some(line) = lines.iter_mut().find(|l| header_matches(l, &None, &path)) {
            *line = format!("[{repo}:{path}]");
        }
        return Ok(Moved { text: finish(lines), changed: vec![] });
    };
    let has = |p: &str| own.rules.iter().any(|r| r.principal == p);
    let mut rules = own.rules.clone();
    for r in &global.rules {
        // `*` hides every global rule; `$authenticated` hides all but the anonymous one.
        let hidden = has("*") || (has("$authenticated") && r.principal != "$anonymous");
        if !has(&r.principal) && !hidden {
            rules.push(r.clone());
        }
    }
    let text = set_section(&set_section(base, &None, &path, None), &target, &path, Some(&rules));
    let after = parse(&text);
    let changed = known_users(&parsed, &[])
        .iter()
        .filter(|u| !u.starts_with('\u{1}'))
        .filter_map(|u| {
            let before = effective(&parsed, Some(u), repo, &path).access;
            let now = effective(&after, Some(u), repo, &path).access;
            (before != now).then(|| AccessChange { user: u.clone(), before, after: now })
        })
        .collect();
    Ok(Moved { text, changed })
}

/// Delete every rule of one account (exactly its name, not `~name`), keeping all other lines.
/// A section left without rules or comments goes too.
pub fn remove_principal(text: &str, name: &str) -> String {
    let parsed = parse(text);
    let has_rule = |s: &Section| s.rules.iter().any(|r| r.principal == name);
    let headers: Vec<usize> = parsed.sections.iter().filter(|s| has_rule(s)).map(|s| s.line - 1).collect();
    if headers.is_empty() {
        return text.to_string();
    }
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    let mut drop = vec![false; lines.len()];
    for start in headers {
        let end = (start + 1..lines.len()).find(|&i| is_header(lines[i])).unwrap_or(lines.len());
        let mut left = false;
        for i in start + 1..end {
            if lines[i].split_once('=').is_some_and(|(k, _)| k.trim() == name) {
                drop[i] = true;
            } else if !lines[i].trim().is_empty() {
                left = true;
            }
        }
        if !left {
            drop[start..end].iter_mut().for_each(|d| *d = true);
        }
    }
    let mut out: Vec<String> = lines.iter().zip(drop).filter(|(_, d)| !d).map(|(l, _)| l.to_string()).collect();
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    finish(out)
}

/// For tests and callers that need a quick map of group -> members.
pub fn group_map(parsed: &Parsed) -> HashMap<String, Vec<String>> {
    parsed.groups.iter().map(|g| (g.name.clone(), g.members.clone())).collect()
}
