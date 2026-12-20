// Working copy format: telling an old or new working copy from a broken one, and `svn upgrade`.
// OpenSvn original code. svn stays the authority: the format numbers come from svn's own error text
// (E155036 / E155021) or from `PRAGMA user_version` of wc.db, which is only read.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde::Serialize;

use crate::svn::error::{AccessExtra, CommandError, ErrorKind};
use crate::svn::executor::{execute_svn_stream, local_svn_version, SvnError};

/// The format number inside `(format 29)`.
pub fn parse_format(text: &str) -> Option<u32> {
    let at = text.find("(format ")? + "(format ".len();
    let digits: String = text[at..].chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// `1.14.5` of `client version '1.14.5 (r1922182)'`.
pub fn parse_client_version(text: &str) -> Option<String> {
    let at = text.find("client version '")? + "client version '".len();
    let version: String = text[at..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    (!version.is_empty()).then_some(version)
}

/// `expects format 31`.
pub fn parse_expected_format(text: &str) -> Option<u32> {
    let at = text.find("(expects format ")? + "(expects format ".len();
    let digits: String = text[at..].chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// The svn versions that use a working copy format, as the design shows them.
pub fn svn_versions_for_format(format: u32) -> Option<&'static str> {
    match format {
        0..=12 => Some("1.6 及更早"),
        29 | 30 => Some("1.7"),
        31 => Some("1.8 到 1.14"),
        _ => None,
    }
}

/// The format a given svn version works with (`1.14.5` -> 31).
pub fn format_for_svn_version(version: &str) -> Option<u32> {
    let mut parts = version.split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next()?.parse().ok()?;
    match (major, minor) {
        (1, 0..=6) => Some(10),
        (1, 7) => Some(29),
        (1, 8..) => Some(31),
        _ => None,
    }
}

/// Add the format details to a classified `wc_too_old` / `wc_too_new` error.
pub fn annotate(error: &mut CommandError, text: &str) {
    if !matches!(error.kind, ErrorKind::WcTooOld | ErrorKind::WcTooNew) {
        return;
    }
    let wc_format = parse_format(text);
    let svn_version = parse_client_version(text).or_else(local_svn_version);
    let expected = parse_expected_format(text).or_else(|| svn_version.as_deref().and_then(format_for_svn_version));
    let details = AccessExtra {
        wc_format,
        expected_format: expected,
        wc_svn_version: wc_format.and_then(svn_versions_for_format).map(str::to_string),
        svn_version,
        ..AccessExtra::default()
    };
    error.access = Some(Box::new(details));
}

// ---- reading the format from disk ------------------------------------------------------

/// The working copy root above (or at) `path`: the nearest directory with a `.svn` directory.
pub fn wc_root_of(path: &Path) -> Option<PathBuf> {
    path.ancestors().find(|dir| dir.join(".svn").is_dir()).map(Path::to_path_buf)
}

/// `PRAGMA user_version` of `<root>/.svn/wc.db` (opened read-only), or the first line of
/// `.svn/entries` of a working copy from before svn 1.7.
pub fn read_format(root: &Path) -> Option<u32> {
    let db = root.join(".svn").join("wc.db");
    if db.is_file() {
        let conn = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).ok()?;
        return u32::try_from(version).ok();
    }
    let entries = std::fs::read_to_string(root.join(".svn").join("entries")).ok()?;
    entries.lines().next()?.trim().parse().ok()
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct WcFormat {
    pub wc_root: String,
    pub format: u32,
    /// The format the local svn works with.
    pub expected_format: Option<u32>,
    pub svn_version: Option<String>,
    pub wc_svn_version: Option<String>,
    /// `ok`, `too_old` or `too_new`.
    pub state: &'static str,
}

/// Compare the format of the working copy at `path` with what the local svn works with. Reads two
/// small files; svn is not run, so this is cheap enough for every workspace in the sidebar.
pub fn check(path: &str) -> Result<WcFormat, CommandError> {
    let root = wc_root_of(Path::new(path)).ok_or_else(|| CommandError::with_kind(ErrorKind::NotWorkingCopy, format!("不是工作副本：{path}")))?;
    let format = read_format(&root).ok_or_else(|| CommandError::other("读不出工作副本的格式"))?;
    let svn_version = local_svn_version();
    let expected = svn_version.as_deref().and_then(format_for_svn_version);
    let state = match expected {
        Some(e) if format < e => "too_old",
        Some(e) if format > e => "too_new",
        _ => "ok",
    };
    Ok(WcFormat {
        wc_root: root.to_string_lossy().into_owned(),
        format,
        expected_format: expected,
        svn_version,
        wc_svn_version: svn_versions_for_format(format).map(str::to_string),
        state,
    })
}

// ---- upgrade -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct UpgradeResult {
    /// How many `Upgraded '<path>'` lines svn printed.
    pub upgraded: u32,
    pub format_before: Option<u32>,
    pub format_after: Option<u32>,
}

/// A line of `svn upgrade` output about one directory: `Upgraded 'path'`.
pub fn upgraded_path(line: &str) -> Option<&str> {
    let rest = line.trim().strip_prefix("Upgraded '")?;
    rest.strip_suffix('\'')
}

/// Run `svn upgrade` in the working copy at `path`; `on_line(line, count)` sees each output line.
/// A failed upgrade leaves the working copy as it was; E155004 (a lock of the old format only the
/// svn that made it can clean) says so in the error.
pub async fn upgrade(path: &str, mut on_line: impl FnMut(&str, u32)) -> Result<UpgradeResult, CommandError> {
    let root = wc_root_of(Path::new(path)).unwrap_or_else(|| PathBuf::from(path));
    let before = read_format(&root);
    // svn upgrade aborts (an assertion) on a working copy newer than itself: say so here instead.
    if let (Some(format), Some(expected)) = (before, local_svn_version().as_deref().and_then(format_for_svn_version)) {
        if format > expected {
            let text = format!("svn: E155021: This client is too old to work with the working copy at\n'{}' (format {format}).\nYou need to get a newer Subversion client.\n", root.display());
            return Err(CommandError::from(SvnError::CommandFailed(text)));
        }
    }
    let mut count = 0u32;
    let result = execute_svn_stream(&["upgrade"], Some(path), None, None, |line| {
        if upgraded_path(line).is_some() {
            count += 1;
        }
        on_line(line, count);
    })
    .await;
    match result {
        Ok(_) => Ok(UpgradeResult { upgraded: count, format_before: before, format_after: read_format(&root) }),
        Err(error) => Err(upgrade_error(error, before)),
    }
}

fn upgrade_error(error: SvnError, format: Option<u32>) -> CommandError {
    let locked = matches!(&error, SvnError::CommandFailed(text) if text.contains("E155004"));
    let mut failure = CommandError::from(error);
    if locked || failure.kind == ErrorKind::Locked {
        let old = format.and_then(svn_versions_for_format).map(str::to_string);
        failure = failure.with_access(|a| {
            a.wc_format = format;
            a.wc_svn_version = old;
            a.needs_old_svn_cleanup = Some(true);
            a.old_svn_command = Some("svn cleanup".to_string());
            a.svn_version = local_svn_version();
        });
    } else if failure.access.is_none() {
        failure = failure.with_access(|a| {
            a.wc_format = format;
            a.svn_version = local_svn_version();
        });
    }
    failure
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::svn::executor::SvnError;

    const OLD: &str = "svn: E155036: Please see the 'svn upgrade' command\nsvn: E155036: The working copy at '/w/wc'\nis too old (format 29) to work with client version '1.14.5 (r1922182)' (expects format 31). You need to upgrade the working copy first.\n";
    const NEW: &str = "svn: E155021: This client is too old to work with the working copy at\n'/w/wc' (format 32).\nYou need to get a newer Subversion client. For more details, see\n  http://subversion.apache.org/faq.html#working-copy-format-change\n";

    #[test]
    fn too_old_names_the_format_and_both_versions() {
        let error = CommandError::from(SvnError::CommandFailed(OLD.into()));
        assert_eq!(error.kind, ErrorKind::WcTooOld);
        assert_eq!(error.code.as_deref(), Some("E155036"));
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["kind"], "wc_too_old");
        assert_eq!(json["wc_format"], 29);
        assert_eq!(json["expected_format"], 31);
        assert_eq!(json["svn_version"], "1.14.5");
        assert_eq!(json["wc_svn_version"], "1.7");
    }

    #[test]
    fn too_new_names_the_format_and_the_local_svn() {
        let error = CommandError::from(SvnError::CommandFailed(NEW.into()));
        assert_eq!(error.kind, ErrorKind::WcTooNew);
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["kind"], "wc_too_new");
        assert_eq!(json["wc_format"], 32);
        // Nothing is known about the svn that wrote format 32.
        assert!(json.get("wc_svn_version").is_none());
        // The local svn version comes from `svn --version`, whatever it is here.
        assert!(json["svn_version"].as_str().is_none_or(|v| v.starts_with("1.")));
        assert_eq!(json["expected_format"], 31);
    }

    #[test]
    fn format_tables() {
        assert_eq!(svn_versions_for_format(10), Some("1.6 及更早"));
        assert_eq!(svn_versions_for_format(31), Some("1.8 到 1.14"));
        assert_eq!(svn_versions_for_format(32), None);
        assert_eq!(format_for_svn_version("1.14.5"), Some(31));
        assert_eq!(format_for_svn_version("1.7.22"), Some(29));
        assert_eq!(upgraded_path("Upgraded 'wc/a'"), Some("wc/a"));
        assert_eq!(upgraded_path("Skipped 'x'"), None);
    }

    #[test]
    fn a_failed_upgrade_with_an_old_lock_says_which_svn_has_to_clean_it() {
        let text = "svn: E155004: Working copy '/w/wc' locked.\nsvn: E155004: run 'svn cleanup' to remove locks\n";
        let error = upgrade_error(SvnError::CommandFailed(text.into()), Some(29));
        assert_eq!(error.kind, ErrorKind::Locked);
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["needs_old_svn_cleanup"], true);
        assert_eq!(json["old_svn_command"], "svn cleanup");
        assert_eq!(json["wc_format"], 29);
        assert_eq!(json["wc_svn_version"], "1.7");
        // Another failure carries the format but no cleanup hint.
        let other = upgrade_error(SvnError::CommandFailed("svn: E155016: The working copy database is corrupt\n".into()), Some(29));
        let json = serde_json::to_value(&other).unwrap();
        assert!(json.get("needs_old_svn_cleanup").is_none());
        assert_eq!(json["wc_format"], 29);
    }
}
