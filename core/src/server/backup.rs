// OpenSvn original code. Backups with `svnadmin hotcopy` into `<backup dir>/<repo>/<time>/`,
// restore (stop svnserve, swap the repository, start it again) and the daily schedule.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::config::NodeConfig;
use super::env::Env;
use super::node::{NodeResult, LONG_TIMEOUT};
use super::repos::require_repo;
use super::svnserve::{probe_port, Manager, PortState};
use super::timeutil::{date_local, local_civil, parse_stamp_local, stamp_local, unix_now};
use crate::svn::error::{CommandError, ErrorKind};

/// What a backup or restore reports while it runs (sent as `svn-progress` events).
#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    /// `backup` or `restore`
    pub op: &'static str,
    pub repo: String,
    pub line: String,
    pub files_done: u32,
    /// `start`, `copy` or `done`
    pub phase: &'static str,
}

pub type ProgressFn<'a> = &'a dyn Fn(Progress);

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Meta {
    /// `manual`, `scheduled` or `before-restore` (the repository as it was before a remote restore)
    how: String,
    ok: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    revision: Option<u64>,
    #[serde(default)]
    size_bytes: u64,
    /// When it was made (seconds since 1970). Older records have none: the id then tells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    time: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupEntry {
    pub repo: String,
    /// The directory name, also the time stamp (`20261219-153204`, local time).
    pub id: String,
    pub path: String,
    pub time: Option<i64>,
    pub size_bytes: u64,
    pub revision: Option<u64>,
    pub how: String,
    pub ok: bool,
    pub error: Option<String>,
}

/// Repositories being backed up or restored, by node id and full path (two nodes or two roots may
/// both have a repository with the same name).
static BUSY: Mutex<Option<HashSet<String>>> = Mutex::new(None);

struct BusyGuard(String);

impl BusyGuard {
    fn take(env: &Env, repo: &str, path: &std::path::Path) -> NodeResult<BusyGuard> {
        let key = format!("{}\u{1}{}", env.node.id(), path.to_string_lossy());
        let mut set = BUSY.lock().map_err(|_| CommandError::other(tr!("备份状态锁已损坏")))?;
        if !set.get_or_insert_with(HashSet::new).insert(key.clone()) {
            return Err(CommandError::with_kind(
                ErrorKind::ServerBusy,
                tr!("仓库 {repo} 正在备份或恢复，请等它完成", repo),
            ));
        }
        Ok(BusyGuard(key))
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        if let Ok(mut set) = BUSY.lock() {
            if let Some(s) = set.as_mut() {
                s.remove(&self.0);
            }
        }
    }
}

pub fn valid_backup_id(id: &str) -> bool {
    let b = id.as_bytes();
    id.len() >= 15
        && id.len() <= 24
        && b[8] == b'-'
        && id.chars().enumerate().all(|(i, c)| if i == 8 { c == '-' } else { c.is_ascii_digit() || (i > 14 && c == '-') })
}

fn repo_backup_dir(env: &Env, repo: &str) -> PathBuf {
    env.backup_root().join(repo)
}

fn meta_path(env: &Env, repo: &str, id: &str) -> PathBuf {
    repo_backup_dir(env, repo).join(format!("{id}.json"))
}

fn write_meta(env: &Env, repo: &str, id: &str, meta: &Meta) -> NodeResult<()> {
    let text = serde_json::to_string_pretty(meta).map_err(|e| CommandError::other(e.to_string()))?;
    env.node.write_atomic(&meta_path(env, repo, id), text.as_bytes())
}

fn youngest_of(env: &Env, path: &str) -> Option<u64> {
    let out = env.run_tool("svnlook", &["youngest", path]).ok()?;
    out.success().then(|| out.stdout.trim().parse().ok()).flatten()
}

fn fresh_id(env: &Env, repo: &str) -> String {
    let dir = repo_backup_dir(env, repo);
    let base = stamp_local(unix_now());
    let mut id = base.clone();
    let mut n = 2;
    while env.node.exists(&dir.join(&id)) || env.node.exists(&meta_path(env, repo, &id)) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

/// Back up one repository. A failed backup leaves a record (`ok: false` with the reason) and
/// returns the error too.
pub fn create(env: &Env, repo: &str, how: &str, progress: ProgressFn) -> NodeResult<BackupEntry> {
    let source = require_repo(env, repo)?;
    let _busy = BusyGuard::take(env, repo, &source)?;
    let dir = repo_backup_dir(env, repo);
    env.node.mkdir_all(&dir)?;
    let id = fresh_id(env, repo);
    let dest = dir.join(&id);
    let report = |line: &str, files: u32, phase: &'static str| {
        progress(Progress { op: "backup", repo: repo.to_string(), line: line.to_string(), files_done: files, phase })
    };
    report(&tr!("开始备份"), 0, "start");
    let mut files = 0u32;
    let result = env.run_tool_timeout(
        "svnadmin",
        &["hotcopy", &source.to_string_lossy(), &dest.to_string_lossy()],
        LONG_TIMEOUT,
        &mut |line| {
            files += 1;
            report(line, files, "copy");
        },
    );
    let failure = match result {
        Ok(out) if out.success() => None,
        Ok(out) => Some(out.failure_text()),
        Err(e) => Some(e.message),
    };
    if let Some(reason) = failure {
        let _ = env.node.remove_dir_all(&dest);
        let meta = Meta { how: how.into(), ok: false, error: Some(reason.clone()), revision: None, size_bytes: 0, time: Some(unix_now()) };
        let _ = write_meta(env, repo, &id, &meta);
        report(&tr!("备份没有完成"), files, "done");
        return Err(CommandError::other(tr!("备份没有完成：{reason}", reason)));
    }
    let revision = youngest_of(env, &dest.to_string_lossy());
    let size = env.node.dir_size(&dest);
    let meta = Meta { how: how.into(), ok: true, error: None, revision, size_bytes: size, time: Some(unix_now()) };
    write_meta(env, repo, &id, &meta)?;
    report(&tr!("备份完成"), files, "done");
    Ok(entry(env, repo, &id, &dest, &meta))
}

fn entry(env: &Env, repo: &str, id: &str, dest: &std::path::Path, meta: &Meta) -> BackupEntry {
    BackupEntry {
        repo: repo.into(),
        id: id.into(),
        path: env.shown(dest),
        time: meta.time.or_else(|| parse_stamp_local(id)),
        size_bytes: meta.size_bytes,
        revision: meta.revision,
        how: meta.how.clone(),
        ok: meta.ok,
        error: meta.error.clone().map(super::cron::shown_reason),
    }
}

fn list_repo(env: &Env, repo: &str) -> Vec<BackupEntry> {
    let dir = repo_backup_dir(env, repo);
    let Ok(entries) = env.node.list_dir(&dir) else { return vec![] };
    let mut ids: Vec<String> = Vec::new();
    for e in &entries {
        let id = if e.is_dir { Some(e.name.clone()) } else { e.name.strip_suffix(".json").map(str::to_string) };
        if let Some(id) = id.filter(|i| valid_backup_id(i)) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    let mut out: Vec<BackupEntry> = ids
        .into_iter()
        .map(|id| {
            let dest = dir.join(&id);
            let meta: Option<Meta> =
                env.read_text(&meta_path(env, repo, &id)).ok().and_then(|t| serde_json::from_str(&t).ok());
            let meta = meta.unwrap_or_else(|| {
                // A directory without a record: a copy made by hand.
                let ok = env.node.is_dir(&dest) && env.node.exists(&dest.join("format"));
                Meta {
                    how: "manual".into(),
                    ok,
                    error: (!ok).then(|| tr!("没有备份记录")),
                    revision: youngest_of(env, &dest.to_string_lossy()),
                    size_bytes: env.node.dir_size(&dest),
                    time: None,
                }
            });
            entry(env, repo, &id, &dest, &meta)
        })
        .collect();
    out.sort_by(newest_first);
    out
}

/// The server's script and this computer may be in different time zones: the time stamp decides.
fn newest_first(a: &BackupEntry, b: &BackupEntry) -> std::cmp::Ordering {
    b.time.cmp(&a.time).then_with(|| b.id.cmp(&a.id))
}

/// Backups of one repository, or of all that have a backup folder, newest first.
pub fn list(env: &Env, repo: Option<&str>) -> NodeResult<Vec<BackupEntry>> {
    match repo {
        Some(r) => {
            if !super::env::valid_repo_name(r) {
                return Err(CommandError::with_kind(ErrorKind::InvalidName, tr!("仓库名无效：{r}", r)));
            }
            Ok(list_repo(env, r))
        }
        None => {
            let root = env.backup_root();
            if !env.node.is_dir(&root) {
                return Ok(vec![]);
            }
            let mut all = Vec::new();
            for e in env.node.list_dir(&root)? {
                if e.is_dir && super::env::valid_repo_name(&e.name) {
                    all.extend(list_repo(env, &e.name));
                }
            }
            all.sort_by(newest_first);
            Ok(all)
        }
    }
}

pub fn delete(env: &Env, repo: &str, id: &str) -> NodeResult<()> {
    if !super::env::valid_repo_name(repo) || !valid_backup_id(id) {
        return Err(CommandError::with_kind(ErrorKind::InvalidName, tr!("备份名无效")));
    }
    let _checking = super::verify::guard_change(env, repo, Some(id), &tr!("删除"))?;
    let dest = repo_backup_dir(env, repo).join(id);
    let meta = meta_path(env, repo, id);
    if !env.node.exists(&dest) && !env.node.exists(&meta) {
        return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("没有这份备份")));
    }
    if env.node.exists(&dest) {
        env.node.remove_dir_all(&dest)?;
    }
    if env.node.exists(&meta) {
        env.node.remove_file(&meta)?;
    }
    let _ = super::verify::forget_backup(env, repo, id);
    Ok(())
}

/// Keep the newest `keep` scheduled and before-restore backups of a repository (0 keeps all); manual ones stay.
pub fn prune_scheduled(env: &Env, repo: &str, keep: u32) -> NodeResult<u32> {
    if keep == 0 {
        return Ok(0);
    }
    let mut removed = 0;
    let scheduled: Vec<BackupEntry> = list_repo(env, repo).into_iter().filter(|b| b.how != "manual").collect();
    for old in scheduled.iter().skip(keep as usize) {
        match delete(env, repo, &old.id) {
            Ok(()) => removed += 1,
            // Being checked right now: the next run removes it.
            Err(e) if e.kind == ErrorKind::ServerBusy => {}
            Err(e) => return Err(e),
        }
    }
    Ok(removed)
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreResult {
    pub revision_before: Option<u64>,
    pub revision_after: Option<u64>,
    /// svnserve was running and OpenSvn started it again.
    pub restarted: bool,
    /// Remote nodes: the backup (a folder in the backup directory) that holds the repository as it was before the restore (no trash there).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_copy: Option<String>,
}

/// Replace the repository with a backup. `confirm` must be the repository's name.
pub fn restore(
    env: &Env,
    manager: &Manager,
    repo: &str,
    id: &str,
    confirm: &str,
    progress: ProgressFn,
) -> NodeResult<RestoreResult> {
    if confirm != repo {
        return Err(CommandError::with_kind(ErrorKind::ConfirmMismatch, tr!("输入的仓库名和要恢复的不一致，没有恢复")));
    }
    if !valid_backup_id(id) {
        return Err(CommandError::with_kind(ErrorKind::InvalidName, tr!("备份名无效")));
    }
    let current = require_repo(env, repo)?;
    let backup = list_repo(env, repo)
        .into_iter()
        .find(|b| b.id == id)
        .ok_or_else(|| CommandError::with_kind(ErrorKind::NotFound, tr!("没有这份备份")))?;
    if !backup.ok {
        return Err(CommandError::other(tr!("这份备份没有完成，不能用来恢复")));
    }
    let _busy = BusyGuard::take(env, repo, &current)?;
    super::dump::ensure_idle(env, repo, &tr!("恢复"))?;
    let _scheduled = super::cron::hold(env, repo, &tr!("恢复"))?;
    let _checking_repo = super::verify::guard_change(env, repo, None, &tr!("恢复"))?;
    let _checking_backup = super::verify::guard_change(env, repo, Some(id), &tr!("恢复"))?;
    let remote = !env.node.is_local();
    if remote && super::remote::svnserve_serves(env, &current) {
        return Err(super::remote::busy_error());
    }
    let ours = !remote && manager.is_running();
    if !remote && !ours && probe_port(env.cfg.port) == PortState::Svnserve {
        return Err(CommandError::with_kind(
            ErrorKind::ServerBusy,
            tr!("有一个不是 OpenSvn 启动的 svnserve 正在运行。恢复期间请先停掉它，再重试。"),
        ));
    }
    let report = |line: &str, files: u32, phase: &'static str| {
        progress(Progress { op: "restore", repo: repo.to_string(), line: line.to_string(), files_done: files, phase })
    };
    report(&tr!("开始恢复"), 0, "start");
    let revision_before = youngest_of(env, &current.to_string_lossy());
    if ours {
        manager.stop(env)?;
    }
    // Local: the old copy waits next to the repositories until it goes to the trash. Remote: it is
    // moved into the backup directory right away, as a backup of its own.
    let aside_id = remote.then(|| fresh_id(env, repo));
    let aside = match &aside_id {
        Some(id) => {
            env.node.mkdir_all(&repo_backup_dir(env, repo))?;
            repo_backup_dir(env, repo).join(id)
        }
        None => env.root().join(format!(".opensvn-restore-{repo}-{}", stamp_local(unix_now()))),
    };
    let outcome = (|| -> NodeResult<()> {
        env.node.rename(&current, &aside)?;
        let mut files = 0u32;
        let out = env.run_tool_timeout(
            "svnadmin",
            &["hotcopy", &backup.path, &current.to_string_lossy()],
            LONG_TIMEOUT,
            &mut |line| {
                files += 1;
                report(line, files, "copy");
            },
        );
        let failure = match out {
            Ok(o) if o.success() => None,
            Ok(o) => Some(o.failure_text()),
            Err(e) => Some(e.message),
        };
        if let Some(reason) = failure {
            let _ = env.node.remove_dir_all(&current);
            env.node.rename(&aside, &current)?;
            return Err(CommandError::other(tr!("恢复没有完成，仓库保持原样：{reason}", reason)));
        }
        // The records of the hooks are not part of a backup: they stay with the repository.
        let logs = aside.join(super::hook_scripts::LOG_DIR);
        if env.node.is_dir(&logs) && !env.node.exists(&current.join(super::hook_scripts::LOG_DIR)) {
            let _ = env.node.rename(&logs, &current.join(super::hook_scripts::LOG_DIR));
        }
        Ok(())
    })();
    let restart = |env: &Env, manager: &Manager| ours && manager.start(env).is_ok();
    if let Err(e) = outcome {
        restart(env, manager);
        report(&tr!("恢复没有完成"), 0, "done");
        return Err(e);
    }
    // The old copy goes to the trash (not deleted for good). A remote node has no trash:
    // the old copy became a backup, and the result says where.
    let (trash_result, old_copy) = match &aside_id {
        Some(id) => {
            let meta = Meta {
                how: "before-restore".into(),
                ok: true,
                error: None,
                revision: revision_before,
                size_bytes: env.node.dir_size(&aside),
                time: Some(unix_now()),
            };
            (write_meta(env, repo, id, &meta), Some(env.shown(&aside)))
        }
        None => (env.node.trash(&aside), None),
    };
    let restarted = restart(env, manager);
    report(&tr!("恢复完成"), 0, "done");
    trash_result?;
    Ok(RestoreResult {
        revision_before,
        revision_after: youngest_of(env, &current.to_string_lossy()),
        restarted,
        old_copy,
    })
}

// ------------------------------------------------------------------ schedule

/// Whether the scheduled backup should run now: enabled, today is one of the chosen weekdays (none chosen means every day), the time has come, and not yet done today.
pub fn is_due(cfg: &NodeConfig, now_secs: i64) -> bool {
    if !cfg.schedule.enabled {
        return false;
    }
    let now = local_civil(now_secs);
    if !cfg.schedule.weekdays.is_empty() && !cfg.schedule.weekdays.contains(&super::timeutil::weekday_of(&now)) {
        return false;
    }
    let Some((h, m)) = cfg.schedule.time.split_once(':') else { return false };
    let (Ok(h), Ok(m)) = (h.parse::<u32>(), m.parse::<u32>()) else { return false };
    (now.hour, now.minute) >= (h, m) && cfg.schedule.last_run.as_deref() != Some(date_local(now_secs).as_str())
}

#[derive(Debug, Clone, Serialize)]
pub struct ScheduledResult {
    pub repo: String,
    pub ok: bool,
    pub id: Option<String>,
    pub error: Option<String>,
}

/// Run the scheduled backup of every repository when it is due; returns what happened
/// (empty when nothing was due).
pub fn run_due(
    config_dir: &std::path::Path,
    env: &Env,
    now_secs: i64,
    progress: ProgressFn,
) -> Vec<ScheduledResult> {
    if !is_due(&env.cfg, now_secs) {
        return vec![];
    }
    let names = match super::repos::list_names(env) {
        Ok(n) => n,
        Err(_) => return vec![],
    };
    let mut results = Vec::new();
    for repo in names {
        match create(env, &repo, "scheduled", progress) {
            Ok(entry) => {
                let _ = prune_scheduled(env, &repo, env.cfg.schedule.keep);
                results.push(ScheduledResult { repo, ok: true, id: Some(entry.id), error: None });
            }
            Err(e) => results.push(ScheduledResult { repo, ok: false, id: None, error: Some(e.message) }),
        }
    }
    let _ = super::config::mark_schedule_run(config_dir, &env.cfg.id, &date_local(now_secs));
    results
}

#[cfg(test)]
mod busy_tests {
    use super::*;
    use crate::server::env::test_support::{env_in, free_port};

    #[test]
    fn busy_lock_is_per_node_and_path() {
        let d1 = tempfile::tempdir().unwrap();
        let d2 = tempfile::tempdir().unwrap();
        let e1 = env_in(d1.path(), free_port());
        let e2 = env_in(d2.path(), free_port());
        let p1 = e1.repo_path("same");
        let p2 = e2.repo_path("same");
        let g1 = BusyGuard::take(&e1, "same", &p1).unwrap();
        let g2 = BusyGuard::take(&e2, "same", &p2).expect("same name elsewhere is not busy");
        let err = BusyGuard::take(&e1, "same", &p1).err().expect("second take is busy");
        assert_eq!(err.kind, ErrorKind::ServerBusy);
        drop(g1);
        let g3 = BusyGuard::take(&e1, "same", &p1).expect("free again after release");
        drop((g2, g3));
    }
}
