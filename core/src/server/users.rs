// OpenSvn original code. Repository accounts: svnserve's `passwd` file (plain text, `[users]`
// section) and the groups in `authz`. Passwords show up only in the value returned when one
// is created or reset; nothing else (lists, errors, events) ever carries one.

use serde::Serialize;

use super::authz::{self, SaveOptions, CONF_LOCK, DEFAULT_AUTHZ};
use super::env::Env;
use super::node::NodeResult;
use super::{access, notes, repos};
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
    let bad = |why: &str| Err(CommandError::with_kind(ErrorKind::InvalidName, tr!("密码{why}", why)));
    if password.is_empty() {
        return bad(&tr!("不能为空"));
    }
    if password.len() > 128 {
        return bad(&tr!("太长（最多 128 个字符）"));
    }
    if password != password.trim() {
        return bad(&tr!("开头和结尾不能有空格"));
    }
    if password.chars().any(char::is_control) {
        return bad(&tr!("不能含有换行或控制字符"));
    }
    if password.contains("%(") {
        return bad(&tr!("不能含有 %(，svn 会把它当成变量展开"));
    }
    Ok(())
}

pub fn generate_password() -> NodeResult<String> {
    let mut out = String::with_capacity(PASSWORD_LENGTH);
    let limit = 256 - (256 % PASSWORD_ALPHABET.len());
    while out.len() < PASSWORD_LENGTH {
        let mut buf = [0u8; 32];
        getrandom::fill(&mut buf).map_err(|e| CommandError::other(tr!("无法生成随机密码：{e}", e)))?;
        for b in buf {
            if (b as usize) < limit && out.len() < PASSWORD_LENGTH {
                out.push(PASSWORD_ALPHABET[b as usize % PASSWORD_ALPHABET.len()] as char);
            }
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ passwd text

/// What a disabled account's line starts with: a comment to svnserve, so nobody can log in with it.
pub const DISABLED_PREFIX: &str = "# OPENSVN-DISABLED ";

/// The name on an account line of `[users]`, and whether the account is disabled.
fn account_line(line: &str) -> Option<(&str, bool)> {
    let t = line.trim();
    let (t, disabled) = match t.strip_prefix(DISABLED_PREFIX) {
        Some(rest) => (rest, true),
        None if t.starts_with('#') || t.starts_with(';') => return None,
        None => (t, false),
    };
    t.split_once('=').map(|(name, _)| (name.trim(), disabled))
}

/// (name, disabled) of every account in the `[users]` section, in file order.
pub fn passwd_entries(text: &str) -> Vec<(String, bool)> {
    let mut in_users = false;
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_users = t == "[users]";
        } else if let Some((name, disabled)) = account_line(line).filter(|_| in_users) {
            out.push((name.to_string(), disabled));
        }
    }
    out
}

/// The user names in a passwd file's `[users]` section that can log in.
pub fn passwd_names(text: &str) -> Vec<String> {
    passwd_entries(text).into_iter().filter(|(_, disabled)| !disabled).map(|(n, _)| n).collect()
}

/// Every account name, disabled ones too.
fn all_names(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (name, _) in passwd_entries(text) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

fn find_name(text: &str, name: &str) -> Option<String> {
    all_names(text).into_iter().find(|n| n.eq_ignore_ascii_case(name))
}

/// The line numbers of the `[users]` header and of the first line after the section.
fn users_section(lines: &[&str]) -> Option<(usize, usize)> {
    let start = lines.iter().position(|l| l.trim() == "[users]")?;
    let end = (start + 1..lines.len()).find(|&i| lines[i].trim().starts_with('[')).unwrap_or(lines.len());
    Some((start, end))
}

/// Set (or with `None` remove) one user, keeping every other line as it is. A disabled account
/// stays disabled.
pub fn set_user(text: &str, name: &str, password: Option<&str>) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let new_line = password.map(|p| format!("{name} = {p}"));
    let mut out: Vec<String> = Vec::new();
    match users_section(&lines) {
        None => {
            if let Some(line) = new_line {
                out.push("[users]".into());
                out.push(line);
                out.push(String::new());
            }
            out.extend(lines.iter().map(|s| s.to_string()));
        }
        Some((us, end)) => {
            let found: Vec<(usize, bool)> = (us + 1..end)
                .filter_map(|i| account_line(lines[i]).filter(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, d)| (i, d)))
                .collect();
            // An active line wins over a disabled one of the same name.
            let target = found.iter().find(|(_, d)| !d).or_else(|| found.first()).copied();
            match (target, new_line) {
                (Some((at, disabled)), Some(line)) => {
                    out.extend(lines.iter().map(|s| s.to_string()));
                    out[at] = if disabled { format!("{DISABLED_PREFIX}{line}") } else { line };
                }
                (_, None) => {
                    out.extend(
                        lines.iter().enumerate().filter(|(i, _)| !found.iter().any(|(f, _)| f == i)).map(|(_, s)| s.to_string()),
                    );
                }
                (None, Some(line)) => {
                    let mut at = end;
                    while at > us + 1 && lines[at - 1].trim().is_empty() {
                        at -= 1;
                    }
                    out.extend(lines.iter().map(|s| s.to_string()));
                    out.insert(at, line);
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

/// Comment out (or bring back) the account lines of `name`; every other byte stays.
fn set_enabled(text: &str, name: &str, enabled: bool) -> String {
    let mut in_users = false;
    let mut out = String::with_capacity(text.len() + DISABLED_PREFIX.len());
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if t.starts_with('[') {
            in_users = t == "[users]";
        }
        match account_line(line).filter(|(n, d)| in_users && *d == enabled && n.eq_ignore_ascii_case(name)) {
            Some(_) if enabled => out.push_str(&line.replacen(DISABLED_PREFIX, "", 1)),
            Some(_) => {
                out.push_str(DISABLED_PREFIX);
                out.push_str(line);
            }
            None => out.push_str(line),
        }
    }
    out
}

pub(crate) fn read_passwd(env: &Env) -> NodeResult<String> {
    let path = env.passwd_path();
    if env.node.exists(&path) {
        env.read_text(&path)
    } else {
        Ok(DEFAULT_PASSWD.to_string())
    }
}

/// Back up, then replace the passwd file. Returns the name of the backup.
pub(crate) fn write_passwd(env: &Env, text: &str) -> NodeResult<Option<String>> {
    env.node.mkdir_all(&env.conf_dir())?;
    let path = env.passwd_path();
    let existed = env.node.exists(&path);
    let backup = authz::backup_file(env, &path, PASSWD_BACKUP_PREFIX, authz::BACKUPS_KEPT)?;
    env.node.write_atomic(&path, text.as_bytes())?;
    if !existed {
        env.node.set_private(&path)?;
    }
    if env.read_text(&path)? != text {
        return Err(CommandError::other(tr!("保存后重新读取的内容和预期不一致，请检查 conf/passwd")));
    }
    Ok(backup)
}

/// The accounts that can log in, and the disabled ones (one read of the file).
pub fn login_names(env: &Env) -> NodeResult<(Vec<String>, Vec<String>)> {
    let entries = passwd_entries(&read_passwd(env)?);
    let enabled: Vec<String> = entries.iter().filter(|(_, d)| !d).map(|(n, _)| n.clone()).collect();
    let disabled = entries.into_iter().filter(|(n, d)| *d && !enabled.contains(n)).map(|(n, _)| n).collect();
    Ok((enabled, disabled))
}

/// The stored spelling of an account and whether it is disabled.
pub fn find_account(env: &Env, name: &str) -> NodeResult<(String, bool)> {
    let text = read_passwd(env)?;
    let existing = find_name(&text, name).ok_or_else(|| no_user(name))?;
    let disabled = !passwd_names(&text).contains(&existing);
    Ok((existing, disabled))
}

fn no_user(name: &str) -> CommandError {
    CommandError::with_kind(ErrorKind::NotFound, tr!("没有用户 {name}", name))
}

// ------------------------------------------------------------------ disable and enable

#[derive(Debug, Clone, Serialize)]
pub struct AccountState {
    pub name: String,
    pub disabled: bool,
    /// Repositories with `use-sasl = true`: they do not read passwd, so this changes nothing there.
    pub sasl_repos: Vec<String>,
}

/// Disable an account: its passwd line becomes a comment; groups and rules stay.
pub fn disable(env: &Env, name: &str) -> NodeResult<AccountState> {
    let settings = access::repo_settings(env)?;
    let _guard = CONF_LOCK.lock().map_err(|_| CommandError::other(tr!("passwd 锁已损坏")))?;
    let text = read_passwd(env)?;
    let existing = find_name(&text, name).ok_or_else(|| no_user(name))?;
    let new_text = set_enabled(&text, &existing, false);
    if new_text != text {
        let lost = access::repos_losing_every_writer(env, &settings, &passwd_names(&text), &passwd_names(&new_text))?;
        if !lost.is_empty() {
            return Err(CommandError::with_kind(
                ErrorKind::AuthzLockedOut,
                tr!("停用 {existing} 后，这些仓库没有任何启用的账号能写入 /：{names}。请先让别的账号对它有读写权限。", existing, names = crate::i18n::list(&lost)),
            ));
        }
        write_passwd(env, &new_text)?;
    }
    Ok(AccountState { name: existing, disabled: true, sasl_repos: access::sasl_repos(&settings) })
}

/// Bring a disabled account back with the password it had.
pub fn enable(env: &Env, name: &str) -> NodeResult<AccountState> {
    let settings = access::repo_settings(env)?;
    let _guard = CONF_LOCK.lock().map_err(|_| CommandError::other(tr!("passwd 锁已损坏")))?;
    let text = read_passwd(env)?;
    let existing = find_name(&text, name).ok_or_else(|| no_user(name))?;
    // With an active line of the same name already there, bringing back the other would make two.
    if !passwd_names(&text).contains(&existing) {
        write_passwd(env, &set_enabled(&text, &existing, true))?;
    }
    Ok(AccountState { name: existing, disabled: false, sasl_repos: access::sasl_repos(&settings) })
}

// ------------------------------------------------------------------ operations

#[derive(Debug, Clone, Serialize)]
pub struct UserInfo {
    pub name: String,
    /// Groups the user is a direct member of.
    pub groups: Vec<String>,
    pub disabled: bool,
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
    let text = read_passwd(env)?;
    let enabled = passwd_names(&text);
    let names = all_names(&text);
    let (authz_text, authz_exists) = authz::read_current(env)?;
    let parsed = authz::parse(&authz_text);
    let users = names
        .into_iter()
        .map(|name| UserInfo {
            groups: parsed.groups.iter().filter(|g| g.members.contains(&name)).map(|g| g.name.clone()).collect(),
            disabled: !enabled.contains(&name),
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
            tr!("用户名只能用字母、数字和 . _ @ -，并以字母或数字开头"),
        ));
    }
    let password = match password {
        Some(p) => {
            check_password(p)?;
            p.to_string()
        }
        None => generate_password()?,
    };
    let _guard = CONF_LOCK.lock().map_err(|_| CommandError::other(tr!("passwd 锁已损坏")))?;
    let text = read_passwd(env)?;
    if find_name(&text, name).is_some() {
        return Err(CommandError::with_kind(ErrorKind::DuplicateName, tr!("用户 {name} 已经存在", name)));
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
    let _guard = CONF_LOCK.lock().map_err(|_| CommandError::other(tr!("passwd 锁已损坏")))?;
    let text = read_passwd(env)?;
    let existing = find_name(&text, name).ok_or_else(|| no_user(name))?;
    write_passwd(env, &set_user(&text, &existing, Some(&password)))?;
    Ok(Credential { name: existing, password })
}

/// Remove the account and take the user out of every group.
pub fn remove_user(env: &Env, name: &str) -> NodeResult<()> {
    {
        let _guard = CONF_LOCK.lock().map_err(|_| CommandError::other(tr!("passwd 锁已损坏")))?;
        let text = read_passwd(env)?;
        let existing = find_name(&text, name).ok_or_else(|| no_user(name))?;
        write_passwd(env, &set_user(&text, &existing, None))?;
    }
    // The account is gone; a note that cannot be cleared is not a reason to report failure.
    let _ = notes::forget(env, notes::Kind::User, name);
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
    let (names, disabled) = login_names(env).unwrap_or_default();
    let mut before = authz::parse(&base);
    before.excluded = disabled;
    let was_locked = authz::nobody_writes(&before, &names);
    // A missing file counts as "no base" for the concurrency check.
    let sha = if exists { Some(authz::sha_of(&base)) } else { None };
    authz::save_text(env, &new_text, SaveOptions { base_sha: sha.as_deref(), check_lockout: !was_locked })?;
    Ok(())
}

pub fn add_group(env: &Env, name: &str) -> NodeResult<()> {
    if !valid_group_name(name) {
        return Err(CommandError::with_kind(ErrorKind::InvalidName, tr!("组名只能用字母、数字和 . _ -，并以字母或数字开头")));
    }
    change_authz(env, |text| {
        if authz::parse(text).groups.iter().any(|g| g.name == name) {
            return Err(CommandError::with_kind(ErrorKind::DuplicateName, tr!("组 {name} 已经存在", name)));
        }
        Ok(authz::set_group(text, name, Some(&[])))
    })
}

pub fn remove_group(env: &Env, name: &str) -> NodeResult<()> {
    change_authz(env, |text| {
        let parsed = authz::parse(text);
        if !parsed.groups.iter().any(|g| g.name == name) {
            return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("没有组 {name}", name)));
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
                used.push(tr!("组 {name}", name = g.name));
            }
        }
        if !used.is_empty() {
            return Err(CommandError::with_kind(
                ErrorKind::InUse,
                tr!("组 {name} 还在被使用：{names}。先去掉这些引用再删除。", name, names = crate::i18n::list(&used)),
            ));
        }
        Ok(authz::set_group(text, name, None))
    })
}

/// Set the whole member list of a group. New members must be existing accounts (or `@group`).
pub fn set_members(env: &Env, name: &str, members: &[String]) -> NodeResult<()> {
    let names = all_names(&read_passwd(env)?);
    change_authz(env, |text| {
        let parsed = authz::parse(text);
        let Some(group) = parsed.groups.iter().find(|g| g.name == name) else {
            return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("没有组 {name}", name)));
        };
        let mut clean: Vec<String> = Vec::new();
        for m in members {
            let m = m.trim().to_string();
            if m.is_empty() || clean.contains(&m) {
                continue;
            }
            if let Some(sub) = m.strip_prefix('@') {
                if !parsed.groups.iter().any(|g| g.name == sub) || sub == name {
                    return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("没有组 {sub}", sub)));
                }
            } else if !group.members.contains(&m) && !names.contains(&m) {
                return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("没有用户 {m}", m)));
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
