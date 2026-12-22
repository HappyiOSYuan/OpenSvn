// svn:ignore: add a file, a type (`*.ext`) or a directory to the parent's ignore list, and take
// an exact line out again. Every change is previewed first and stored as a snapshot.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;

use super::{clean_item, name_of, parent_of, temp_file_with};
use crate::snapshot::capture::{norm, proplist, Planned};
use crate::snapshot::protect::run_protected;
use crate::snapshot::Env;
use crate::svn::error::{CommandError, ErrorKind};
use crate::svn::executor::{execute_svn, SvnError};
use crate::svn::operations::{self as ops, normalize_diff_target};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The file's own name.
    File,
    /// `*.ext` of the file's extension.
    Pattern,
    /// A directory's name.
    Dir,
}

impl Mode {
    pub fn parse(text: &str) -> Result<Mode, SvnError> {
        match text {
            "file" => Ok(Mode::File),
            "pattern" => Ok(Mode::Pattern),
            "dir" => Ok(Mode::Dir),
            other => Err(SvnError::InvalidArguments(tr!("未知的忽略方式：{other}", other))),
        }
    }
}

/// The svn:ignore of one directory before and after a change.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct IgnoreChange {
    /// The directory the property sits on (relative to the working copy, `.` for the root).
    pub dir: String,
    pub before: String,
    pub after: String,
    /// The lines the change adds (those that were not there yet).
    pub added: Vec<String>,
    /// The lines the change removes.
    pub removed: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct IgnoreResult {
    pub changes: Vec<IgnoreChange>,
    pub snapshot_id: Option<String>,
}

fn lines_of(text: &str) -> Vec<String> {
    text.lines().map(|l| l.trim_end_matches('\r').to_string()).filter(|l| !l.trim().is_empty()).collect()
}

fn text_of(lines: &[String]) -> String {
    if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    }
}

fn has_glob(name: &str) -> bool {
    name.contains(['*', '?', '[', ']', '\\', '\n', '\r'])
}

/// svn's own ignore matching (fnmatch): `*`, `?`, `[set]`, `[!set]` and `\` escapes.
pub fn glob_match(pattern: &str, name: &str) -> bool {
    fn go(p: &[char], n: &[char]) -> bool {
        match p.first() {
            None => n.is_empty(),
            Some('*') => (0..=n.len()).any(|i| go(&p[1..], &n[i..])),
            Some('?') => !n.is_empty() && go(&p[1..], &n[1..]),
            Some('[') => {
                let Some(&c) = n.first() else { return false };
                let Some(close) = p.iter().skip(2).position(|&x| x == ']').map(|i| i + 2) else {
                    return c == '[' && go(&p[1..], &n[1..]);
                };
                let set = &p[1..close];
                let (negate, set) = match set.first() {
                    Some('!') | Some('^') => (true, &set[1..]),
                    _ => (false, set),
                };
                let mut hit = false;
                let mut i = 0;
                while i < set.len() {
                    if i + 2 < set.len() && set[i + 1] == '-' {
                        hit |= set[i] <= c && c <= set[i + 2];
                        i += 3;
                    } else {
                        hit |= set[i] == c;
                        i += 1;
                    }
                }
                hit != negate && go(&p[close + 1..], &n[1..])
            }
            Some('\\') if p.len() > 1 => n.first() == Some(&p[1]) && go(&p[2..], &n[1..]),
            Some(&c) => n.first() == Some(&c) && go(&p[1..], &n[1..]),
        }
    }
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    go(&p, &n)
}

struct Plan {
    /// Directory -> new lines, in the order the targets came.
    groups: Vec<(String, Vec<String>)>,
}

/// svn's status of one item: None when it is clean. An item below an untracked directory is
/// reported as `unversioned` (the parent check that follows says what is wrong).
async fn status_item(wc: &str, rel: &str) -> Option<String> {
    match ops::status_targets(wc, &[rel.to_string()]).await {
        Ok(list) => list.into_iter().next().map(|s| s.status_code),
        Err(_) => Some("unversioned".to_string()),
    }
}

async fn plan(wc: &str, targets: &[String], mode: Mode) -> Result<Plan, SvnError> {
    if targets.is_empty() {
        return Err(SvnError::InvalidArguments(tr!("没有选中任何文件")));
    }
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for target in targets {
        let rel = clean_item(target)?;
        let name = name_of(&rel).to_string();
        let full = Path::new(wc).join(&rel);
        let entry = match mode {
            Mode::File | Mode::Dir => {
                if has_glob(&name) {
                    return Err(SvnError::Refused(tr!("{name} 的名字含通配符，不能原样写进忽略列表", name)));
                }
                if mode == Mode::Dir && !full.is_dir() {
                    return Err(SvnError::Refused(tr!("{name} 不是文件夹", name)));
                }
                // Ignoring only hides what svn does not track.
                match status_item(wc, &rel).await.as_deref() {
                    Some("unversioned") | Some("ignored") => {}
                    Some(_) => return Err(SvnError::Refused(tr!("{name} 已经纳入版本管理，忽略对它不起作用", name))),
                    None if full.symlink_metadata().is_err() => {
                        return Err(SvnError::PathNotFound(tr!("找不到 {rel}", rel)))
                    }
                    None => return Err(SvnError::Refused(tr!("{name} 已经纳入版本管理，忽略对它不起作用", name))),
                }
                name.clone()
            }
            Mode::Pattern => {
                let ext = Path::new(&name).extension().and_then(|e| e.to_str()).filter(|e| !e.is_empty());
                match ext {
                    Some(ext) if !has_glob(ext) => format!("*.{ext}"),
                    _ => return Err(SvnError::Refused(tr!("{name} 没有扩展名，不能按类型忽略", name))),
                }
            }
        };
        let parent = parent_of(&rel);
        match groups.iter_mut().find(|(d, _)| *d == parent) {
            Some((_, lines)) => lines.push(entry),
            None => groups.push((parent, vec![entry])),
        }
    }
    // The property sits on the parent, so the parent has to be tracked.
    for (dir, _) in &groups {
        if dir != "." {
            let t = normalize_diff_target(dir);
            if execute_svn(&["info", "--xml", "--", t.as_str()], Some(wc)).await.is_err() {
                return Err(SvnError::Refused(tr!("上级目录 {dir} 还没有纳入版本管理，不能设置忽略规则", dir)));
            }
        }
    }
    Ok(Plan { groups })
}

async fn changes_of(wc: &str, plan: &Plan) -> Vec<IgnoreChange> {
    let mut out = Vec::new();
    for (dir, wanted) in &plan.groups {
        let before = proplist(wc, dir, None).await.remove("svn:ignore").unwrap_or_default();
        let mut lines = lines_of(&before);
        let mut added = Vec::new();
        for line in wanted {
            if !lines.contains(line) {
                lines.push(line.clone());
                added.push(line.clone());
            }
        }
        out.push(IgnoreChange { dir: dir.clone(), before, after: text_of(&lines), added, removed: Vec::new() });
    }
    out
}

/// What svn:ignore of each parent directory would be before and after, without writing.
pub async fn preview(wc: &str, targets: &[String], mode: Mode) -> Result<Vec<IgnoreChange>, SvnError> {
    let plan = plan(wc, targets, mode).await?;
    Ok(changes_of(wc, &plan).await)
}

fn planned_dirs(dirs: &[String]) -> Vec<Planned> {
    dirs.iter()
        .map(|d| Planned {
            path: norm(d),
            node: "dir",
            status: "normal".into(),
            history: false,
            want_props: true,
            source: None,
            mine: false,
            conflict_kind: None,
            changelist: None,
        })
        .collect()
}

async fn write_ignore(wc: &str, dir: &str, text: &str) -> Result<(), SvnError> {
    let t = normalize_diff_target(dir);
    if text.trim().is_empty() {
        let has = proplist(wc, dir, None).await.contains_key("svn:ignore");
        if has {
            execute_svn(&["propdel", "svn:ignore", "--", t.as_str()], Some(wc)).await?;
        }
        return Ok(());
    }
    let temp = temp_file_with(text)?;
    let tmp = temp.path().to_string_lossy().into_owned();
    execute_svn(&["propset", "svn:ignore", "-F", tmp.as_str(), "--", t.as_str()], Some(wc)).await?;
    Ok(())
}

async fn apply(wc: &str, changes: &[IgnoreChange]) -> Result<(), SvnError> {
    for change in changes {
        if change.before == change.after {
            continue;
        }
        write_ignore(wc, &change.dir, &change.after).await?;
    }
    Ok(())
}

fn title(changes: &[IgnoreChange], verb: &str) -> String {
    let n: usize = changes.iter().map(|c| c.added.len() + c.removed.len()).sum();
    tr!("{verb} {n} 条忽略规则", verb, n)
}

/// Add the targets to the svn:ignore of their parent directories.
pub async fn ignore(env: &Env, wc: &str, targets: &[String], mode: Mode) -> Result<IgnoreResult, SvnError> {
    let plan = plan(wc, targets, mode).await?;
    let changes = changes_of(wc, &plan).await;
    if changes.iter().all(|c| c.added.is_empty()) {
        return Ok(IgnoreResult { changes, snapshot_id: None });
    }
    let dirs: Vec<String> = changes.iter().filter(|c| !c.added.is_empty()).map(|c| c.dir.clone()).collect();
    let (_, snapshot_id) =
        run_protected(env, wc, "ignore", title(&changes, &tr!("添加")), planned_dirs(&dirs), false, apply(wc, &changes), |_, _| true)
            .await?;
    Ok(IgnoreResult { changes, snapshot_id })
}

/// Take the exact line of `target`'s name out of its parent's svn:ignore. A name that only a
/// wildcard line covers fails with `pattern_match` (the lines are in `patterns`).
pub async fn unignore(env: &Env, wc: &str, target: &str) -> Result<IgnoreResult, SvnError> {
    let rel = clean_item(target)?;
    let name = name_of(&rel).to_string();
    let dir = parent_of(&rel);
    let props: BTreeMap<String, String> = proplist(wc, &dir, None).await;
    let before = props.get("svn:ignore").cloned().unwrap_or_default();
    let lines = lines_of(&before);
    if !lines.contains(&name) {
        let patterns: Vec<String> = lines.iter().filter(|l| glob_match(l, &name)).cloned().collect();
        if patterns.is_empty() {
            return Err(SvnError::Refused(tr!("{name} 不在 {dir} 的忽略列表里", name, dir)));
        }
        let error = CommandError::with_kind(
            ErrorKind::PatternMatch,
            tr!("{name} 是被通配规则 {names} 忽略的，没有单独的一行可以取消", name, names = crate::i18n::list(&patterns)),
        )
        .with_file(|f| {
            f.target = Some(rel.clone());
            f.patterns = patterns;
        });
        return Err(SvnError::Structured(Box::new(error)));
    }
    let kept: Vec<String> = lines.iter().filter(|l| **l != name).cloned().collect();
    let change = IgnoreChange {
        dir: dir.clone(),
        before,
        after: text_of(&kept),
        added: Vec::new(),
        removed: vec![name],
    };
    let changes = vec![change];
    let (_, snapshot_id) = run_protected(
        env,
        wc,
        "ignore",
        title(&changes, &tr!("取消##ignore")),
        planned_dirs(std::slice::from_ref(&dir)),
        false,
        apply(wc, &changes),
        |_, _| true,
    )
    .await?;
    Ok(IgnoreResult { changes, snapshot_id })
}
