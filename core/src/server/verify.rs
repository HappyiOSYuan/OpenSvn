// OpenSvn original code. `svnadmin verify` of a repository or a backup: progress, cancel, and
// the result kept on the node in `conf/opensvn-verify.json`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::env::{valid_repo_name, Env};
use super::node::NodeResult;
use super::notes::{read_json, write_json};
use super::repos::require_repo;
use super::timeutil::unix_now;
use super::{backup, tools};
use crate::svn::error::{CommandError, ErrorKind};

pub const RESULTS_FILE: &str = "opensvn-verify.json";
/// A check of a big repository takes hours; this limit (30 days) is only there so that a stuck
/// process does not live forever. The user can cancel at any time.
pub const VERIFY_TIMEOUT: Duration = Duration::from_secs(30 * 24 * 3600);
const PROGRESS_EVERY: Duration = Duration::from_millis(200);
/// How much of svnadmin's own text is kept.
const MESSAGE_MAX_CHARS: usize = 4000;
const FAILED_MAX: usize = 100;

#[derive(Debug, Clone, Serialize)]
pub struct VerifyProgress {
    pub node: String,
    pub repo: String,
    /// The backup being checked; none for the repository itself.
    pub id: Option<String>,
    /// `start`, `verify` or `done`
    pub phase: &'static str,
    /// The last version that was checked.
    pub revision: u64,
    /// The youngest version of what is checked.
    pub total: u64,
}

pub type ProgressFn<'a> = &'a mut dyn FnMut(VerifyProgress);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VerifyResult {
    /// When the check finished (seconds since 1970).
    pub time: i64,
    pub ok: bool,
    /// The youngest version of what was checked.
    pub revisions: u64,
    #[serde(default)]
    pub failed_revisions: Vec<u64>,
    /// svnadmin's own words; empty when everything is fine.
    #[serde(default)]
    pub message: String,
    pub duration_secs: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct VerifyReport {
    pub repo: String,
    pub id: Option<String>,
    #[serde(flatten)]
    pub result: VerifyResult,
    /// The check finished but its result could not be written to the node.
    pub save_error: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Results {
    #[serde(default)]
    repos: BTreeMap<String, VerifyResult>,
    /// By repository, then backup id.
    #[serde(default)]
    backups: BTreeMap<String, BTreeMap<String, VerifyResult>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunningCheck {
    pub repo: String,
    pub id: Option<String>,
    pub revision: u64,
    pub total: u64,
    pub started: i64,
    pub cancelling: bool,
}

#[derive(Debug, Serialize)]
pub struct VerifyStatus {
    pub running: Vec<RunningCheck>,
    pub repos: BTreeMap<String, VerifyResult>,
    pub backups: BTreeMap<String, BTreeMap<String, VerifyResult>>,
}

// ------------------------------------------------------------------ who is busy with what

/// A repository of a node: node id and full path.
type Key = (String, PathBuf);

struct Running {
    key: Key,
    check: RunningCheck,
    cancel: Arc<AtomicBool>,
}

struct State {
    running: Vec<Running>,
    /// Deletes and restores under way: the repository and, for a backup, its id.
    changing: Vec<(Key, Option<String>)>,
}

static STATE: Mutex<State> = Mutex::new(State { running: Vec::new(), changing: Vec::new() });
/// Serializes writes to the results file.
static RESULTS_LOCK: Mutex<()> = Mutex::new(());

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn key(env: &Env, repo: &str) -> Key {
    (env.node.id().to_string(), env.repo_path(repo))
}

/// Held while a repository (`id` none) or a backup is deleted or restored.
pub struct ChangeGuard(Key, Option<String>);

impl Drop for ChangeGuard {
    fn drop(&mut self) {
        let mut state = state();
        if let Some(at) = state.changing.iter().position(|(k, id)| *k == self.0 && *id == self.1) {
            state.changing.remove(at);
        }
    }
}

/// Refused while exactly that repository or backup is being checked.
pub fn guard_change(env: &Env, repo: &str, id: Option<&str>, verb: &str) -> NodeResult<ChangeGuard> {
    let key = key(env, repo);
    let id = id.map(str::to_string);
    let mut state = state();
    if state.running.iter().any(|r| r.key == key && r.check.id == id) {
        let what = if id.is_some() { tr!("这份备份") } else { tr!("这个仓库") };
        return Err(CommandError::with_kind(
            ErrorKind::ServerBusy,
            tr!("{what}正在检查，不能{verb}。请等检查完成或先取消。", what, verb),
        ));
    }
    state.changing.push((key.clone(), id.clone()));
    Ok(ChangeGuard(key, id))
}

struct RunningGuard(Key, Arc<AtomicBool>);

impl RunningGuard {
    fn take(env: &Env, repo: &str, id: Option<&str>) -> NodeResult<RunningGuard> {
        let key = key(env, repo);
        let id = id.map(str::to_string);
        let mut state = state();
        if state.running.iter().any(|r| r.key == key) {
            return Err(CommandError::with_kind(ErrorKind::ServerBusy, tr!("仓库 {repo} 正在检查，请等它完成", repo)));
        }
        if state.changing.iter().any(|(k, i)| *k == key && *i == id) {
            return Err(CommandError::with_kind(ErrorKind::ServerBusy, tr!("仓库 {repo} 正在删除或恢复，请等它完成", repo)));
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let check = RunningCheck { repo: repo.into(), id, revision: 0, total: 0, started: unix_now(), cancelling: false };
        state.running.push(Running { key: key.clone(), check, cancel: cancel.clone() });
        Ok(RunningGuard(key, cancel))
    }

    fn progress(&self, revision: u64, total: u64) {
        if let Some(r) = state().running.iter_mut().find(|r| r.key == self.0) {
            r.check.revision = revision;
            r.check.total = total;
        }
    }
}

impl Drop for RunningGuard {
    fn drop(&mut self) {
        state().running.retain(|r| r.key != self.0);
    }
}

/// Ask the check of `repo` (or of one of its backups) to stop. False when none is running.
pub fn cancel(env: &Env, repo: &str) -> bool {
    let key = key(env, repo);
    match state().running.iter_mut().find(|r| r.key == key) {
        Some(r) => {
            r.check.cancelling = true;
            r.cancel.store(true, Ordering::SeqCst);
            true
        }
        None => false,
    }
}

/// The app is closing: end every check.
pub fn cancel_all() {
    for r in &state().running {
        r.cancel.store(true, Ordering::SeqCst);
    }
}

// ------------------------------------------------------------------ the check

/// `* Verified revision 12.`
fn verified_revision(line: &str) -> Option<u64> {
    line.strip_prefix("* Verified revision ")?.trim_end_matches('.').parse().ok()
}

/// The versions svnadmin names as broken. With nothing named, the revision file in the message.
fn failed_revisions(stdout: &str, stderr: &str) -> Vec<u64> {
    let mut failed: Vec<u64> = stderr
        .lines()
        .filter_map(|l| l.strip_prefix("* Error verifying revision ")?.trim_end_matches('.').parse().ok())
        .chain(stdout.lines().filter_map(|l| l.trim_start().strip_prefix('r')?.split_once(':')?.0.parse().ok()))
        .collect();
    if failed.is_empty() {
        // `... in file <repo>/db/revs/<shard>/<revision>`
        for after in stderr.split("db/revs/").skip(1) {
            let mut parts = after.split(['/', '\\']);
            let file = parts.nth(1).unwrap_or("");
            let digits: String = file.chars().take_while(char::is_ascii_digit).collect();
            let packed = file[digits.len()..].starts_with('.');
            if let Some(n) = digits.parse().ok().filter(|_| !packed) {
                failed.push(n);
            }
        }
    }
    failed.sort_unstable();
    failed.dedup();
    failed.truncate(FAILED_MAX);
    failed
}

fn results_path(env: &Env) -> PathBuf {
    env.conf_dir().join(RESULTS_FILE)
}

/// Change the results file; nothing is written when `change` says nothing changed.
fn update_results(env: &Env, change: impl FnOnce(&mut Results) -> bool) -> NodeResult<()> {
    let _guard = RESULTS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = results_path(env);
    let (mut results, damaged) = read_json::<Results>(env, &path)?;
    if change(&mut results) {
        write_json(env, &path, &results, damaged)?;
    }
    Ok(())
}

pub fn forget_repo(env: &Env, repo: &str) -> NodeResult<()> {
    update_results(env, |r| r.repos.remove(repo).is_some())
}

pub fn forget_backup(env: &Env, repo: &str, id: &str) -> NodeResult<()> {
    update_results(env, |r| r.backups.get_mut(repo).is_some_and(|m| m.remove(id).is_some()))
}

pub fn status(env: &Env) -> NodeResult<VerifyStatus> {
    let (results, _) = read_json::<Results>(env, &results_path(env))?;
    let (node, root) = (env.node.id(), env.root());
    let running = state()
        .running
        .iter()
        .filter(|r| r.key.0 == node && r.key.1.parent() == Some(root.as_path()))
        .map(|r| r.check.clone())
        .collect();
    Ok(VerifyStatus { running, repos: results.repos, backups: results.backups })
}

pub fn repository(env: &Env, repo: &str, progress: ProgressFn) -> NodeResult<VerifyReport> {
    // Busy first, so that a delete cannot slip in between the look and the check.
    let guard = RunningGuard::take(env, repo, None)?;
    let path = require_repo(env, repo)?;
    check(env, guard, repo, None, &path, progress)
}

pub fn backup(env: &Env, repo: &str, id: &str, progress: ProgressFn) -> NodeResult<VerifyReport> {
    if !valid_repo_name(repo) || !backup::valid_backup_id(id) {
        return Err(CommandError::with_kind(ErrorKind::InvalidName, tr!("备份名无效")));
    }
    let guard = RunningGuard::take(env, repo, Some(id))?;
    let path = env.backup_root().join(repo).join(id);
    if !env.node.exists(&path.join("format")) {
        return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("没有这份备份，或它没有完成")));
    }
    check(env, guard, repo, Some(id), &path, progress)
}

fn check(env: &Env, guard: RunningGuard, repo: &str, id: Option<&str>, path: &Path, progress: ProgressFn) -> NodeResult<VerifyReport> {
    let svnadmin = tools::require(env.node.as_ref(), "svnadmin")?;
    let target = path.to_string_lossy().into_owned();
    // A damaged repository may not even say how many versions it has.
    let total = env
        .run_tool("svnlook", &["youngest", &target])
        .ok()
        .filter(|o| o.success())
        .and_then(|o| o.stdout.trim().parse::<u64>().ok())
        .unwrap_or(0);
    let event = |phase: &'static str, revision: u64| VerifyProgress {
        node: env.cfg.id.clone(),
        repo: repo.to_string(),
        id: id.map(str::to_string),
        phase,
        revision,
        total,
    };
    guard.progress(0, total);
    progress(event("start", 0));
    let started = Instant::now();
    let mut sent = Instant::now();
    let mut revision = 0;
    let args: Vec<String> = ["verify", "--keep-going", &target].iter().map(|s| s.to_string()).collect();
    let out = env.node.run_cancellable(Path::new(&svnadmin.path), &args, VERIFY_TIMEOUT, &guard.1, &mut |line| {
        let Some(n) = verified_revision(line) else { return };
        revision = n;
        guard.progress(n, total);
        if sent.elapsed() >= PROGRESS_EVERY || n >= total {
            sent = Instant::now();
            progress(event("verify", n));
        }
    });
    progress(event("done", revision));
    let out = out?;
    // Killed, or the connection ended without an exit status: that says nothing about the data.
    if out.status < 0 {
        return Err(CommandError::other(tr!("检查进程被中断，没有得出结果")));
    }
    let ok = out.success();
    let result = VerifyResult {
        time: unix_now(),
        ok,
        revisions: total,
        failed_revisions: if ok { vec![] } else { failed_revisions(&out.stdout, &out.stderr) },
        message: if ok { String::new() } else { out.failure_text().chars().take(MESSAGE_MAX_CHARS).collect() },
        duration_secs: started.elapsed().as_secs(),
    };
    let save_error = update_results(env, |r| {
        match id {
            None => r.repos.insert(repo.to_string(), result.clone()),
            Some(id) => r.backups.entry(repo.to_string()).or_default().insert(id.to_string(), result.clone()),
        };
        true
    })
    .err()
    .map(|e| e.message);
    Ok(VerifyReport { repo: repo.to_string(), id: id.map(str::to_string), result, save_error })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svnadmin_output_is_read() {
        assert_eq!(verified_revision("* Verified revision 12."), Some(12));
        assert_eq!(verified_revision("* Verifying metadata at revision 0 ..."), None);
        let stdout = "* Verified revision 1.\n-----Summary of corrupt revisions-----\n    r3: E160004: x\n    r3: E200014: y\n";
        let stderr = "* Error verifying repository metadata.\nsvnadmin: E160004: ... in file r/db/revs/0/9\n* Error verifying revision 3.\n";
        assert_eq!(failed_revisions(stdout, stderr), vec![3]);
        assert_eq!(failed_revisions("", "in file /a/r/db/revs/1/1002\nin file r/db/revs/0.pack/pack"), vec![1002]);
    }
}
