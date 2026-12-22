// Import a local folder into the repository (with a preview of what svn will skip) and export a
// clean copy of a repository URL (or of a working copy) to disk.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::{check_url, committed_revision, map_edit_error, message_file};
use crate::svn::branches::target_at;
use crate::svn::executor::{CancelHandle, SvnError};
use crate::svn::net::NetSession;

// ---- svn's ignore rules -------------------------------------------------------------

/// svn's default `global-ignores`.
pub const DEFAULT_GLOBAL_IGNORES: &str =
    "*.o *.lo *.la *.al .libs *.so *.so.[0-9]* *.a *.pyc *.pyo __pycache__ *.rej *~ #*# .#* .*.swp .DS_Store [Tt]humbs.db";

/// The user's svn configuration file (`~/.subversion/config`, `%APPDATA%\Subversion\config`).
pub fn user_config_file() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Subversion").join("config"))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".subversion").join("config"))
    }
}

/// The `global-ignores` value of `[miscellany]` in svn config text (continuation lines start with
/// white space). None when the setting is absent.
pub fn parse_global_ignores(config: &str) -> Option<String> {
    let mut in_section = false;
    let mut value: Option<String> = None;
    for line in config.lines() {
        let trimmed = line.trim();
        if let Some(rest) = value.as_mut() {
            if (line.starts_with(' ') || line.starts_with('\t')) && !trimmed.is_empty() && !trimmed.starts_with('#') {
                rest.push(' ');
                rest.push_str(trimmed);
                continue;
            }
            break;
        }
        if trimmed.starts_with('[') {
            in_section = trimmed.eq_ignore_ascii_case("[miscellany]");
            continue;
        }
        if !in_section || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if let Some((key, val)) = trimmed.split_once('=') {
            if key.trim().eq_ignore_ascii_case("global-ignores") {
                value = Some(val.trim().to_string());
            }
        }
    }
    value
}

/// The ignore patterns svn applies to an import and where they come from (`config` or `default`).
pub fn global_ignores(config_file: Option<&Path>) -> (Vec<String>, &'static str) {
    let from_file = config_file.and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| parse_global_ignores(&t));
    match from_file {
        Some(v) => (v.split_whitespace().map(str::to_string).collect(), "config"),
        None => (DEFAULT_GLOBAL_IGNORES.split_whitespace().map(str::to_string).collect(), "default"),
    }
}

/// `fnmatch(3)`: `*`, `?`, `[set]` / `[!set]` with ranges, backslash escapes.
pub fn fnmatch(pattern: &str, name: &str) -> bool {
    fn go(p: &[char], n: &[char]) -> bool {
        match p.first() {
            None => n.is_empty(),
            Some('*') => (0..=n.len()).any(|i| go(&p[1..], &n[i..])),
            Some('?') => !n.is_empty() && go(&p[1..], &n[1..]),
            Some('[') => {
                let Some(&c) = n.first() else { return false };
                let mut i = 1;
                let negate = matches!(p.get(i), Some('!') | Some('^'));
                if negate {
                    i += 1;
                }
                let mut hit = false;
                let mut first = true;
                while i < p.len() && (p[i] != ']' || first) {
                    first = false;
                    let lo = if p[i] == '\\' && i + 1 < p.len() {
                        i += 1;
                        p[i]
                    } else {
                        p[i]
                    };
                    if p.get(i + 1) == Some(&'-') && p.get(i + 2).is_some_and(|e| *e != ']') {
                        let hi = p[i + 2];
                        if lo <= c && c <= hi {
                            hit = true;
                        }
                        i += 3;
                    } else {
                        if lo == c {
                            hit = true;
                        }
                        i += 1;
                    }
                }
                if i >= p.len() {
                    // No closing bracket: the `[` is an ordinary character.
                    return c == '[' && go(&p[1..], &n[1..]);
                }
                hit != negate && go(&p[i + 1..], &n[1..])
            }
            Some('\\') if p.len() > 1 => n.first() == Some(&p[1]) && go(&p[2..], &n[1..]),
            Some(&c) => n.first() == Some(&c) && go(&p[1..], &n[1..]),
        }
    }
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    go(&p, &n)
}

// ---- import preview -----------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TopItem {
    pub name: String,
    /// `file` or `dir`.
    pub kind: String,
    /// Files that will be imported (a file counts 1).
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SkippedRule {
    pub rule: String,
    /// Files skipped by this rule (the files inside a skipped directory count).
    pub count: u64,
    /// A few of the skipped paths, relative to the folder.
    pub examples: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ImportPreview {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    /// The first level of what will be imported: directories first, then files, by name.
    pub top: Vec<TopItem>,
    pub skipped: Vec<SkippedRule>,
    pub skipped_files: u64,
    /// svn's `global-ignores` in force.
    pub rules: Vec<String>,
    /// `config` (the user's svn configuration) or `default`.
    pub rules_source: String,
    /// Ignore rules are off (`--no-ignore`): nothing is skipped.
    pub no_ignore: bool,
}

#[derive(Default)]
struct Counts {
    files: u64,
    dirs: u64,
    bytes: u64,
}

fn count_tree(dir: &Path) -> (u64, u64) {
    let (mut files, mut bytes) = (0, 0);
    if let Ok(read) = std::fs::read_dir(dir) {
        for entry in read.flatten() {
            match entry.file_type() {
                Ok(t) if t.is_dir() => {
                    let (f, b) = count_tree(&entry.path());
                    files += f;
                    bytes += b;
                }
                Ok(_) => {
                    files += 1;
                    bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
                }
                Err(_) => {}
            }
        }
    }
    (files, bytes)
}

struct Walk<'a> {
    rules: &'a [String],
    no_ignore: bool,
    totals: Counts,
    skipped: Vec<SkippedRule>,
}

impl Walk<'_> {
    fn rule_for(&self, name: &str) -> Option<&String> {
        if self.no_ignore {
            return None;
        }
        self.rules.iter().find(|r| fnmatch(r, name))
    }

    fn skip(&mut self, rule: &str, rel: &str, files: u64) {
        let at = match self.skipped.iter().position(|s| s.rule == rule) {
            Some(i) => i,
            None => {
                self.skipped.push(SkippedRule { rule: rule.to_string(), count: 0, examples: Vec::new() });
                self.skipped.len() - 1
            }
        };
        let entry = &mut self.skipped[at];
        entry.count += files;
        if entry.examples.len() < 5 {
            entry.examples.push(rel.to_string());
        }
    }

    /// Count what lies in `dir`; returns the files and bytes that will be imported from it.
    fn walk(&mut self, dir: &Path, rel: &str) -> (u64, u64) {
        let (mut files, mut bytes) = (0, 0);
        let Ok(read) = std::fs::read_dir(dir) else { return (0, 0) };
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".svn" {
                continue; // a working copy's own administrative directory is never imported
            }
            let path = entry.path();
            let rel_path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if let Some(rule) = self.rule_for(&name).cloned() {
                let n = if is_dir { count_tree(&path).0 } else { 1 };
                self.skip(&rule, &rel_path, n);
                continue;
            }
            if is_dir {
                self.totals.dirs += 1;
                let (f, b) = self.walk(&path, &rel_path);
                files += f;
                bytes += b;
            } else {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                self.totals.files += 1;
                self.totals.bytes += size;
                files += 1;
                bytes += size;
            }
        }
        (files, bytes)
    }
}

/// What `svn import` of `local` will take and what it will skip under `rules`.
pub fn preview_with(local: &Path, rules: &[String], source: &str, no_ignore: bool) -> Result<ImportPreview, SvnError> {
    if !local.exists() {
        return Err(SvnError::PathNotFound(tr!("找不到 {path}", path = local.display())));
    }
    let mut w = Walk { rules, no_ignore, totals: Counts::default(), skipped: Vec::new() };
    let mut top: Vec<TopItem> = Vec::new();
    if local.is_dir() {
        let mut names: Vec<_> = std::fs::read_dir(local)
            .map_err(|e| SvnError::CommandFailed(tr!("无法读取 {path}：{e}", path = local.display(), e)))?
            .flatten()
            .collect();
        names.sort_by_key(|e| e.file_name());
        for entry in names {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".svn" {
                continue;
            }
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if let Some(rule) = w.rule_for(&name).cloned() {
                let n = if is_dir { count_tree(&entry.path()).0 } else { 1 };
                w.skip(&rule, &name, n);
                continue;
            }
            if is_dir {
                w.totals.dirs += 1;
                let (files, bytes) = w.walk(&entry.path(), &name);
                top.push(TopItem { name, kind: "dir".into(), files, bytes });
            } else {
                let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                w.totals.files += 1;
                w.totals.bytes += bytes;
                top.push(TopItem { name, kind: "file".into(), files: 1, bytes });
            }
        }
    } else {
        let bytes = std::fs::metadata(local).map(|m| m.len()).unwrap_or(0);
        w.totals.files = 1;
        w.totals.bytes = bytes;
        let name = local.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        top.push(TopItem { name, kind: "file".into(), files: 1, bytes });
    }
    top.sort_by(|a, b| (a.kind != "dir").cmp(&(b.kind != "dir")).then_with(|| a.name.cmp(&b.name)));
    let skipped_files = w.skipped.iter().map(|s| s.count).sum();
    w.skipped.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.rule.cmp(&b.rule)));
    Ok(ImportPreview {
        files: w.totals.files,
        dirs: w.totals.dirs,
        bytes: w.totals.bytes,
        top,
        skipped: w.skipped,
        skipped_files,
        rules: rules.to_vec(),
        rules_source: source.to_string(),
        no_ignore,
    })
}

/// The preview with the rules of the user's svn configuration.
pub fn preview(local: &Path, config_file: Option<&Path>, no_ignore: bool) -> Result<ImportPreview, SvnError> {
    let (rules, source) = global_ignores(config_file);
    preview_with(local, &rules, source, no_ignore)
}

// ---- import -------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ImportResult {
    pub revision: u64,
    /// The lines svn printed for added items.
    pub files: u64,
    #[serde(flatten)]
    pub post_commit: crate::svn::postcommit::PostCommit,
}

/// `svn import LOCAL URL -F message [--no-ignore]`: one commit; missing directories of `url` are made.
pub async fn import(
    net: &NetSession,
    local: &str,
    url: &str,
    message: &str,
    no_ignore: bool,
    cancel: Option<&CancelHandle>,
    mut on_line: impl FnMut(&str, u64),
) -> Result<ImportResult, SvnError> {
    check_url(url)?;
    if !Path::new(local).exists() {
        return Err(SvnError::PathNotFound(tr!("找不到 {local}", local)));
    }
    let file = message_file(message)?;
    let path = file.path().to_string_lossy().into_owned();
    let mut verb = vec!["import", "--encoding", "UTF-8", "-F", path.as_str()];
    if no_ignore {
        verb.push("--no-ignore");
    }
    let args = net.build(&verb, &[local, url.trim_end_matches('/')]);
    let mut files = 0u64;
    let output = net
        .stream(&args, None, cancel, |line| {
            if line.starts_with("Adding") {
                files += 1;
            }
            on_line(line, files);
        })
        .await
        .map_err(map_edit_error)?;
    let revision = committed_revision(&output).ok_or_else(|| SvnError::CommandFailed(tr!("svn 没有报告新版本号")))?;
    Ok(ImportResult { revision, files, post_commit: crate::svn::postcommit::parse(&output) })
}

// ---- export -------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ExportResult {
    /// The revision exported (None for a working copy path).
    pub revision: Option<u64>,
    /// The lines svn printed for exported items.
    pub files: u64,
    pub dest: String,
}

fn remove_path(p: &Path) {
    let _ = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
}

/// `svn export [-r REV] [--ignore-externals] SRC DEST`. `src` is a repository URL (at `revision`)
/// or a working copy path. `dest` must not exist, or be an empty directory (a directory export).
/// A cancelled export removes what it wrote.
pub async fn export(
    net: &NetSession,
    src: &str,
    revision: Option<u64>,
    dest: &str,
    ignore_externals: bool,
    cancel: Option<&CancelHandle>,
    mut on_line: impl FnMut(&str, u64),
) -> Result<ExportResult, SvnError> {
    let is_url = src.contains("://");
    if src.trim().is_empty() || dest.trim().is_empty() {
        return Err(SvnError::InvalidArguments(tr!("来源和保存位置不能为空")));
    }
    if !is_url && revision.is_some() {
        return Err(SvnError::InvalidArguments(tr!("导出工作副本里的文件不能指定版本")));
    }
    let dest_path = Path::new(dest);
    let mut existed_empty_dir = false;
    if dest_path.exists() {
        if dest_path.is_dir() {
            let empty = std::fs::read_dir(dest_path).map(|mut r| r.next().is_none()).unwrap_or(false);
            if !empty {
                return Err(SvnError::DestNotEmpty(tr!("{dest} 不是空目录，换一个位置", dest)));
            }
            existed_empty_dir = true;
        } else {
            return Err(SvnError::Structured(Box::new(
                crate::svn::error::CommandError::with_kind(crate::svn::error::ErrorKind::TargetExists, tr!("{dest} 已经存在", dest))
                    .with_file(|f| f.target = Some(dest.to_string())),
            )));
        }
    } else if let Some(parent) = dest_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| SvnError::CommandFailed(tr!("无法创建 {path}：{e}", path = parent.display(), e)))?;
    }
    let target = if is_url {
        target_at(src, revision)
    } else if src.contains('@') {
        format!("{src}@")
    } else {
        src.to_string()
    };
    let mut verb = vec!["export"];
    if existed_empty_dir {
        verb.push("--force");
    }
    if ignore_externals {
        verb.push("--ignore-externals");
    }
    let args = net.build(&verb, &[target.as_str(), dest]);
    let mut files = 0u64;
    let result = net
        .stream(&args, None, cancel, |line| {
            if line.starts_with('A') && line.len() > 1 && line.as_bytes()[1] == b' ' {
                files += 1;
            }
            on_line(line, files);
        })
        .await;
    match result {
        Ok(output) => {
            let revision = output
                .lines()
                .find_map(|l| l.trim().strip_prefix("Exported revision "))
                .and_then(|r| r.trim_end_matches('.').parse::<u64>().ok());
            Ok(ExportResult { revision, files, dest: dest.to_string() })
        }
        Err(e) => {
            if matches!(e, SvnError::Cancelled) {
                if existed_empty_dir {
                    if let Ok(children) = std::fs::read_dir(dest_path) {
                        children.flatten().for_each(|c| remove_path(&c.path()));
                    }
                } else {
                    remove_path(dest_path);
                }
            }
            Err(e)
        }
    }
}
