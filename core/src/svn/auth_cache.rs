// Saved svn logins: list and remove entries of svn's authentication cache.
//
// `svn auth` has no `--xml` output. This is the only place in the project that
// parses svn's plain text output: a stable block format, one block per
// credential, separated by a line of 72 dashes.

use serde::Serialize;

use super::executor::{execute_svn, SvnError};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SavedAccount {
    pub realm: String,
    /// The address inside `<...>` of the realm, or the whole realm when there is none.
    pub server: String,
    pub username: String,
    /// `keychain`, `wincrypt`, `simple`, ... as reported by svn; empty when absent.
    pub password_cache: String,
}

const SEPARATOR: &str = "------------------------------------------------------------------------";

/// Only `svn.simple` entries (user name + password) are returned.
pub fn parse_auth_list(text: &str) -> Vec<SavedAccount> {
    let mut accounts = Vec::new();
    let mut block: Vec<&str> = Vec::new();
    let blocks = text.lines().map(str::trim_end).chain(std::iter::once(SEPARATOR));
    for line in blocks {
        if line.trim() != SEPARATOR {
            block.push(line);
            continue;
        }
        if let Some(account) = parse_block(&block) {
            accounts.push(account);
        }
        block.clear();
    }
    accounts
}

fn field<'a>(block: &[&'a str], key: &str) -> Option<&'a str> {
    block.iter().find_map(|line| {
        let rest = line.strip_prefix(key)?.strip_prefix(':')?;
        Some(rest.trim())
    })
}

fn parse_block(block: &[&str]) -> Option<SavedAccount> {
    if field(block, "Credential kind")? != "svn.simple" {
        return None;
    }
    let realm = field(block, "Authentication realm")?.to_string();
    let username = field(block, "Username").unwrap_or_default().to_string();
    Some(SavedAccount {
        server: server_of(&realm),
        realm,
        username,
        password_cache: field(block, "Password cache").unwrap_or_default().to_string(),
    })
}

/// `<https://svn.example.com:443> Repo` -> `https://svn.example.com:443`.
fn server_of(realm: &str) -> String {
    if let (Some(start), Some(end)) = (realm.find('<'), realm.find('>')) {
        if start < end && end > start + 1 {
            return realm[start + 1..end].to_string();
        }
    }
    realm.to_string()
}

/// Escape glob characters so `svn auth --remove` matches the realm literally.
pub fn escape_glob(realm: &str) -> String {
    let mut out = String::with_capacity(realm.len());
    for c in realm.chars() {
        match c {
            '*' => out.push_str("[*]"),
            '?' => out.push_str("[?]"),
            '[' => out.push_str("[[]"),
            ']' => out.push_str("[]]"),
            _ => out.push(c),
        }
    }
    out
}

pub async fn list() -> Result<Vec<SavedAccount>, SvnError> {
    match execute_svn(&["auth"], None).await {
        Ok(text) => Ok(parse_auth_list(&text)),
        // Nothing cached: svn reports it as an error, which is just an empty list here.
        Err(SvnError::CommandFailed(text)) if text.contains("E200009") => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

pub async fn remove(realm: &str, username: &str) -> Result<(), SvnError> {
    let matches = list()
        .await?
        .into_iter()
        .filter(|a| a.realm == realm && a.username == username)
        .count();
    if matches != 1 {
        return Err(SvnError::InvalidArguments(format!(
            "没有找到唯一匹配的已保存账号：{username} @ {realm}"
        )));
    }
    let pattern = escape_glob(realm);
    execute_svn(&["auth", "--remove", pattern.as_str()], None).await?;
    #[cfg(target_os = "macos")]
    delete_keychain_item(realm, username).await;
    Ok(())
}

/// svn keeps the password in a generic keychain item (service = realm, account =
/// user name). A missing item is fine.
#[cfg(target_os = "macos")]
async fn delete_keychain_item(realm: &str, username: &str) {
    let _ = tokio::process::Command::new("security")
        .args(["delete-generic-password", "-s", realm, "-a", username])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .status()
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIXED: &str = "\
------------------------------------------------------------------------
Credential kind: svn.simple
Authentication realm: <https://svn.example.com:443> Company Repo
Password cache: keychain
Username: alice

------------------------------------------------------------------------
Credential kind: svn.username
Authentication realm: 84112a78-ed53-4500-be6c-6b2a6a03c09a
Username: alice

------------------------------------------------------------------------
Credential kind: svn.ssl.server
Authentication realm: https://svn.example.com:443
Hostname: svn.example.com

------------------------------------------------------------------------
Credential kind: svn.simple
Authentication realm: <svn://10.0.0.8:3690> 40159636-5366-45f4-bfe1-1dd1706b5fd5
Password cache: wincrypt
Username: 陈思琪
";

    #[test]
    fn keeps_only_simple_credentials() {
        let list = parse_auth_list(MIXED);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].server, "https://svn.example.com:443");
        assert_eq!(list[0].username, "alice");
        assert_eq!(list[0].password_cache, "keychain");
        assert_eq!(list[1].server, "svn://10.0.0.8:3690");
        assert_eq!(list[1].username, "陈思琪");
        assert_eq!(list[1].password_cache, "wincrypt");
    }

    #[test]
    fn realm_with_glob_characters_and_no_brackets() {
        let text = "\
------------------------------------------------------------------------
Credential kind: svn.simple
Authentication realm: <https://h> Repo * [dev]?
Username: bob
";
        let list = parse_auth_list(text);
        assert_eq!(list[0].realm, "<https://h> Repo * [dev]?");
        assert_eq!(list[0].password_cache, "");
        assert_eq!(escape_glob(&list[0].realm), "<https://h> Repo [*] [[]dev[]][?]");
        let plain = "\
------------------------------------------------------------------------
Credential kind: svn.simple
Authentication realm: Subversion Repository
Username: bob
";
        assert_eq!(parse_auth_list(plain)[0].server, "Subversion Repository");
    }

    #[test]
    fn empty_output_is_empty_list() {
        assert!(parse_auth_list("").is_empty());
        assert!(parse_auth_list("\n\n").is_empty());
    }
}
