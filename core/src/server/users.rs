// OpenSvn original code. Repository accounts: svnserve's `passwd` file (plain text, `[users]`
// section) and the groups in `authz`. Passwords show up only in the value returned when one
// is created or reset; nothing else (lists, errors, events) ever carries one.

use serde::Serialize;

use super::authz::{self, SaveOptions, CONF_LOCK, DEFAULT_AUTHZ};
use super::env::Env;
use super::node::NodeResult;
use super::repos;
use crate::svn::error::{CommandError, ErrorKind};

pub const PASSWD_BACKUP_PREFIX: &str = "passwd.bak-";
const PASSWORD_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
const PASSWORD_LENGTH: usize = 16;

pub const DEFAULT_PASSWD: &str = "[users]\n";

/// Letters, digits and `._@-`, starting with a letter or digit.
pub fn valid_user_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().map(|c| c.is_ascii_alphanumeric()).unwrap_or(false)
        && name.len() <= 64
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '@' | '-'))
}

pub fn valid_group_name(name: &str) -> bool {
    name.chars().next().map(|c| c.is_ascii_alphanumeric()).unwrap_or(false)
        && name.len() <= 64
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// A password svnserve's config reader keeps as typed.
pub fn check_password(password: &str) -> Result<(), CommandError> {
    let bad = |why: &str| Err(CommandError::with_kind(ErrorKind::InvalidName, format!("密码{why}")));
    if password.is_empty() {
        return bad("不能为空");
    }
    if password.len() > 128 {
        return bad("太长（最多 128 个字符）");
    }
    if password != password.trim() {
        return bad("开头和结尾不能有空格");
    }
    if password.chars().any(char::is_control) {
        return bad("不能含有换行或控制字符");
    }
    if password.contains("%(") {
        return bad("不能含有 %(，svn 会把它当成变量展开");
    }
    Ok(())
}

pub fn generate_password() -> NodeResult<String> {
    let mut out = String::with_capacity(PASSWORD_LENGTH);
    let limit = 256 - (256 % PASSWORD_ALPHABET.len());
    while out.len() < PASSWORD_LENGTH {
        let mut buf = [0u8; 32];
        getrandom::fill(&mut buf).map_err(|e| CommandError::other(format!("无法生成随机密码：{e}")))?;
        for b in buf {
            if (b as usize) < limit && out.len() < PASSWORD_LENGTH {
                out.push(PASSWORD_ALPHABET[b as usize % PASSWORD_ALPHABET.len()] as char);
            }
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ passwd text

/// The user names in a passwd file's `[users]` section.
pub fn passwd_names(text: &str) -> Vec<String> {
    let mut in_users = false;
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_users = t == "[users]";
            continue;
        }
        if !in_users || t.is_empty() || t.starts_with('#') || t.starts_with(';') {
            continue;
        }
        if let Some((name, _)) = t.split_once('=') {
            out.push(name.trim().to_string());
        }
    }
    out
}

/// Set (or with `None` remove) one user, keeping every other line as it is.
pub fn set_user(text: &str, name: &str, password: Option<&str>) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let users_at = lines.iter().position(|l| l.trim() == "[users]");
    let new_line = password.map(|p| format!("{name} = {p}"));
    let mut out: Vec<String> = Vec::new();
    match users_at {
        None => {
            if let Some(line) = new_line {
                out.push("[users]".into());
                out.push(line);
                out.push(String::new());
            }
            out.extend(lines.iter().map(|s| s.to_string()));
        }
        Some(us) => {
            let mut end = us + 1;
            while end < lines.len() && !lines[end].trim().starts_with('[') {
                end += 1;
            }
            let found = (us + 1..end).find(|&i| {
                let t = lines[i].trim();
                !t.starts_with('#')
                    && !t.starts_with(';')
                    && t.split_once('=').map(|(k, _)| k.trim().eq_ignore_ascii_case(name)).unwrap_or(false)
            });
            out.extend(lines[..=us].iter().map(|s| s.to_string()));
            match found {
                Some(i) => {
                    out.extend(lines[us + 1..i].iter().map(|s| s.to_string()));
                    out.extend(new_line);
                    out.extend(lines[i + 1..].iter().map(|s| s.to_string()));
                }
                None => {
                    let mut at = end;
                    while at > us + 1 && lines[at - 1].trim().is_empty() {
                        at -= 1;
                    }
                    out.extend(lines[us + 1..at].iter().map(|s| s.to_string()));
                    out.extend(new_line);
                    out.extend(lines[at..].iter().map(|s| s.to_string()));
                }
            }
        }
    }
    let mut text = out.join("\n");
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

fn read_passwd(env: &Env) -> NodeResult<String> {
    let path = env.passwd_path();
    if env.node.exists(&path) {
        env.read_text(&path)
    } else {
        Ok(DEFAULT_PASSWD.to_string())
    }
}

/// Back up, then replace the passwd file.
fn write_passwd(env: &Env, text: &str) -> NodeResult<()> {
    env.node.mkdir_all(&env.conf_dir())?;
    let path = env.passwd_path();
    let existed = env.node.exists(&path);
    authz::backup_file(env, &path, PASSWD_BACKUP_PREFIX, authz::BACKUPS_KEPT)?;
    env.node.write_atomic(&path, text.as_bytes())?;
    if !existed {
        env.node.set_private(&path)?;
    }
    if env.read_text(&path)? != text {
        return Err(CommandError::other("保存后重新读取的内容和预期不一致，请检查 conf/passwd"));
    }
    Ok(())
}

pub fn user_names(env: &Env) -> NodeResult<Vec<String>> {
    Ok(passwd_names(&read_passwd(env)?))
}

// ------------------------------------------------------------------ operations

#[derive(Debug, Clone, Serialize)]
pub struct UserInfo {
    pub name: String,
    /// Groups the user is a direct member of.
    pub groups: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GroupInfo {
    pub name: String,
    pub members: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileUse {
    pub path: String,
    pub exists: bool,
    /// Repositories whose `svnserve.conf` points at this file.
    pub used_by: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UsersOverview {
    pub users: Vec<UserInfo>,
    pub groups: Vec<GroupInfo>,
    pub passwd: FileUse,
    pub authz: FileUse,
    /// The passwd file stores passwords as plain text.
    pub plain_text_passwords: bool,
}

pub fn overview(env: &Env) -> NodeResult<UsersOverview> {
    let names = user_names(env)?;
    let (authz_text, authz_exists) = authz::read_current(env)?;
    let parsed = authz::parse(&authz_text);
    let users = names
        .into_iter()
        .map(|name| UserInfo {
            groups: parsed.groups.iter().filter(|g| g.members.contains(&name)).map(|g| g.name.clone()).collect(),
            name,
        })
        .collect();
    let groups = parsed.groups.iter().map(|g| GroupInfo { name: g.name.clone(), members: g.members.clone() }).collect();
    Ok(UsersOverview {
        users,
        groups,
        passwd: FileUse {
            path: env.shown(&env.passwd_path()),
            exists: env.node.exists(&env.passwd_path()),
            used_by: repos::shared_users(env, "password-db", &env.passwd_path()),
        },
        authz: FileUse {
            path: env.shown(&env.authz_path()),
            exists: authz_exists,
            used_by: repos::shared_users(env, "authz-db", &env.authz_path()),
        },
        plain_text_passwords: true,
    })
}

/// What a created or reset account looks like, shown once.
#[derive(Debug, Clone, Serialize)]
pub struct Credential {
    pub name: String,
    pub password: String,
}

pub fn add_user(env: &Env, name: &str, password: Option<&str>) -> NodeResult<Credential> {
    if !valid_user_name(name) {
        return Err(CommandError::with_kind(
            ErrorKind::InvalidName,
            "用户名只能用字母、数字和 . _ @ -，并以字母或数字开头",
        ));
    }
    let password = match password {
        Some(p) => {
            check_password(p)?;
            p.to_string()
        }
        None => generate_password()?,
    };
    let _guard = CONF_LOCK.lock().map_err(|_| CommandError::other("passwd 锁已损坏"))?;
    let text = read_passwd(env)?;
    if passwd_names(&text).iter().any(|n| n.eq_ignore_ascii_case(name)) {
        return Err(CommandError::with_kind(ErrorKind::DuplicateName, format!("用户 {name} 已经存在")));
    }
    write_passwd(env, &set_user(&text, name, Some(&password)))?;
    Ok(Credential { name: name.to_string(), password })
}

pub fn reset_password(env: &Env, name: &str, password: Option<&str>) -> NodeResult<Credential> {
    let password = match password {
        Some(p) => {
            check_password(p)?;
            p.to_string()
        }
        None => generate_password()?,
    };
    let _guard = CONF_LOCK.lock().map_err(|_| CommandError::other("passwd 锁已损坏"))?;
    let text = read_passwd(env)?;
    let Some(existing) = passwd_names(&text).into_iter().find(|n| n.eq_ignore_ascii_case(name)) else {
        return Err(CommandError::with_kind(ErrorKind::NotFound, format!("没有用户 {name}")));
    };
    write_passwd(env, &set_user(&text, &existing, Some(&password)))?;
    Ok(Credential { name: existing, password })
}

/// Remove the account and take the user out of every group.
pub fn remove_user(env: &Env, name: &str) -> NodeResult<()> {
    {
        let _guard = CONF_LOCK.lock().map_err(|_| CommandError::other("passwd 锁已损坏"))?;
        let text = read_passwd(env)?;
        let Some(existing) = passwd_names(&text).into_iter().find(|n| n.eq_ignore_ascii_case(name)) else {
            return Err(CommandError::with_kind(ErrorKind::NotFound, format!("没有用户 {name}")));
        };
        write_passwd(env, &set_user(&text, &existing, None))?;
    }
    let (text, _) = authz::read_current(env)?;
    let parsed = authz::parse(&text);
    let mut edited = text.clone();
    for g in parsed.groups.iter().filter(|g| g.members.iter().any(|m| m == name)) {
        let members: Vec<String> = g.members.iter().filter(|m| *m != name).cloned().collect();
        edited = authz::set_group(&edited, &g.name, Some(&members));
    }
    edited = authz::remove_principal(&edited, name);
    if edited != text {
        // The account is gone already: its rules must not stay behind because of the lock-out check.
        let options = SaveOptions { base_sha: Some(&authz::sha_of(&text)), check_lockout: false };
        authz::save_text(env, &edited, options)?;
    }
    Ok(())
}

/// Read authz (the default file when there is none), let `f` change the text, save it.
/// Lock-out is only refused when the file was not locked out before.
fn change_authz(env: &Env, f: impl FnOnce(&str) -> NodeResult<String>) -> NodeResult<()> {
    let (current, exists) = authz::read_current(env)?;
    let base = if exists { current } else { DEFAULT_AUTHZ.to_string() };
    let new_text = f(&base)?;
    if new_text == base && exists {
        return Ok(());
    }
    let names = user_names(env).unwrap_or_default();
    let was_locked = authz::nobody_writes(&authz::parse(&base), &names);
    // A missing file counts as "no base" for the concurrency check.
    let sha = if exists { Some(authz::sha_of(&base)) } else { None };
    authz::save_text(env, &new_text, SaveOptions { base_sha: sha.as_deref(), check_lockout: !was_locked })?;
    Ok(())
}

pub fn add_group(env: &Env, name: &str) -> NodeResult<()> {
    if !valid_group_name(name) {
        return Err(CommandError::with_kind(ErrorKind::InvalidName, "组名只能用字母、数字和 . _ -，并以字母或数字开头"));
    }
    change_authz(env, |text| {
        if authz::parse(text).groups.iter().any(|g| g.name == name) {
            return Err(CommandError::with_kind(ErrorKind::DuplicateName, format!("组 {name} 已经存在")));
        }
        Ok(authz::set_group(text, name, Some(&[])))
    })
}

pub fn remove_group(env: &Env, name: &str) -> NodeResult<()> {
    change_authz(env, |text| {
        let parsed = authz::parse(text);
        if !parsed.groups.iter().any(|g| g.name == name) {
            return Err(CommandError::with_kind(ErrorKind::NotFound, format!("没有组 {name}")));
        }
        let reference = format!("@{name}");
        let mut used: Vec<String> = Vec::new();
        for s in &parsed.sections {
            if s.rules.iter().any(|r| r.principal.trim_start_matches('~') == reference) {
                used.push(match &s.repo {
                    Some(r) => format!("{r}:{}", s.path),
                    None => s.path.clone(),
                });
            }
        }
        for g in &parsed.groups {
            if g.name != name && g.members.contains(&reference) {
                used.push(format!("组 {}", g.name));
            }
        }
        if !used.is_empty() {
            return Err(CommandError::with_kind(
                ErrorKind::InUse,
                format!("组 {name} 还在被使用：{}。先去掉这些引用再删除。", used.join("、")),
            ));
        }
        Ok(authz::set_group(text, name, None))
    })
}

/// Set the whole member list of a group. New members must be existing accounts (or `@group`).
pub fn set_members(env: &Env, name: &str, members: &[String]) -> NodeResult<()> {
    let names = user_names(env)?;
    change_authz(env, |text| {
        let parsed = authz::parse(text);
        let Some(group) = parsed.groups.iter().find(|g| g.name == name) else {
            return Err(CommandError::with_kind(ErrorKind::NotFound, format!("没有组 {name}")));
        };
        let mut clean: Vec<String> = Vec::new();
        for m in members {
            let m = m.trim().to_string();
            if m.is_empty() || clean.contains(&m) {
                continue;
            }
            if let Some(sub) = m.strip_prefix('@') {
                if !parsed.groups.iter().any(|g| g.name == sub) || sub == name {
                    return Err(CommandError::with_kind(ErrorKind::NotFound, format!("没有组 {sub}")));
                }
            } else if !group.members.contains(&m) && !names.contains(&m) {
                return Err(CommandError::with_kind(ErrorKind::NotFound, format!("没有用户 {m}")));
            }
            clean.push(m);
        }
        Ok(authz::set_group(text, name, Some(&clean)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwd_text_edits_keep_other_lines() {
        let text = "# comment\n[users]\nalice = a1\n\n[other]\nx = y\n";
        let added = set_user(text, "bob", Some("b2"));
        assert_eq!(added, "# comment\n[users]\nalice = a1\nbob = b2\n\n[other]\nx = y\n");
        assert_eq!(passwd_names(&added), vec!["alice", "bob"]);
        let reset = set_user(&added, "ALICE", Some("zz"));
        assert!(reset.contains("ALICE = zz") && !reset.contains("a1"));
        let removed = set_user(&added, "alice", None);
        assert_eq!(passwd_names(&removed), vec!["bob"]);
        assert!(set_user("", "a", Some("p")).starts_with("[users]\na = p\n"));
    }

    #[test]
    fn names_and_passwords_are_checked() {
        for ok in ["zhou.mh", "ci-build", "a@b.c", "X1"] {
            assert!(valid_user_name(ok), "{ok}");
        }
        for bad in ["", "-a", "a b", "a=b", "a:b", "中文", "@dev", "a/b"] {
            assert!(!valid_user_name(bad), "{bad}");
        }
        assert!(check_password("Kp7-ruXe-29qL").is_ok());
        for bad in ["", " x", "x ", "a\nb", "a%(b)s"] {
            assert!(check_password(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn generated_passwords_are_16_chars_and_differ() {
        let a = generate_password().unwrap();
        let b = generate_password().unwrap();
        assert_eq!(a.len(), 16);
        assert!(a.bytes().all(|c| PASSWORD_ALPHABET.contains(&c)));
        assert_ne!(a, b);
    }
}
