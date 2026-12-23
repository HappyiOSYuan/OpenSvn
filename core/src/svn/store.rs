// App-config persistence: commit-message history and the workspace list.
// Every function takes the config directory so tests can use a temp dir.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::diffplus::DiffOptions;
use super::executor::SvnError;
use crate::ext_tools::ExtToolsSettings;
use super::operations;

pub const MESSAGE_HISTORY_FILE: &str = "message_history.json";
pub const WORKSPACES_FILE: &str = "workspaces.json";
const MESSAGE_HISTORY_LIMIT: usize = 20;

fn read_json<T: for<'de> Deserialize<'de> + Default>(file: &Path) -> T {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_json<T: Serialize>(dir: &Path, name: &str, value: &T) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| tr!("无法创建配置目录：{e}", e))?;
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    // Write then rename so a crash never leaves a half-written file.
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| tr!("无法写入 {name}：{e}", name, e))?;
    std::fs::rename(&tmp, dir.join(name)).map_err(|e| tr!("无法写入 {name}：{e}", name, e))
}

// ---- commit message history -------------------------------------------------

/// One remembered commit message. Older files held plain strings; those load with no
/// revision and no time.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MessageEntry {
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
    /// When it was committed, as an svn-style UTC date (`2026-12-15T14:37:09Z`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
}

impl<'de> Deserialize<'de> for MessageEntry {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Text(String),
            Full { message: String, revision: Option<u64>, date: Option<String> },
        }
        Ok(match Raw::deserialize(d)? {
            Raw::Text(message) => MessageEntry { message, revision: None, date: None },
            Raw::Full { message, revision, date } => MessageEntry { message, revision, date },
        })
    }
}

pub fn message_history(dir: &Path) -> Vec<MessageEntry> {
    let mut list: Vec<MessageEntry> = read_json(&dir.join(MESSAGE_HISTORY_FILE));
    list.truncate(MESSAGE_HISTORY_LIMIT);
    list
}

/// Remember a committed message (newest first, no duplicates). `revision` is the
/// revision it produced; the time is now.
pub fn push_message(dir: &Path, message: &str, revision: Option<u64>) -> Result<(), String> {
    push_message_at(dir, message, revision, Some(utc_now()))
}

fn push_message_at(dir: &Path, message: &str, revision: Option<u64>, date: Option<String>) -> Result<(), String> {
    let message = message.trim();
    if message.is_empty() {
        return Ok(());
    }
    let mut list = message_history(dir);
    list.retain(|m| m.message != message);
    list.insert(0, MessageEntry { message: message.to_string(), revision, date });
    list.truncate(MESSAGE_HISTORY_LIMIT);
    write_json(dir, MESSAGE_HISTORY_FILE, &list)
}

/// The current time as `YYYY-MM-DDTHH:MM:SSZ`.
pub(crate) fn utc_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_utc(secs)
}

pub(crate) fn format_utc(secs: i64) -> String {
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

// ---- trusted server certificates ---------------------------------------------

pub const TRUSTED_CERTS_FILE: &str = "trusted_certs.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrustedCert {
    pub host: String,
    pub fingerprint: String,
}

pub fn trusted_certs(dir: &Path) -> Vec<TrustedCert> {
    read_json(&dir.join(TRUSTED_CERTS_FILE))
}

/// Remember `fingerprint` for `host`; a new fingerprint replaces the old one.
pub fn add_trusted_cert(dir: &Path, host: &str, fingerprint: &str) -> Result<(), String> {
    let host = host.trim().to_ascii_lowercase();
    let mut list = trusted_certs(dir);
    list.retain(|c| c.host != host);
    list.push(TrustedCert { host, fingerprint: fingerprint.trim().to_string() });
    write_json(dir, TRUSTED_CERTS_FILE, &list)
}

// ---- settings ----------------------------------------------------------------

pub const SETTINGS_FILE: &str = "settings.json";
/// Where the custom svn path lived before it moved into `settings.json`.
pub const LEGACY_SVN_PATH_FILE: &str = "svn_path.txt";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Settings {
    /// `system`, `light` or `dark`.
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub svn_path: Option<String>,
    /// How long local snapshots are kept: 7, 14 or 30 days.
    #[serde(default = "default_retention_days")]
    pub snapshot_retention_days: u32,
    /// Space limit of the snapshots of one working copy: 200, 500 or 1024 MB.
    #[serde(default = "default_quota_mb")]
    pub snapshot_quota_mb: u64,
    /// Watch working copies for file changes and re-check only the changed files.
    #[serde(default = "default_auto_refresh")]
    pub auto_refresh: bool,
    /// The diff view's switches (ignore whitespace / line ends), shared by every view.
    #[serde(default)]
    pub diff_options: DiffOptions,
    /// The external compare / merge tool choice.
    #[serde(default)]
    pub ext_tools: ExtToolsSettings,
    /// The ssh program svn+ssh uses.
    #[serde(default)]
    pub ssh_program: crate::access::sshconn::SshProgram,
    /// Issue tracker rules typed in on this computer, by working copy root.
    #[serde(default)]
    pub bugtraq_manual: std::collections::BTreeMap<String, crate::access::bugtraq::ManualRule>,
    /// How long the command log keeps records without a note: 7, 30 or 90 days.
    #[serde(default = "default_cmdlog_days")]
    pub cmdlog_retention_days: u32,
    /// The terminal "open in terminal" uses (`terminal`, `iterm`, `windows_terminal`, `powershell`, `cmd`);
    /// None is the platform's default.
    #[serde(default)]
    pub terminal_app: Option<String>,
    /// Look for files the server would conflict with before an update and let the user choose per file.
    #[serde(default = "default_true")]
    pub update_preflight: bool,
}

fn default_true() -> bool {
    true
}

fn default_cmdlog_days() -> u32 {
    crate::extras::cmdlog::DEFAULT_RETENTION_DAYS
}

fn default_auto_refresh() -> bool {
    true
}

pub const SNAPSHOT_RETENTION_CHOICES: [u32; 3] = [7, 14, 30];
pub const SNAPSHOT_QUOTA_CHOICES: [u64; 3] = [200, 500, 1024];

fn default_retention_days() -> u32 {
    14
}

fn default_quota_mb() -> u64 {
    500
}

fn default_theme() -> String {
    "system".into()
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: default_theme(),
            svn_path: None,
            snapshot_retention_days: default_retention_days(),
            snapshot_quota_mb: default_quota_mb(),
            auto_refresh: default_auto_refresh(),
            diff_options: DiffOptions::default(),
            ext_tools: ExtToolsSettings::default(),
            ssh_program: Default::default(),
            bugtraq_manual: Default::default(),
            cmdlog_retention_days: default_cmdlog_days(),
            terminal_app: None,
            update_preflight: true,
        }
    }
}

/// Read the settings. A leftover `svn_path.txt` is merged in (the file wins only
/// when `settings.json` has no path) and then deleted.
pub fn load_settings(dir: &Path) -> Settings {
    let mut settings: Settings = read_json(&dir.join(SETTINGS_FILE));
    if !matches!(settings.theme.as_str(), "system" | "light" | "dark") {
        settings.theme = default_theme();
    }
    if !SNAPSHOT_RETENTION_CHOICES.contains(&settings.snapshot_retention_days) {
        settings.snapshot_retention_days = default_retention_days();
    }
    if !SNAPSHOT_QUOTA_CHOICES.contains(&settings.snapshot_quota_mb) {
        settings.snapshot_quota_mb = default_quota_mb();
    }
    let legacy = dir.join(LEGACY_SVN_PATH_FILE);
    if legacy.is_file() {
        let old = std::fs::read_to_string(&legacy)
            .ok()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
        if settings.svn_path.is_none() {
            settings.svn_path = old;
        }
        if write_json(dir, SETTINGS_FILE, &settings).is_ok() {
            let _ = std::fs::remove_file(&legacy);
        }
    }
    settings
}

pub fn save_settings(dir: &Path, settings: &Settings) -> Result<(), String> {
    write_json(dir, SETTINGS_FILE, settings)
}

/// Apply a JSON patch: `theme` (string) and `svn_path` (string, or null / empty
/// to clear). Unknown keys are ignored; invalid values are an error.
pub fn apply_settings_patch(
    current: &Settings,
    patch: &serde_json::Value,
) -> Result<Settings, String> {
    let mut next = current.clone();
    let Some(map) = patch.as_object() else {
        return Err(tr!("设置补丁必须是对象"));
    };
    if let Some(theme) = map.get("theme") {
        match theme.as_str() {
            Some(t @ ("system" | "light" | "dark")) => next.theme = t.to_string(),
            _ => return Err(tr!("theme 只能是 system、light 或 dark")),
        }
    }
    if let Some(days) = map.get("snapshot_retention_days") {
        match days.as_u64().and_then(|d| u32::try_from(d).ok()) {
            Some(d) if SNAPSHOT_RETENTION_CHOICES.contains(&d) => next.snapshot_retention_days = d,
            _ => return Err(tr!("snapshot_retention_days 只能是 7、14 或 30")),
        }
    }
    if let Some(quota) = map.get("snapshot_quota_mb") {
        match quota.as_u64() {
            Some(q) if SNAPSHOT_QUOTA_CHOICES.contains(&q) => next.snapshot_quota_mb = q,
            _ => return Err(tr!("snapshot_quota_mb 只能是 200、500 或 1024")),
        }
    }
    if let Some(on) = map.get("auto_refresh") {
        match on.as_bool() {
            Some(b) => next.auto_refresh = b,
            None => return Err(tr!("auto_refresh 必须是布尔值")),
        }
    }
    if let Some(options) = map.get("diff_options") {
        let Some(fields) = options.as_object() else { return Err(tr!("diff_options 必须是对象")) };
        for (key, slot) in [("ignore_space", &mut next.diff_options.ignore_space), ("ignore_eol", &mut next.diff_options.ignore_eol)] {
            match fields.get(key) {
                None => {}
                Some(serde_json::Value::Bool(b)) => *slot = *b,
                Some(_) => return Err(tr!("diff_options.{key} 必须是布尔值", key)),
            }
        }
    }
    if let Some(tools) = map.get("ext_tools") {
        next.ext_tools = crate::ext_tools::apply_patch(&next.ext_tools, tools)?;
    }
    if let Some(program) = map.get("ssh_program") {
        next.ssh_program = crate::access::sshconn::apply_patch(&next.ssh_program, program)?;
    }
    if let Some(days) = map.get("cmdlog_retention_days") {
        match days.as_u64().and_then(|d| u32::try_from(d).ok()) {
            Some(d) if crate::extras::cmdlog::RETENTION_CHOICES.contains(&d) => next.cmdlog_retention_days = d,
            _ => return Err(tr!("cmdlog_retention_days 只能是 7、30 或 90")),
        }
    }
    if let Some(app) = map.get("terminal_app") {
        next.terminal_app = match app {
            serde_json::Value::Null => None,
            serde_json::Value::String(a) if crate::extras::terminal::KNOWN.contains(&a.as_str()) => Some(a.clone()),
            serde_json::Value::String(a) if a.is_empty() => None,
            _ => return Err(tr!("terminal_app 只能是 terminal、iterm、windows_terminal、powershell、cmd 或 null")),
        };
    }
    if let Some(on) = map.get("update_preflight") {
        match on.as_bool() {
            Some(b) => next.update_preflight = b,
            None => return Err(tr!("update_preflight 必须是布尔值")),
        }
    }
    if let Some(path) = map.get("svn_path") {
        next.svn_path = match path {
            serde_json::Value::Null => None,
            serde_json::Value::String(p) => {
                let p = p.trim();
                (!p.is_empty()).then(|| p.to_string())
            }
            _ => return Err(tr!("svn_path 必须是字符串或 null")),
        };
    }
    Ok(next)
}

// ---- workspaces -------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Workspace {
    pub path: String,
    pub name: String,
    /// Unix time in milliseconds.
    pub added_at: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct WorkspaceEntry {
    pub path: String,
    pub name: String,
    pub added_at: u64,
    /// The folder is not there any more.
    pub missing: bool,
    pub url: Option<String>,
    pub revision: Option<u64>,
    /// `trunk`, `branches/xxx` or `tags/xxx`; None when the URL has none of them.
    pub branch: Option<String>,
    pub error: Option<crate::svn::error::CommandError>,
}

pub fn workspaces(dir: &Path) -> Vec<Workspace> {
    read_json(&dir.join(WORKSPACES_FILE))
}

fn clean_path(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.len() > 1 {
        trimmed.trim_end_matches(['/', '\\']).to_string()
    } else {
        trimmed.to_string()
    }
}

/// Verify `path` is a working copy and remember it. Adding twice keeps one entry.
pub async fn add_workspace(dir: &Path, path: &str) -> Result<Workspace, SvnError> {
    let path = clean_path(path);
    if !Path::new(&path).is_dir() {
        return Err(SvnError::InvalidArguments(tr!("目录不存在：{path}", path)));
    }
    // A working copy from an older or newer svn is still one: it is listed so it can be upgraded.
    match operations::info(&path).await {
        Err(SvnError::CommandFailed(text)) if text.contains("E155036") || text.contains("E155021") => {}
        other => {
            other?;
        }
    }
    let mut list = workspaces(dir);
    if let Some(existing) = list.iter().find(|w| w.path == path) {
        return Ok(existing.clone());
    }
    let name = Path::new(&path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.clone());
    let added_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let workspace = Workspace { path, name, added_at };
    list.push(workspace.clone());
    write_json(dir, WORKSPACES_FILE, &list).map_err(SvnError::CommandFailed)?;
    Ok(workspace)
}

pub fn remove_workspace(dir: &Path, path: &str) -> Result<(), String> {
    let path = clean_path(path);
    let mut list = workspaces(dir);
    let before = list.len();
    list.retain(|w| w.path != path);
    if list.len() == before {
        return Ok(());
    }
    write_json(dir, WORKSPACES_FILE, &list)
}

pub async fn describe(workspace: Workspace) -> WorkspaceEntry {
    let mut entry = WorkspaceEntry {
        path: workspace.path.clone(),
        name: workspace.name,
        added_at: workspace.added_at,
        missing: false,
        url: None,
        revision: None,
        branch: None,
        error: None,
    };
    if !Path::new(&workspace.path).is_dir() {
        entry.missing = true;
        entry.error = Some(tr!("目录不存在：{path}", path = workspace.path).into());
        return entry;
    }
    match operations::info(&workspace.path).await {
        Ok(info) => {
            entry.branch = branch_short_name(&info.url, &info.repository_root);
            entry.url = Some(info.url);
            entry.revision = Some(info.revision);
        }
        Err(e) => entry.error = Some(e.into()),
    }
    entry
}

pub async fn list_workspaces(dir: &Path) -> Vec<WorkspaceEntry> {
    let tasks: Vec<_> = workspaces(dir)
        .into_iter()
        .map(|w| tokio::spawn(describe(w)))
        .collect();
    let mut entries = Vec::new();
    for task in tasks {
        if let Ok(entry) = task.await {
            entries.push(entry);
        }
    }
    entries
}

pub(crate) fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(v) = std::str::from_utf8(&bytes[i + 1..i + 3])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `trunk` / `branches/xxx` / `tags/xxx` from the URL relative to the repo root.
pub fn branch_short_name(url: &str, repository_root: &str) -> Option<String> {
    let relative = url.strip_prefix(repository_root.trim_end_matches('/'))?;
    let relative = percent_decode(relative);
    let parts: Vec<&str> = relative.split('/').filter(|p| !p.is_empty()).collect();
    for (i, part) in parts.iter().enumerate() {
        match *part {
            "trunk" => return Some("trunk".into()),
            "branches" | "tags" => {
                return parts.get(i + 1).map(|name| format!("{part}/{name}"));
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_names() {
        let root = "file:///repo";
        assert_eq!(branch_short_name("file:///repo/trunk", root).as_deref(), Some("trunk"));
        assert_eq!(branch_short_name("file:///repo/proj/trunk/src", root).as_deref(), Some("trunk"));
        assert_eq!(
            branch_short_name("file:///repo/branches/3.9", root).as_deref(),
            Some("branches/3.9")
        );
        assert_eq!(
            branch_short_name("file:///repo/tags/v%E4%B8%80/x", root).as_deref(),
            Some("tags/v一")
        );
        assert_eq!(branch_short_name("file:///repo", root), None);
        assert_eq!(branch_short_name("file:///repo/other", root), None);
    }

    #[test]
    fn message_history_dedupes_and_caps() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..25 {
            push_message(dir.path(), &format!("说明 {i}"), Some(100 + i)).unwrap();
        }
        push_message(dir.path(), "说明 20", Some(200)).unwrap();
        push_message(dir.path(), "   ", None).unwrap();
        let list = message_history(dir.path());
        assert_eq!(list.len(), 20);
        assert_eq!((list[0].message.as_str(), list[0].revision), ("说明 20", Some(200)));
        assert_eq!(list[1].message, "说明 24");
        assert_eq!(list.iter().filter(|m| m.message == "说明 20").count(), 1);
        let date = list[0].date.as_deref().unwrap();
        assert!(date.len() == 20 && date.ends_with('Z') && date.as_bytes()[10] == b'T', "{date}");
    }

    #[test]
    fn message_history_reads_the_old_string_format() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(MESSAGE_HISTORY_FILE), r#"["旧说明一", {"message": "新说明", "revision": 7}]"#).unwrap();
        let list = message_history(dir.path());
        assert_eq!(list[0], MessageEntry { message: "旧说明一".into(), revision: None, date: None });
        assert_eq!(list[1], MessageEntry { message: "新说明".into(), revision: Some(7), date: None });
        push_message_at(dir.path(), "旧说明一", Some(8), Some("2026-12-15T14:37:09Z".into())).unwrap();
        let list = message_history(dir.path());
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].date.as_deref(), Some("2026-12-15T14:37:09Z"));
        // The file is rewritten in the new shape and reads back the same.
        assert_eq!(message_history(dir.path()), list);
    }

    #[test]
    fn utc_now_formats_the_epoch_dates() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(1_797_345_429), "2026-12-15T14:37:09Z");
        assert_eq!(format_utc(951_782_400 + 86_399), "2000-02-29T23:59:59Z");
    }

    #[test]
    fn settings_default_roundtrip_and_patch() {
        let dir = tempfile::tempdir().unwrap();
        let defaults = load_settings(dir.path());
        assert_eq!(
            defaults,
            Settings { theme: "system".into(), svn_path: None, snapshot_retention_days: 14, snapshot_quota_mb: 500, auto_refresh: true, ..Settings::default() }
        );
        let off = apply_settings_patch(&defaults, &serde_json::json!({ "auto_refresh": false })).unwrap();
        assert!(!off.auto_refresh);
        assert!(apply_settings_patch(&defaults, &serde_json::json!({ "auto_refresh": "no" })).is_err());
        let next = apply_settings_patch(
            &defaults,
            &serde_json::json!({ "theme": "dark", "svn_path": " /opt/svn " }),
        )
        .unwrap();
        save_settings(dir.path(), &next).unwrap();
        let loaded = load_settings(dir.path());
        assert_eq!((loaded.theme.as_str(), loaded.svn_path.as_deref()), ("dark", Some("/opt/svn")));
        // Only the given keys change; null clears the path.
        let cleared = apply_settings_patch(&loaded, &serde_json::json!({ "svn_path": null })).unwrap();
        assert_eq!((cleared.theme.as_str(), cleared.svn_path), ("dark", None));
        assert!(apply_settings_patch(&loaded, &serde_json::json!({ "theme": "pink" })).is_err());
        assert!(apply_settings_patch(&loaded, &serde_json::json!({ "svn_path": 3 })).is_err());
        assert!(apply_settings_patch(&loaded, &serde_json::json!("x")).is_err());
        let tuned = apply_settings_patch(
            &loaded,
            &serde_json::json!({ "snapshot_retention_days": 30, "snapshot_quota_mb": 1024 }),
        )
        .unwrap();
        assert_eq!((tuned.snapshot_retention_days, tuned.snapshot_quota_mb), (30, 1024));
        assert!(apply_settings_patch(&loaded, &serde_json::json!({ "snapshot_retention_days": 5 })).is_err());
        assert!(apply_settings_patch(&loaded, &serde_json::json!({ "snapshot_quota_mb": "500" })).is_err());
    }

    #[test]
    fn legacy_svn_path_file_is_migrated_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(LEGACY_SVN_PATH_FILE), "  /usr/local/bin/svn\n").unwrap();
        let settings = load_settings(dir.path());
        assert_eq!(settings.svn_path.as_deref(), Some("/usr/local/bin/svn"));
        assert!(!dir.path().join(LEGACY_SVN_PATH_FILE).exists());
        assert!(dir.path().join(SETTINGS_FILE).is_file());
        assert_eq!(load_settings(dir.path()).svn_path.as_deref(), Some("/usr/local/bin/svn"));

        // settings.json already has a path: it wins, the old file is still removed.
        let dir = tempfile::tempdir().unwrap();
        save_settings(dir.path(), &Settings { theme: "light".into(), svn_path: Some("/new".into()), ..Settings::default() }).unwrap();
        std::fs::write(dir.path().join(LEGACY_SVN_PATH_FILE), "/old").unwrap();
        let settings = load_settings(dir.path());
        assert_eq!((settings.theme.as_str(), settings.svn_path.as_deref()), ("light", Some("/new")));
        assert!(!dir.path().join(LEGACY_SVN_PATH_FILE).exists());
    }

    #[test]
    fn trusted_certs_replace_by_host() {
        let dir = tempfile::tempdir().unwrap();
        assert!(trusted_certs(dir.path()).is_empty());
        add_trusted_cert(dir.path(), "Svn.Test", "AA").unwrap();
        add_trusted_cert(dir.path(), "other", "BB").unwrap();
        add_trusted_cert(dir.path(), "svn.test", "CC").unwrap();
        let list = trusted_certs(dir.path());
        assert_eq!(list.len(), 2);
        assert!(list.contains(&TrustedCert { host: "svn.test".into(), fingerprint: "CC".into() }));
    }

    #[test]
    fn missing_or_corrupt_files_read_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert!(message_history(dir.path()).is_empty());
        assert!(workspaces(dir.path()).is_empty());
        std::fs::write(dir.path().join(WORKSPACES_FILE), "not json").unwrap();
        assert!(workspaces(dir.path()).is_empty());
    }
}
