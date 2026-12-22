// OpenSvn original code. The scheduled backup that lives on a remote server: a POSIX sh script and
// its settings in `<backup dir>/.opensvn/`, run by the login user's own crontab (no root needed).
// Only the lines OpenSvn marked itself are ever added to or removed from the crontab.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use super::env::Env;
use super::hook_rules::UTF8_LOCALE_SH;
use super::node::{NodeResult, Streams};
use super::ssh::sh_quote;
use super::timeutil::{civil_from_unix, weekday_of};
use super::tools;
use crate::svn::error::{CommandError, ErrorKind};

/// The crontab program. Tests get one that does not exist unless they pass their own, so that a
/// test run never reads or writes the real crontab.
pub const CRONTAB: &str = if cfg!(test) { "/nonexistent/opensvn-test-crontab" } else { "crontab" };

const HEADER: &str = "# OPENSVN-BACKUP root=";
const MARK: &str = "# OPENSVN-BACKUP";
const RUN_LIMIT: std::time::Duration = std::time::Duration::from_secs(30 * 24 * 3600);
/// A scheduled start this long overdue counts as missed.
const MISSED_GRACE: i64 = 600;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Plan {
    /// Server time, `HH:MM`.
    pub time: String,
    /// 0 = Sunday .. 6 = Saturday; empty means every day.
    pub weekdays: Vec<u8>,
    pub keep: u32,
}

impl Plan {
    fn checked(&self) -> NodeResult<Plan> {
        if !super::config::valid_time(&self.time) {
            return Err(CommandError::other(tr!("定时备份的时间格式应为 HH:MM")));
        }
        if self.weekdays.iter().any(|d| *d > 6) {
            return Err(CommandError::other(tr!("星期要在 0（周日）到 6（周六）之间")));
        }
        let mut days = self.weekdays.clone();
        days.sort_unstable();
        days.dedup();
        if days.len() == 7 {
            days.clear();
        }
        Ok(Plan { time: self.time.clone(), weekdays: days, keep: self.keep })
    }

    fn hour_minute(&self) -> (i64, i64) {
        let (h, m) = self.time.split_once(':').unwrap_or(("0", "0"));
        (h.parse().unwrap_or(0), m.parse().unwrap_or(0))
    }

    fn runs_on(&self, day: i64) -> bool {
        self.weekdays.is_empty() || self.weekdays.contains(&weekday_of(&civil_from_unix(day * 86400)))
    }
}

// ------------------------------------------------------------------ the script

const SCRIPT_HEAD: &str = r##"#!/bin/sh
# OPENSVN-BACKUP-SCRIPT 1
# Written by OpenSvn. Do not edit; change the schedule in OpenSvn and save again.
PATH=/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin
export PATH
LC_ALL=C
export LC_ALL
"##;

// i18n-ignore-start: script written to the server, the same in both languages
const SCRIPT_BODY: &str = r##"
case "$0" in */*) HERE="${0%/*}" ;; *) HERE=. ;; esac
TRIGGER="${1:-cron}"
LOG="$HERE/backup.log"
LOCK="$HERE/lock"

log() {
  printf '%s %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$1" >> "$LOG"
}
say() {
  printf '%s\n' "$1" 2>/dev/null
}

if [ -f "$LOG" ] && [ "$(($(wc -c < "$LOG")))" -gt 262144 ]; then
  tail -c 131072 "$LOG" > "$LOG.tmp" && mv -f "$LOG.tmp" "$LOG"
fi

. "$HERE/backup.conf" || { log "读不到 backup.conf"; exit 1; }
if [ "$TRIGGER" = cron ]; then
  date +%s > "$HERE/last-cron"
fi

alive() {
  kill -0 "$1" 2>/dev/null || return 1
  A=$(ps -p "$1" -o args= 2>/dev/null) || return 0
  case "$A" in
    ""|*backup.sh*) return 0 ;;
  esac
  return 1
}

take_lock() {
  mkdir "$LOCK" 2>/dev/null && return 0
  P=$(cat "$LOCK/pid" 2>/dev/null)
  if [ -n "$P" ]; then
    alive "$P" && return 1
  else
    [ -n "$(find "$LOCK" -prune -mmin +2 2>/dev/null)" ] || return 1
  fi
  log "清理上次留下的锁"
  mv "$LOCK" "$LOCK.stale.$$" 2>/dev/null || return 1
  rm -rf "$LOCK.stale.$$"
  mkdir "$LOCK" 2>/dev/null
}

if ! take_lock; then
  log "另一个备份正在进行，这次没有运行"
  say "另一个备份正在进行"
  exit 3
fi
echo "$$" > "$LOCK/pid"

STARTED=$(date +%s)
RESULTS=""
FATAL=null
FAILED=0
CHILD=""
CUR=""
NAME=""

json_str() {
  printf '"'
  printf '%s' "$1" | tr '\000-\037' ' ' | sed 's/\\/\\\\/g; s/"/\\"/g' | tr -d '\n'
  printf '"'
}

write_status() {
  printf '{"started":%s,"finished":%s,"trigger":"%s","error":%s,"repos":[%s]}\n' \
    "$STARTED" "$1" "$TRIGGER" "$FATAL" "$RESULTS" > "$HERE/last-run.tmp" && mv -f "$HERE/last-run.tmp" "$HERE/last-run.json"
}

result() {
  ITEM="{\"repo\":$(json_str "$1"),\"ok\":$2,\"id\":$3,\"error\":$4}"
  if [ -z "$RESULTS" ]; then RESULTS="$ITEM"; else RESULTS="$RESULTS,$ITEM"; fi
  write_status null
}

# repo id ok error revision size
record() {
  printf '{"how":"scheduled","ok":%s,"error":%s,"revision":%s,"size_bytes":%s,"time":%s}\n' \
    "$3" "$4" "$5" "$6" "$NOW" > "$BACKUP/$1/.$2.json.tmp" && mv -f "$BACKUP/$1/.$2.json.tmp" "$BACKUP/$1/$2.json"
}

failed() {
  FAILED=1
  log "仓库 $1 备份没有完成：$2"
  say "@fail $1 $(printf '%s' "$2" | tr '\000-\037' ' ')"
  result "$1" false null "$(json_str "$2")"
}

cleanup() {
  rm -f "$HERE/hotcopy.out"
  rm -rf "$LOCK"
}

stopped() {
  trap '' TERM INT HUP
  if [ -n "$CHILD" ]; then
    kill "$CHILD" 2>/dev/null
    wait "$CHILD" 2>/dev/null
  fi
  if [ -n "$CUR" ]; then
    rm -rf "$CUR"
    failed "$NAME" "备份被取消或中断"
  fi
  write_status "$(date +%s)"
  log "备份被取消或中断"
  cleanup
  exit 4
}
trap stopped TERM INT HUP
trap '' PIPE

prune() {
  [ "$KEEP" -gt 0 ] || return 0
  GOOD=0
  BAD=0
  # Newest first: a record is written once, when its backup is made.
  ls -t "$1" | while IFS= read -r F; do
    case "$F" in
      [0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9]-[0-9]*.json) ;;
      *) continue ;;
    esac
    grep -q '"how": *"manual"' "$1/$F" && continue
    if grep -q '"ok": *true' "$1/$F"; then
      GOOD=$((GOOD + 1))
      [ "$GOOD" -gt "$KEEP" ] || continue
    else
      BAD=$((BAD + 1))
      [ "$BAD" -gt "$KEEP" ] || continue
    fi
    rm -rf "$1/${F%.json}" && rm -f "$1/$F" && log "按保留份数删除了 $1/${F%.json}"
  done
}

backup_one() {
  NAME="$1"
  echo "$NAME" > "$LOCK/repo"
  say "@start $NAME"
  if [ -f "$HERE/hold-$NAME" ]; then
    T=$(cat "$HERE/hold-$NAME" 2>/dev/null)
    if [ "$(($(date +%s) - ${T:-0}))" -lt 86400 ]; then
      failed "$NAME" "OpenSvn 正在恢复、删除或导入这个仓库，这次跳过"
      return
    fi
  fi
  DIR="$BACKUP/$NAME"
  if ! OUT=$(mkdir -p "$DIR" 2>&1); then
    failed "$NAME" "无法创建备份目录：$OUT"
    return
  fi
  rm -rf "$DIR"/.partial-*
  NOW=$(date +%s)
  BASE=$(date +%Y%m%d-%H%M%S)
  ID="$BASE"
  N=2
  while [ -e "$DIR/$ID" ] || [ -e "$DIR/$ID.json" ]; do
    ID="$BASE-$N"
    N=$((N + 1))
  done
  CUR="$DIR/.partial-$ID"
  "$SVNADMIN" hotcopy "$ROOT/$NAME" "$CUR" > "$HERE/hotcopy.out" 2>&1 &
  CHILD=$!
  wait "$CHILD"
  ST=$?
  CHILD=""
  if [ "$ST" -ne 0 ]; then
    REASON=$(tail -n 4 "$HERE/hotcopy.out" 2>/dev/null)
    [ -n "$REASON" ] || REASON="svnadmin hotcopy 退出码 $ST"
    rm -rf "$CUR"
    CUR=""
    record "$NAME" "$ID" false "$(json_str "$REASON")" null 0
    failed "$NAME" "$REASON"
    return
  fi
  REV=$("$SVNLOOK" youngest "$CUR" 2>/dev/null) || REV=null
  KB=$(du -sk "$CUR" | cut -f1)
  SIZE=$((${KB:-0} * 1024))
  # The record says "interrupted" until the copy has its final name.
  if ! record "$NAME" "$ID" false '"备份被中断"' null 0 || ! mv "$CUR" "$DIR/$ID" || ! record "$NAME" "$ID" true null "${REV:-null}" "$SIZE"; then
    rm -rf "$CUR"
    CUR=""
    failed "$NAME" "无法保存备份记录（磁盘可能满了）"
    return
  fi
  CUR=""
  log "仓库 $NAME 备份完成：$DIR/$ID"
  say "@ok $NAME"
  result "$NAME" true "\"$ID\"" null
  prune "$DIR"
}

log "开始备份（$TRIGGER）"
write_status null
if [ ! -d "$ROOT" ]; then
  FATAL=$(json_str "仓库根目录不存在或读不到：$ROOT")
  FAILED=1
  log "仓库根目录不存在或读不到：$ROOT"
  say "仓库根目录不存在或读不到：$ROOT"
else
  for D in "$ROOT"/*; do
    [ -f "$D/format" ] && [ -d "$D/db" ] && [ -d "$D/conf" ] || continue
    N_="${D##*/}"
    case "$N_" in
      conf|*[!A-Za-z0-9._-]*) continue ;;
    esac
    [ "${#N_}" -le 64 ] || continue
    backup_one "$N_"
  done
fi
write_status "$(date +%s)"
log "结束"
cleanup
exit "$FAILED"
"##;
// i18n-ignore-end

pub fn script_text() -> String {
    format!("{SCRIPT_HEAD}{UTF8_LOCALE_SH}{SCRIPT_BODY}")
}

#[derive(Debug, Clone)]
struct Conf {
    root: String,
    backup: String,
    svnadmin: String,
    svnlook: String,
    keep: u32,
    installed: i64,
}

impl Conf {
    fn text(&self) -> String {
        format!(
            "ROOT={}\nBACKUP={}\nSVNADMIN={}\nSVNLOOK={}\nKEEP={}\nINSTALLED={}\n",
            sh_quote(&self.root),
            sh_quote(&self.backup),
            sh_quote(&self.svnadmin),
            sh_quote(&self.svnlook),
            self.keep,
            self.installed
        )
    }

    fn parse(text: &str) -> Conf {
        let values: HashMap<&str, String> =
            text.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k, unquote(v))).collect();
        let get = |k: &str| values.get(k).cloned().unwrap_or_default();
        Conf {
            root: get("ROOT"),
            backup: get("BACKUP"),
            svnadmin: get("SVNADMIN"),
            svnlook: get("SVNLOOK"),
            keep: get("KEEP").parse().unwrap_or(0),
            installed: get("INSTALLED").parse().unwrap_or(0),
        }
    }
}

/// The reverse of `sh_quote`.
fn unquote(text: &str) -> String {
    match text.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')) {
        Some(inner) => inner.replace("'\\''", "'"),
        None => text.to_string(),
    }
}

fn state_dir(env: &Env) -> NodeResult<String> {
    let backup = env.cfg.backup_dir.trim_end_matches('/');
    if !env.cfg.backup_dir.starts_with('/') || env.cfg.backup_dir.contains(['\n', '\r']) {
        return Err(CommandError::other(tr!("备份目录必须是服务器上的绝对路径")));
    }
    Ok(format!("{backup}/.opensvn"))
}

fn root_of(env: &Env) -> String {
    let root = env.cfg.root.trim_end_matches('/');
    if root.is_empty() { "/".into() } else { root.into() }
}

// ------------------------------------------------------------------ crontab

/// Run a small sh script; arguments are `$1`.. and stdout comes back byte for byte.
fn sh_bytes(env: &Env, script: &str, args: &[&str]) -> NodeResult<(i32, Vec<u8>, String)> {
    let mut all = vec!["-c".to_string(), script.to_string(), "sh".to_string()];
    all.extend(args.iter().map(|a| a.to_string()));
    let mut out: Vec<u8> = Vec::new();
    let io = Streams { input: None, output: Some(&mut out) };
    let done = env.node.run_stream(Path::new("/bin/sh"), &all, io, &AtomicBool::new(false), &mut |_| {}, &mut |_| {})?;
    Ok((done.status, out, done.stderr))
}

#[derive(Debug)]
enum Crontab {
    /// Empty when the user has none.
    Text(Vec<u8>),
    /// Why cron cannot be used.
    Unusable { allowed: bool, reason: String },
}

fn read_crontab(env: &Env, program: &str) -> NodeResult<Crontab> {
    let (status, out, err) = sh_bytes(env, "command -v \"$1\" >/dev/null 2>&1 || exit 127; LC_ALL=C \"$1\" -l", &[program])?;
    let said = err.to_ascii_lowercase();
    if status == 0 {
        return Ok(Crontab::Text(out));
    }
    if status == 127 {
        return Ok(Crontab::Unusable { allowed: true, reason: tr!("服务器上没有 crontab 命令（没有安装 cron）") });
    }
    if said.contains("not allowed") {
        return Ok(Crontab::Unusable {
            allowed: false,
            reason: tr!("这个账号不允许使用 cron（见服务器的 /etc/cron.allow、/etc/cron.deny），需要管理员放行"),
        });
    }
    // Having no crontab is not a failure (cronie / vixie / macOS, then busybox).
    let none = said.contains("no crontab for") || (said.contains("can't open") && said.contains("no such file"));
    if out.is_empty() && none {
        return Ok(Crontab::Text(Vec::new()));
    }
    Err(CommandError::other(tr!("读取 crontab 失败，没有做任何改动：{value}", value = err.trim())))
}

fn usable(env: &Env, program: &str) -> NodeResult<Vec<u8>> {
    match read_crontab(env, program)? {
        Crontab::Text(t) => Ok(t),
        Crontab::Unusable { reason, .. } => Err(CommandError::other(reason)),
    }
}

/// One marked pair of lines.
#[derive(Debug, Clone)]
struct Block {
    root: String,
    /// Empty when the line under the header is gone or commented out.
    line: String,
    script: String,
}

impl Block {
    fn belongs_to(&self, root: &str, script: &str) -> bool {
        self.root == root || self.script == script
    }

    /// Server time and weekdays of the cron line.
    fn when(&self) -> Option<(String, Vec<u8>)> {
        let mut f = self.line.split_whitespace();
        let m: u32 = f.next()?.parse().ok()?;
        let h: u32 = f.next()?.parse().ok()?;
        let days = f.nth(2)?;
        Some((format!("{h:02}:{m:02}"), days.split(',').filter_map(|d| d.parse().ok()).collect()))
    }
}

fn script_of(line: &str) -> String {
    let Some(after) = line.split_once("/bin/sh ").map(|(_, a)| a) else { return String::new() };
    let quoted = after.split(" >/dev/null").next().unwrap_or("");
    unquote(&quoted.replace("\\%", "%"))
}

/// Take our blocks that `mine` picks out of the crontab; every other byte stays.
fn split_crontab(text: &[u8], mine: impl Fn(&Block) -> bool) -> (Vec<u8>, Vec<Block>) {
    let lines: Vec<&[u8]> = text.split_inclusive(|b| *b == b'\n').collect();
    let (mut rest, mut blocks) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < lines.len() {
        let line = String::from_utf8_lossy(lines[i]);
        let Some(root) = line.trim_end_matches(['\n', '\r']).strip_prefix(HEADER) else {
            rest.extend_from_slice(lines[i]);
            i += 1;
            continue;
        };
        let next = lines.get(i + 1).map(|l| String::from_utf8_lossy(l).trim().to_string()).unwrap_or_default();
        let paired = next.ends_with(MARK);
        let active = paired && !next.starts_with('#');
        let block = Block {
            root: root.to_string(),
            script: if paired { script_of(&next) } else { String::new() },
            line: if active { next } else { String::new() },
        };
        let count = if paired { 2 } else { 1 };
        if mine(&block) {
            blocks.push(block);
        } else {
            lines[i..i + count].iter().for_each(|l| rest.extend_from_slice(l));
        }
        i += count;
    }
    (rest, blocks)
}

fn cron_block(root: &str, script: &str, plan: &Plan) -> String {
    let (h, m) = plan.hour_minute();
    let days = if plan.weekdays.is_empty() {
        "*".to_string()
    } else {
        plan.weekdays.iter().map(u8::to_string).collect::<Vec<_>>().join(",")
    };
    // `%` means a line break to cron, even inside quotes.
    let script = sh_quote(script).replace('%', "\\%");
    format!("{HEADER}{root}\n{m} {h} * * {days} /bin/sh {script} >/dev/null 2>&1 {MARK}\n")
}

fn with_block(mut rest: Vec<u8>, block: &str) -> Vec<u8> {
    if !rest.is_empty() && !rest.ends_with(b"\n") {
        rest.push(b'\n');
    }
    rest.extend_from_slice(block.as_bytes());
    rest
}

fn trimmed(text: &[u8]) -> &[u8] {
    let end = text.iter().rposition(|b| *b != b'\n').map_or(0, |p| p + 1);
    &text[..end]
}

/// Install `next` as the crontab, keeping the old one in `dir`, and read it back.
fn write_crontab(env: &Env, program: &str, dir: &str, old: &[u8], next: &[u8]) -> NodeResult<()> {
    let stamp = super::timeutil::stamp_local(super::timeutil::unix_now());
    write_private(env, &format!("{dir}/crontab.before-{stamp}"), old)?;
    prune_crontab_copies(env, dir);
    let install = |content: &[u8]| -> NodeResult<()> {
        // From a complete file, never from a pipe that could be cut off half way.
        let file = format!("{dir}/crontab.new");
        write_private(env, &file, content)?;
        let (status, _, err) = sh_bytes(env, "LC_ALL=C \"$1\" \"$2\"", &[program, &file])?;
        let _ = env.node.remove_file(Path::new(&file));
        if status != 0 {
            return Err(CommandError::other(tr!("写入 crontab 失败：{value}", value = err.trim())));
        }
        Ok(())
    };
    install(next)?;
    let now = usable(env, program)?;
    if trimmed(&now) != trimmed(next) {
        let _ = install(old);
        return Err(CommandError::other(tr!("写入后读到的 crontab 和预期不一致，已尝试写回原内容；原内容保存在 {dir}", dir)));
    }
    Ok(())
}

/// Write a file only this account can read, at no moment more open than that: a crontab may hold
/// passwords in its variable lines.
pub(super) fn write_private(env: &Env, file: &str, content: &[u8]) -> NodeResult<()> {
    // A new 600 file (umask) takes the place of whatever was there.
    let script = "umask 077; t=\"$1.tmp.$$\"; rm -f \"$t\"; set -C; cat > \"$t\" && mv -f \"$t\" \"$1\" || { rm -f \"$t\"; exit 1; }";
    let args = ["-c".into(), script.into(), "sh".into(), file.into()];
    let out = env.node.run(Path::new("/bin/sh"), &args, Some(content), super::node::RUN_TIMEOUT, &mut |_| {})?;
    if !out.success() || env.node.read(Path::new(file))? != content {
        return Err(CommandError::other(tr!("无法完整写入 {file}：{error}", file, error = out.failure_text())));
    }
    Ok(())
}

fn prune_crontab_copies(env: &Env, dir: &str) {
    let Ok(entries) = env.node.list_dir(Path::new(dir)) else { return };
    let mut names: Vec<String> = entries.into_iter().map(|e| e.name).filter(|n| n.starts_with("crontab.before-")).collect();
    names.sort();
    let extra = names.len().saturating_sub(10);
    for name in &names[..extra] {
        let _ = env.node.remove_file(Path::new(&format!("{dir}/{name}")));
    }
}

static EDITING: Mutex<()> = Mutex::new(());

fn editing() -> MutexGuard<'static, ()> {
    EDITING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Our installed block for this node, if any.
fn installed(env: &Env, text: &[u8]) -> NodeResult<Option<Block>> {
    let script = format!("{}/backup.sh", state_dir(env)?);
    let root = root_of(env);
    let (_, blocks) = split_crontab(text, |b| b.belongs_to(&root, &script));
    // A block with a working line; the one for exactly this root first.
    let mut active: Vec<Block> = blocks.into_iter().filter(|b| !b.line.is_empty()).collect();
    active.sort_by_key(|b| b.root != root);
    Ok(active.into_iter().next())
}

/// Whether the daily backup inside the app may run: only when the server has no schedule of its
/// own. When that cannot be told, it does not run.
pub fn app_may_run(env: &Env, program: &str) -> bool {
    match read_crontab(env, program) {
        Ok(Crontab::Text(text)) => matches!(installed(env, &text), Ok(None)),
        Ok(Crontab::Unusable { .. }) => true,
        Err(_) => false,
    }
}

// ------------------------------------------------------------------ preview, save, remove

#[derive(Debug, Serialize)]
pub struct Preview {
    pub script_path: String,
    pub script: String,
    pub conf_path: String,
    pub conf: String,
    pub crontab_before: String,
    pub crontab_after: String,
}

struct Prepared {
    dir: String,
    conf: Conf,
    old: Vec<u8>,
    next: Vec<u8>,
}

fn prepare(env: &Env, program: &str, plan: &Plan) -> NodeResult<Prepared> {
    let plan = plan.checked()?;
    let dir = state_dir(env)?;
    let root = root_of(env);
    if root.contains(['\n', '\r']) {
        return Err(CommandError::other(tr!("仓库根目录无效")));
    }
    if !env.node.is_dir(Path::new(&root)) {
        return Err(CommandError::other(tr!("服务器上没有仓库根目录：{root}", root)));
    }
    let svnadmin = tools::require(env.node.as_ref(), "svnadmin")?.path;
    let svnlook = tools::require(env.node.as_ref(), "svnlook")?.path;
    let script = format!("{dir}/backup.sh");
    let old = usable(env, program)?;
    let (rest, _) = split_crontab(&old, |b| b.belongs_to(&root, &script));
    let block = cron_block(&root, &script, &plan);
    let next = with_block(rest, &block);
    let conf = Conf {
        root,
        backup: env.cfg.backup_dir.trim_end_matches('/').to_string(),
        svnadmin,
        svnlook,
        keep: plan.keep,
        installed: clock(env)?.now,
    };
    Ok(Prepared { dir, conf, old, next })
}

pub fn preview(env: &Env, program: &str, plan: &Plan) -> NodeResult<Preview> {
    let p = prepare(env, program, plan)?;
    Ok(Preview {
        script_path: format!("{}/backup.sh", p.dir),
        script: script_text(),
        conf_path: format!("{}/backup.conf", p.dir),
        conf: p.conf.text(),
        crontab_before: String::from_utf8_lossy(&p.old).into_owned(),
        crontab_after: String::from_utf8_lossy(&p.next).into_owned(),
    })
}

/// Replace a file by renaming a new one over it: a running script keeps reading the old one.
fn put(env: &Env, path: &str, text: &str) -> NodeResult<()> {
    let new = format!("{path}.new");
    env.node.write_atomic(Path::new(&new), text.as_bytes())?;
    env.node.rename(Path::new(&new), Path::new(path))
}

pub fn save(env: &Env, program: &str, plan: &Plan) -> NodeResult<Status> {
    {
        let _editing = editing();
        let p = prepare(env, program, plan)?;
        env.node.mkdir_all(Path::new(&p.dir))?;
        put(env, &format!("{}/backup.conf", p.dir), &p.conf.text())?;
        put(env, &format!("{}/backup.sh", p.dir), &script_text())?;
        write_crontab(env, program, &p.dir, &p.old, &p.next)?;
    }
    get(env, program)
}

/// Take the schedule off the server. Backups, the log and the last result stay.
pub fn remove(env: &Env, program: &str) -> NodeResult<Status> {
    {
        let _editing = editing();
        let dir = state_dir(env)?;
        let (root, script) = (root_of(env), format!("{dir}/backup.sh"));
        let old = usable(env, program)?;
        let (rest, blocks) = split_crontab(&old, |b| b.belongs_to(&root, &script));
        if !blocks.is_empty() {
            env.node.mkdir_all(Path::new(&dir))?;
            write_crontab(env, program, &dir, &old, &rest)?;
        }
        let mut scripts: Vec<String> = blocks.into_iter().map(|b| b.script).filter(|s| s.ends_with("/.opensvn/backup.sh")).collect();
        scripts.push(script);
        for s in scripts {
            let conf = format!("{}backup.conf", s.trim_end_matches("backup.sh"));
            for file in [s, conf] {
                if env.node.exists(Path::new(&file)) {
                    env.node.remove_file(Path::new(&file))?;
                }
            }
        }
    }
    get(env, program)
}

// ------------------------------------------------------------------ status

#[derive(Debug, Clone, Serialize)]
pub struct Timezone {
    pub name: String,
    /// `+0800`
    pub offset: String,
    /// Seconds since 1970 on the server.
    pub now: i64,
    /// The server's wall clock, `YYYY-MM-DD HH:MM`.
    pub now_text: String,
}

struct Clock {
    now: i64,
    offset: i64,
    zone: Timezone,
}

fn wall_text(secs: i64) -> String {
    let c = civil_from_unix(secs);
    format!("{:04}-{:02}-{:02} {:02}:{:02}", c.year, c.month, c.day, c.hour, c.minute)
}

fn parse_clock(text: &str) -> Option<Clock> {
    let mut f = text.split_whitespace();
    let now: i64 = f.next()?.parse().ok()?;
    let offset_text = f.next()?.to_string();
    let name = f.next().unwrap_or("").to_string();
    let n: i64 = offset_text.get(1..)?.parse().ok()?;
    let sign = if offset_text.starts_with('-') { -1 } else { 1 };
    let offset = sign * (n / 100 * 3600 + n % 100 * 60);
    let now_text = wall_text(now + offset);
    Some(Clock { now, offset, zone: Timezone { name, offset: offset_text, now, now_text } })
}

fn clock(env: &Env) -> NodeResult<Clock> {
    let (_, out, err) = sh_bytes(env, "date '+%s %z %Z'", &[])?;
    parse_clock(&String::from_utf8_lossy(&out)).ok_or_else(|| CommandError::other(tr!("读不到服务器时间：{value}", value = err.trim())))
}

/// The next start and the latest one that should have happened (seconds since 1970).
fn occurrences(plan: &Plan, now: i64, offset: i64) -> (Option<i64>, Option<i64>) {
    let wall = now + offset;
    let today = wall.div_euclid(86400);
    let (h, m) = plan.hour_minute();
    let at = |day: i64| day * 86400 + h * 3600 + m * 60;
    let next = (0..=7).map(|i| today + i).find(|d| plan.runs_on(*d) && at(*d) > wall).map(|d| at(d) - offset);
    let last = (0..=7).map(|i| today - i).find(|d| plan.runs_on(*d) && at(*d) <= wall - MISSED_GRACE).map(|d| at(d) - offset);
    (next, last)
}

#[derive(Debug, Clone, Serialize)]
pub struct CronState {
    /// The `crontab` command is there.
    pub available: bool,
    /// This account may use it.
    pub allowed: bool,
    /// The cron service: `running`, `stopped` or `unknown`.
    pub daemon: &'static str,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoResult {
    pub repo: String,
    pub ok: bool,
    pub id: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LastRun {
    pub started: i64,
    /// None while it runs, or when it was killed outright.
    pub finished: Option<i64>,
    /// `cron` or `manual`
    pub trigger: String,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub repos: Vec<RepoResult>,
}

#[derive(Debug, Serialize)]
pub struct Status {
    pub installed: bool,
    /// The installed files no longer match the node's settings: save again.
    pub stale: bool,
    pub stale_reasons: Vec<String>,
    pub time: Option<String>,
    pub weekdays: Vec<u8>,
    pub keep: Option<u32>,
    pub script_dir: Option<String>,
    pub next_run: Option<i64>,
    /// In the server's time.
    pub next_run_text: Option<String>,
    pub missed: bool,
    pub missed_at: Option<i64>,
    pub running: bool,
    pub running_repo: Option<String>,
    pub last_run: Option<LastRun>,
    pub cron: CronState,
    pub timezone: Timezone,
}

fn daemon(env: &Env) -> &'static str {
    // Without process 1 in sight the list is partial (hidepid, containers): then nothing is known.
    let script = "ps -p 1 -o pid= >/dev/null 2>&1 || exit 2; L=$(ps -A -o comm= 2>/dev/null) || exit 2; \
                  printf '%s\\n' \"$L\" | grep -E '(^|/)(cron|crond|fcron)$' >/dev/null && exit 0; \
                  [ \"$(uname -s)\" = Darwin ] && exit 2; exit 1";
    match sh_bytes(env, script, &[]) {
        Ok((0, ..)) => "running",
        Ok((1, ..)) => "stopped",
        _ => "unknown",
    }
}

/// The repository the script is busy with right now (empty between repositories); none when idle.
fn running(env: &Env, dir: &str) -> NodeResult<Option<String>> {
    let script = "P=$(cat \"$1/lock/pid\" 2>/dev/null); [ -n \"$P\" ] && kill -0 \"$P\" 2>/dev/null || exit 1; \
                  A=$(ps -p \"$P\" -o args= 2>/dev/null); case \"$A\" in \"\"|*backup.sh*) ;; *) exit 1 ;; esac; \
                  cat \"$1/lock/repo\" 2>/dev/null; exit 0";
    let (status, out, _) = sh_bytes(env, script, &[dir])?;
    Ok((status == 0).then(|| String::from_utf8_lossy(&out).trim().to_string()))
}

/// The script stays as it is, so its reasons are Chinese. The sentences it writes into result files
/// are shown in the current language; anything else (svnadmin's own words) comes back unchanged.
pub(super) fn shown_reason(text: String) -> String {
    known_reason(&text).unwrap_or(text)
}

/// Every sentence of `SCRIPT_BODY` that reaches a result file (a test checks that).
pub(super) fn known_reason(text: &str) -> Option<String> {
    // i18n-ignore-start: the sentences the script writes
    let detail = |start: &str| text.strip_prefix(start);
    Some(match text {
        "备份被取消或中断" => tr!("备份被取消或中断"),
        "备份被中断" => tr!("备份被中断"),
        "OpenSvn 正在恢复、删除或导入这个仓库，这次跳过" => tr!("OpenSvn 正在恢复、删除或导入这个仓库，这次跳过"),
        "无法保存备份记录（磁盘可能满了）" => tr!("无法保存备份记录（磁盘可能满了）"),
        _ => {
            if let Some(output) = detail("无法创建备份目录：") {
                tr!("无法创建备份目录：{output}", output)
            } else if let Some(status) = detail("svnadmin hotcopy 退出码 ") {
                tr!("svnadmin hotcopy 退出码 {status}", status)
            } else {
                let root = detail("仓库根目录不存在或读不到：")?;
                tr!("仓库根目录不存在或读不到：{root}", root)
            }
        }
    })
    // i18n-ignore-end
}

fn read_last_run(env: &Env, dir: &str) -> Option<LastRun> {
    let text = env.read_text(Path::new(&format!("{dir}/last-run.json"))).ok()?;
    let mut run: LastRun = serde_json::from_str(&text).ok()?;
    run.error = run.error.map(shown_reason);
    for repo in &mut run.repos {
        repo.error = repo.error.take().map(shown_reason);
    }
    Some(run)
}

pub fn get(env: &Env, program: &str) -> NodeResult<Status> {
    let own_dir = state_dir(env)?;
    let clock = clock(env)?;
    let mut cron = CronState { available: true, allowed: true, daemon: daemon(env), reason: None };
    let mut block = None;
    match read_crontab(env, program)? {
        Crontab::Text(text) => block = installed(env, &text)?,
        Crontab::Unusable { allowed, reason } => {
            cron.available = !allowed;
            cron.allowed = allowed;
            cron.reason = Some(reason);
        }
    }
    if cron.reason.is_none() && cron.daemon == "stopped" {
        cron.reason = Some(tr!("cron 服务没有在运行，定时任务不会执行；需要管理员启动它"));
    }
    let dir = block
        .as_ref()
        .and_then(|b| b.script.strip_suffix("/backup.sh"))
        .map_or_else(|| own_dir.clone(), str::to_string);
    let mut status = Status {
        installed: false,
        stale: false,
        stale_reasons: vec![],
        time: None,
        weekdays: vec![],
        keep: None,
        script_dir: None,
        next_run: None,
        next_run_text: None,
        missed: false,
        missed_at: None,
        running: false,
        running_repo: None,
        last_run: read_last_run(env, &dir),
        cron,
        timezone: clock.zone.clone(),
    };
    if let Some(repo) = running(env, &dir)? {
        status.running = true;
        status.running_repo = (!repo.is_empty()).then_some(repo);
    }
    let Some(block) = block else { return Ok(status) };
    status.installed = true;
    status.script_dir = Some(dir.clone());
    let conf = env.read_text(Path::new(&format!("{dir}/backup.conf"))).ok().map(|t| Conf::parse(&t));
    let script = env.read_text(Path::new(&format!("{dir}/backup.sh"))).ok();
    let reasons = &mut status.stale_reasons;
    if dir != own_dir {
        reasons.push(tr!("备份目录变了"));
    }
    if block.root != root_of(env) {
        reasons.push(tr!("仓库根目录变了"));
    }
    if conf.is_none() || script.is_none() {
        reasons.push(tr!("服务器上的脚本或配置不见了"));
    }
    if script.is_some_and(|s| s != script_text()) {
        reasons.push(tr!("脚本有新版本或被改过"));
    }
    if let Some(conf) = &conf {
        let tool = |name: &str| tools::find(env.node.as_ref(), name, false).map(|t| t.path);
        if tool("svnadmin").as_ref() != Some(&conf.svnadmin) || tool("svnlook").as_ref() != Some(&conf.svnlook) {
            reasons.push(tr!("svnadmin / svnlook 的位置变了"));
        }
        status.keep = Some(conf.keep);
    }
    status.stale = !status.stale_reasons.is_empty();
    let Some((time, weekdays)) = block.when() else { return Ok(status) };
    let plan = Plan { time: time.clone(), weekdays: weekdays.clone(), keep: 0 };
    status.time = Some(time);
    status.weekdays = weekdays;
    let (next, last) = occurrences(&plan, clock.now, clock.offset);
    status.next_run = next;
    status.next_run_text = next.map(|n| wall_text(n + clock.offset));
    let installed_at = conf.map_or(0, |c| c.installed);
    let last_cron = env.read_text(Path::new(&format!("{dir}/last-cron"))).ok().and_then(|t| t.trim().parse::<i64>().ok());
    // Two hours of slack: the clock moves once or twice a year.
    if let Some(expected) = last.filter(|e| *e > installed_at && !status.running && last_cron.is_none_or(|c| c < e - 7200)) {
        status.missed = true;
        status.missed_at = Some(expected);
    }
    Ok(status)
}

/// The end of the script's log.
pub fn log(env: &Env, program: &str) -> NodeResult<String> {
    let dir = match read_crontab(env, program) {
        Ok(Crontab::Text(t)) => installed(env, &t)?.and_then(|b| b.script.strip_suffix("/backup.sh").map(str::to_string)),
        _ => None,
    };
    let dir = match dir {
        Some(d) => d,
        None => state_dir(env)?,
    };
    let (_, out, _) = sh_bytes(env, "[ -f \"$1\" ] && tail -c 65536 \"$1\"", &[&format!("{dir}/backup.log")])?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

// ------------------------------------------------------------------ run now

#[derive(Debug, Clone, Serialize)]
pub struct RunProgress {
    pub node: String,
    /// `start`, `ok`, `fail` or `done`
    pub phase: &'static str,
    pub repo: Option<String>,
    pub line: String,
}

static RUNS: Mutex<Option<HashMap<String, Arc<AtomicBool>>>> = Mutex::new(None);

fn runs() -> MutexGuard<'static, Option<HashMap<String, Arc<AtomicBool>>>> {
    RUNS.lock().unwrap_or_else(|e| e.into_inner())
}

struct RunGuard(String);

impl Drop for RunGuard {
    fn drop(&mut self) {
        if let Some(m) = runs().as_mut() {
            m.remove(&self.0);
        }
    }
}

pub fn cancel(node: &str) -> bool {
    match runs().as_ref().and_then(|m| m.get(node)) {
        Some(flag) => {
            flag.store(true, Ordering::SeqCst);
            true
        }
        None => false,
    }
}

/// Set while the app is closing: no new run may start.
static CLOSING: AtomicBool = AtomicBool::new(false);

pub fn cancel_all() {
    runs().iter().flat_map(|m| m.values()).for_each(|f| f.store(true, Ordering::SeqCst));
}

/// `cancel_all` for good (the app is closing).
pub fn shutdown() {
    CLOSING.store(true, Ordering::SeqCst);
    cancel_all();
}

/// Whether no test run is going on.
pub fn idle() -> bool {
    runs().as_ref().is_none_or(|m| m.is_empty())
}

/// Run the installed script once, now.
pub fn run_now(env: &Env, program: &str, progress: &mut dyn FnMut(RunProgress)) -> NodeResult<Option<LastRun>> {
    let block = installed(env, &usable(env, program)?)?
        .ok_or_else(|| CommandError::with_kind(ErrorKind::NotFound, tr!("服务器上还没有安装定时备份，先保存设置")))?;
    let dir = block.script.trim_end_matches("/backup.sh").to_string();
    let id = env.cfg.id.clone();
    let cancel = {
        let mut runs = runs();
        if CLOSING.load(Ordering::SeqCst) {
            return Err(super::node::cancelled_error());
        }
        let map = runs.get_or_insert_with(HashMap::new);
        if map.contains_key(&id) {
            return Err(CommandError::with_kind(ErrorKind::ServerBusy, tr!("备份正在进行")));
        }
        let flag = Arc::new(AtomicBool::new(false));
        map.insert(id.clone(), flag.clone());
        flag
    };
    let _guard = RunGuard(id.clone());
    let event = |phase: &'static str, repo: Option<&str>, line: &str| RunProgress {
        node: id.clone(),
        phase,
        repo: repo.map(str::to_string),
        line: line.to_string(),
    };
    let args = vec![block.script.clone(), "manual".to_string()];
    let out = env.node.run_cancellable(Path::new("/bin/sh"), &args, RUN_LIMIT, &cancel, &mut |line| {
        let mut words = line.splitn(3, ' ');
        let phase = match words.next() {
            Some("@start") => "start",
            Some("@ok") => "ok",
            Some("@fail") => "fail",
            _ => return,
        };
        let repo = words.next();
        progress(event(phase, repo, &shown_reason(words.next().unwrap_or("").to_string())));
    });
    progress(event("done", None, ""));
    let out = out?;
    match out.status {
        0 | 1 => Ok(read_last_run(env, &dir)),
        3 => Err(CommandError::with_kind(ErrorKind::ServerBusy, tr!("服务器上另一个备份正在进行"))),
        _ => Err(CommandError::other(tr!("备份脚本没有正常结束：{error}", error = out.failure_text()))),
    }
}

// ------------------------------------------------------------------ keeping out of each other's way

/// While held, the server's script leaves the repository alone.
#[derive(Default)]
pub struct Hold {
    files: Vec<(Arc<dyn super::node::Node>, PathBuf)>,
}

impl Drop for Hold {
    fn drop(&mut self) {
        for (node, file) in &self.files {
            let _ = node.remove_file(file);
        }
    }
}

/// Before a restore or delete: refused while the server's script is copying this repository.
pub fn hold(env: &Env, repo: &str, verb: &str) -> NodeResult<Hold> {
    let mut held = Hold::default();
    let Ok(own) = state_dir(env) else { return Ok(held) };
    // On this computer there is nothing to ask unless a script is there.
    if env.node.is_local() && !env.node.is_dir(Path::new(&own)) {
        return Ok(held);
    }
    let mut dirs = vec![own];
    if let Ok(Crontab::Text(text)) = read_crontab(env, CRONTAB) {
        if let Some(dir) = installed(env, &text)?.and_then(|b| b.script.strip_suffix("/backup.sh").map(str::to_string)) {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    for dir in dirs.iter().filter(|d| env.node.is_dir(Path::new(d))) {
        let file = format!("{dir}/hold-{repo}");
        // Claim first, look second: the script does the same the other way round.
        sh_bytes(env, "date +%s > \"$1\"", &[&file])?;
        held.files.push((env.node.clone(), PathBuf::from(&file)));
        if running(env, dir)?.as_deref() == Some(repo) {
            return Err(CommandError::with_kind(
                ErrorKind::ServerBusy,
                tr!("服务器上的定时备份正在备份仓库 {repo}，不能{verb}。请等它完成后再试。", repo, verb),
            ));
        }
    }
    Ok(held)
}

/// A server wall-clock time, for the tests of `occurrences`.
#[cfg(all(test, unix))]
pub(super) fn wall(year: i64, month: u32, day: u32, hour: i64, minute: i64) -> i64 {
    super::timeutil::days_from_civil(year, month, day) * 86400 + hour * 3600 + minute * 60
}

#[cfg(all(test, unix))]
pub(super) fn occurrences_for_test(plan: &Plan, now: i64, offset: i64) -> (Option<i64>, Option<i64>) {
    occurrences(plan, now, offset)
}
