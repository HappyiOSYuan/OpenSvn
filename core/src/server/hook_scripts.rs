// OpenSvn original code. The scripts behind the hook forms: one check script per hook (and one
// for the directory rules of pre-commit) with its settings file, and the entry script that runs
// it before the repository's own `<hook>.local`. sh for macOS / Linux, .bat + PowerShell for
// Windows.
//
// The scripts carry no settings: what the user typed lives only in the settings file, single
// quoted (unix) or JSON (Windows), and the notification address in a file of its own.
// A check script also answers `--try` (the inputs on standard input), so that a trial run uses
// the very same logic as the hook.

use serde_json::Value;

use super::hook_forms::{CheckCfg, Period};
use super::hook_rules::UTF8_LOCALE_SH;
use super::hooks::sh_quote;

/// Marks an entry script written for the hook forms (post-commit keeps the older marker).
pub const HOOK_MARKER: &str = "OPENSVN-HOOK-CHAIN";
/// The key of the directory rules (they are one of the checks of pre-commit).
pub const DIRS: &str = "dir-rules";
/// Printed by a check script in a trial run: the name of a rule that refused.
pub const TRY_RULE: &str = "OPENSVN-TRY-RULE: ";
/// The directory in the repository for the records.
pub const LOG_DIR: &str = "opensvn-logs";

/// Hooks whose work happens after the operation: they record and notify, they cannot refuse.
pub fn is_post(hook: &str) -> bool {
    hook.starts_with("post-")
}

pub fn script_name(platform: &str, key: &str) -> String {
    let ext = if platform == "windows" { "ps1" } else { "sh" };
    format!("opensvn-{key}.{ext}")
}

pub fn conf_name(key: &str) -> String {
    format!("opensvn-{key}.conf")
}

/// Where the notification address of a hook is kept.
pub fn url_name(key: &str) -> String {
    format!("opensvn-{key}.url")
}

/// The format a group robot expects, told by the address.
pub fn notify_format(url: &str) -> &'static str {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("").split(':').next().unwrap_or("").to_ascii_lowercase();
    match host.trim_end_matches('.') {
        "qyapi.weixin.qq.com" => "wecom",
        "oapi.dingtalk.com" => "dingtalk",
        "open.feishu.cn" | "open.larksuite.com" => "feishu",
        "hooks.slack.com" => "slack",
        _ => "generic",
    }
}

fn minutes(time: &str) -> u32 {
    let (h, m) = time.split_once(':').unwrap_or(("0", "0"));
    h.parse::<u32>().unwrap_or(0) * 60 + m.parse::<u32>().unwrap_or(0)
}

/// `135:540:1080 67:0:1440`: the days, the start and the end in minutes.
fn periods(list: &[Period]) -> String {
    list.iter()
        .map(|p| format!("{}:{}:{}", p.days.iter().map(u8::to_string).collect::<String>(), minutes(&p.start), minutes(&p.end)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn flag(on: bool) -> String {
    if on { "1" } else { "0" }.to_string()
}

fn access_vars(prefix: &str, rule: &super::hook_forms::AccessRule) -> Vec<(String, String)> {
    vec![
        (format!("{prefix}ALLOWED"), rule.allowed.join(" ")),
        (format!("{prefix}EXCEPT"), rule.exceptions.join(" ")),
        (format!("{prefix}PERIODS"), periods(&rule.periods)),
        (format!("{prefix}MESSAGE"), rule.message.clone()),
    ]
}

/// What the sh script reads, besides the JSON OpenSvn reads back.
fn unix_vars(cfg: &CheckCfg) -> Vec<(String, String)> {
    let v = |k: &str, value: String| (k.to_string(), value);
    match cfg {
        CheckCfg::StartCommit(c) => access_vars("OS_", &c.rule),
        CheckCfg::Dirs(rules) => {
            let mut out = vec![
                v("OS_COUNT", rules.len().to_string()),
                v("OS_NEEDS_UTF8", flag(rules.iter().any(|r| r.enabled && !r.path.is_ascii()))),
            ];
            for (i, r) in rules.iter().enumerate() {
                let p = format!("OS_R{}_", i + 1);
                out.push((format!("{p}ON"), flag(r.enabled)));
                out.push((format!("{p}NAME"), r.name.clone()));
                out.push((format!("{p}PATH"), r.path.clone()));
                out.push((format!("{p}REC"), flag(r.recursive)));
                out.extend(access_vars(&p, &r.rule));
            }
            out
        }
        CheckCfg::Revprop(c) => vec![v("OS_MODE", c.mode.clone()), v("OS_ALLOWED", c.allowed.join(" ")), v("OS_MESSAGE", c.message.clone())],
        CheckCfg::PreLock(c) => vec![
            v("OS_ALLOWED", c.allowed.join(" ")),
            v("OS_PATHS", c.paths.join("\n")),
            v("OS_EXTS", c.extensions.join(" ")),
            v("OS_NONASCII", flag(c.paths.iter().any(|p| !p.is_ascii()))),
            v("OS_FORBID_STEAL", flag(c.forbid_steal)),
            v("OS_STEAL_EXCEPT", c.steal_exceptions.join(" ")),
            v("OS_MESSAGE", c.message.clone()),
        ],
        CheckCfg::PreUnlock(c) => {
            vec![v("OS_RESTRICT", flag(c.restrict)), v("OS_ALLOWED", c.allowed.join(" ")), v("OS_MESSAGE", c.message.clone())]
        }
        CheckCfg::PostCommit(c) => notify_vars(&c.notify),
        CheckCfg::PostRevprop(c) => {
            let mut out = vec![v("OS_LOG", flag(c.log))];
            out.extend(notify_vars(&c.notify));
            out
        }
        CheckCfg::PostLock(c) => {
            let mut out = vec![v("OS_LOG", flag(c.log))];
            out.extend(notify_vars(&c.notify));
            out
        }
    }
}

fn notify_vars(n: &super::hook_forms::Notify) -> Vec<(String, String)> {
    vec![("OS_NOTIFY".into(), flag(n.enabled)), ("OS_FORMAT".into(), notify_format(&n.url).into())]
}

/// The settings file. The notification address is never in it.
pub fn conf_text(platform: &str, key: &str, cfg: &CheckCfg, svnlook: &str) -> String {
    let stored = cfg.without_url();
    if platform == "windows" {
        let format = cfg.notify().map(|n| notify_format(&n.url)).unwrap_or("generic");
        return serde_json::to_string_pretty(&serde_json::json!({
            "hook": key, "svnlook": svnlook, "format": format, "config": stored,
        }))
        .unwrap_or_default();
    }
    let mut out = String::from("# OpenSvn hook settings. Written by OpenSvn; change it in OpenSvn.\n");
    let mut pairs = vec![
        ("OPENSVN_CONF".to_string(), key.to_string()),
        ("OPENSVN_JSON".to_string(), stored.to_string()),
        ("OS_SVNLOOK".to_string(), svnlook.to_string()),
    ];
    pairs.extend(unix_vars(cfg));
    pairs.push(("OPENSVN_CONF_END".to_string(), "1".to_string()));
    for (k, value) in pairs {
        out.push_str(&format!("{k}={}\n", sh_quote(&value)));
    }
    out
}

/// The settings (as JSON) and the svnlook path of a settings file.
pub fn parse_conf(platform: &str, key: &str, text: &str) -> Option<(Value, String)> {
    if platform == "windows" {
        let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        (v.get("hook")?.as_str()? == key).then_some(())?;
        return Some((v.get("config")?.clone(), v.get("svnlook")?.as_str()?.to_string()));
    }
    let mut map = super::hook_rules::parse_quoted_conf(text);
    (map.get("OPENSVN_CONF")? == key && map.contains_key("OPENSVN_CONF_END")).then_some(())?;
    Some((serde_json::from_str(&map.remove("OPENSVN_JSON")?).ok()?, map.remove("OS_SVNLOOK")?))
}

// ------------------------------------------------------------------ sh

// i18n-ignore-start: script written to the server, the same in both languages
const SH_HEAD: &str = r##"#!/bin/sh
# OPENSVN-HOOK-CHECK
# Written by OpenSvn. Do not edit; change the settings in OpenSvn and save again.
PATH=/usr/bin:/bin:/usr/local/bin:/opt/homebrew/bin
export PATH
set -f
HERE="${0%/*}"
TRY=0
if [ "$1" = "--try" ]; then
  TRY=1
fi

# The check cannot do its job: refuse and say why.
cannot() {
  printf '%s\n' "$1" >&2
  if [ "$TRY" = 1 ]; then exit 2; fi
  exit 1
}
finish() {
  if [ "$1" = 0 ]; then exit 0; fi
  if [ "$TRY" = 1 ]; then exit "$1"; fi
  exit 1
}
"##;

const SH_CONF: &str = r##"if [ ! -r "$CONF" ]; then
  cannot "OpenSvn 的钩子设置读不到：${CONF}。为安全起见，这次操作被拒绝，请联系服务器管理员。"
fi
set -a
. "$CONF" || cannot "OpenSvn 的钩子设置无法读取：${CONF}。为安全起见，这次操作被拒绝，请联系服务器管理员。"
set +a
if [ "$OPENSVN_CONF" != "$OPENSVN_KEY" ] || [ "$OPENSVN_CONF_END" != 1 ]; then
  cannot "OpenSvn 的钩子设置不完整：${CONF}。为安全起见，这次操作被拒绝，请联系服务器管理员。"
fi
"##;

/// The inputs of a trial run, one per line.
const SH_TRY_INPUT: &str = r##"if [ "$TRY" = 1 ]; then
  REPOS="${HERE%/*}"
  IFS= read -r OS_USER
  IFS= read -r OS_DAY
  IFS= read -r OS_TIME
  IFS= read -r OS_STEAL
  IFS= read -r OS_REV
else
  REPOS="$1"
  OS_DAY=$(date +%u)
  OS_TIME=$(date +%H:%M)
fi
OS_REPOS="$REPOS"
"##;

/// awk: groups (read from the authz file the repository uses, only when a rule names one),
/// periods and who is let through.
const SH_AWK_LIB: &str = r##"LIB='
function cannot(m) { print m; bad = 1; exit 2 }
function trim(s) { sub(/^[ \t\r]+/, "", s); sub(/[ \t\r]+$/, "", s); return s }
function bom(s) { if (substr(s, 1, 3) == "\357\273\277") s = substr(s, 4); return s }
function load_groups(    repos, cf, line, sec, k, v, n, r, azdb, gdb, file, cur) {
  if (loaded) return
  loaded = 1
  repos = ENVIRON["OS_REPOS"]
  cf = repos "/conf/svnserve.conf"
  while ((r = (getline line < cf)) > 0) {
    line = trim(bom(line))
    if (line ~ /^\[/) { sec = line; continue }
    n = index(line, "=")
    if (line ~ /^[#;]/ || !n || sec != "[general]") continue
    k = tolower(trim(substr(line, 1, n - 1)))
    v = trim(substr(line, n + 1))
    if (k == "authz-db") azdb = v
    if (k == "groups-db") gdb = v
  }
  if (r < 0) cannot("OpenSvn 读不到仓库的 svnserve.conf，没法按组判断，这次操作被拒绝：" cf)
  close(cf)
  file = gdb != "" ? gdb : azdb
  if (file == "") cannot("OpenSvn 的规则里用到了组，但仓库的 svnserve.conf 没有设置 authz-db，这次操作被拒绝。")
  if (file ~ /^file:/ || file ~ /^\^\//) cannot("组定义放在仓库内部，OpenSvn 的钩子读不到，这次操作被拒绝：" file)
  if (file !~ /^\//) file = repos "/conf/" file
  sec = ""
  while ((r = (getline line < file)) > 0) {
    line = bom(line)
    if (trim(line) == "" || trim(line) ~ /^[#;]/) continue
    if (line ~ /^[ \t]/ && cur != "" && trim(line) !~ /^\[/) { G[cur] = G[cur] "," trim(line); continue }
    cur = ""
    line = trim(line)
    if (line ~ /^\[/) { sec = line; continue }
    n = index(line, "=")
    if (!n) continue
    k = trim(substr(line, 1, n - 1))
    v = trim(substr(line, n + 1))
    if (sec == "[groups]") { G[k] = v; cur = k }
    if (sec == "[aliases]") AL[k] = v
  }
  if (r < 0) cannot("OpenSvn 读不到权限文件，没法按组判断，这次操作被拒绝：" file)
  close(file)
}
function member(g, user,    n, i, m, parts) {
  if (g in seen) return 0
  seen[g] = 1
  if (!(g in G)) return 0
  n = split(G[g], parts, ",")
  for (i = 1; i <= n; i++) {
    m = trim(parts[i])
    if (m == "") continue
    if (substr(m, 1, 1) == "@") { if (member(substr(m, 2), user)) return 1 }
    else if (substr(m, 1, 1) == "&") { if ((substr(m, 2) in AL) && (AL[substr(m, 2)] "") == (user "")) return 1 }
    else if ((m "") == (user "")) return 1
  }
  return 0
}
function listed(list, user,    n, i, a) {
  n = split(list, a, " ")
  for (i = 1; i <= n; i++) if (substr(a[i], 1, 1) == "@") load_groups()
  if (user == "") return 0
  for (i = 1; i <= n; i++) {
    if (substr(a[i], 1, 1) == "@") {
      split("", seen)
      if (member(substr(a[i], 2), user)) return 1
    } else if ((a[i] "") == (user "")) return 1
  }
  return 0
}
function in_periods(list,    n, i, a, f, s, e, day, prev, now, t) {
  n = split(list, a, " ")
  if (n == 0) return 1
  day = ENVIRON["OS_DAY"] + 0
  prev = day == 1 ? 7 : day - 1
  split(ENVIRON["OS_TIME"], t, ":")
  now = t[1] * 60 + t[2]
  for (i = 1; i <= n; i++) {
    split(a[i], f, ":")
    s = f[2] + 0
    e = f[3] + 0
    if (s < e) { if (index(f[1], day "") && now >= s && now < e) return 1 }
    else if ((index(f[1], day "") && now >= s) || (index(f[1], prev "") && now < e)) return 1
  }
  return 0
}
function let_through(prefix,    user) {
  user = ENVIRON["OS_USER"]
  if (listed(ENVIRON[prefix "EXCEPT"], user)) return 1
  if (!in_periods(ENVIRON[prefix "PERIODS"])) return 1
  return listed(ENVIRON[prefix "ALLOWED"], user)
}
function under(e, p) { return p == "/" || e == p || index(e, p "/") == 1 }
'
"##;

const SH_START_COMMIT: &str = r##"if [ "$TRY" = 0 ]; then
  OS_USER="$2"
fi
export OS_USER OS_DAY OS_TIME OS_REPOS
LC_ALL=C awk "$LIB"'
BEGIN {
  if (!let_through("OS_")) { print ENVIRON["OS_MESSAGE"]; exit 1 }
  exit 0
}' >&2
finish $?
"##;

const SH_NEEDS_UTF8: &str = r##"case "${LC_ALL:-}" in
  *[Uu][Tt][Ff]*) ;;
  *)
    if [ "$OS_NEEDS_UTF8" = 1 ]; then
      cannot "OpenSvn 目录规则无法运行：这台服务器没有 UTF-8 语言环境，读不出规则里的中文路径。为安全起见，这次提交被拒绝，请联系服务器管理员。"
    fi
    ;;
esac
"##;

const SH_DIRS: &str = r##"BROKEN="OpenSvn 目录规则读不到这次提交的内容（svnlook 运行失败）。为安全起见，这次提交被拒绝。"
if [ "$TRY" = 1 ]; then
  CHANGED=$(while IFS= read -r P; do if [ -n "$P" ]; then printf 'U   %s\n' "${P#/}"; fi; done)
else
  OS_USER=$("$OS_SVNLOOK" author -t "$2" "$REPOS" 2>/dev/null) || cannot "$BROKEN"
  CHANGED=$("$OS_SVNLOOK" changed -t "$2" "$REPOS" 2>/dev/null) || cannot "$BROKEN"
  case "$CHANGED" in
    *'?\'[0-9][0-9][0-9]*|*'{U+'*)
      if [ "$OS_NEEDS_UTF8" = 1 ]; then
        cannot "OpenSvn 目录规则读不出这次提交里的中文路径。为安全起见，这次提交被拒绝，请联系服务器管理员。"
      fi
      ;;
  esac
fi
OS_TRY="$TRY"
export OS_USER OS_DAY OS_TIME OS_REPOS OS_TRY
printf '%s\n' "$CHANGED" | LC_ALL=C awk "$LIB"'
BEGIN {
  n = ENVIRON["OS_COUNT"] + 0
  for (i = 1; i <= n; i++) {
    on[i] = ENVIRON["OS_R" i "_ON"] == "1"
    path[i] = ENVIRON["OS_R" i "_PATH"]
    rec[i] = ENVIRON["OS_R" i "_REC"] == "1"
  }
}
length($0) >= 4 {
  act = substr($0, 1, 1)
  e = "/" substr($0, 5)
  sub(/\/$/, "", e)
  if (e == "") e = "/"
  for (i = 1; i <= n; i++) {
    if (!on[i] || hit[i]) continue
    p = path[i]
    if (under(e, p)) {
      if (rec[i] || e == p) hit[i] = 1
      else if (index(substr(e, (p == "/" ? 2 : length(p) + 2)), "/") == 0) hit[i] = 1
    } else if ((act == "D" || act == "R") && index(p, e "/") == 1) hit[i] = 1
  }
}
END {
  if (bad) exit 2
  refused = 0
  for (i = 1; i <= n; i++) {
    if (hit[i] && !let_through("OS_R" i "_")) {
      print ENVIRON["OS_R" i "_MESSAGE"]
      if (ENVIRON["OS_TRY"] == "1") print "OPENSVN-TRY-RULE: " ENVIRON["OS_R" i "_NAME"]
      refused = 1
    }
  }
  exit refused
}' >&2
finish $?
"##;

const SH_REVPROP: &str = r##"if [ "$TRY" = 1 ]; then
  PROP=svn:log
  ACTION=M
else
  OS_REV="$2"
  OS_USER="$3"
  PROP="$4"
  ACTION="$5"
fi
if [ "$PROP" != "svn:log" ]; then
  printf '这个仓库只允许修改提交说明（svn:log），不能改 %s。\n' "$PROP" >&2
  finish 1
fi
if [ "$ACTION" = D ]; then
  echo "提交说明不能删除。" >&2
  finish 1
fi
case "$OS_MODE" in
  own|own_or_listed)
    OWNER=$("$OS_SVNLOOK" author -r "$OS_REV" "$REPOS" 2>/dev/null) || cannot "OpenSvn 读不到这个版本的作者（svnlook 运行失败）。为安全起见，这次修改被拒绝。"
    if [ -n "$OS_USER" ] && [ "$OS_USER" = "$OWNER" ]; then
      finish 0
    fi
    ;;
  listed) ;;
  *) cannot "OpenSvn 的钩子设置不完整：${CONF}。为安全起见，这次操作被拒绝，请联系服务器管理员。" ;;
esac
if [ "$OS_MODE" = own ]; then
  printf '%s\n' "$OS_MESSAGE" >&2
  finish 1
fi
export OS_USER OS_REPOS
LC_ALL=C awk "$LIB"'
BEGIN {
  if (!listed(ENVIRON["OS_ALLOWED"], ENVIRON["OS_USER"])) { print ENVIRON["OS_MESSAGE"]; exit 1 }
  exit 0
}' >&2
finish $?
"##;

const SH_PRE_LOCK: &str = r##"if [ "$TRY" = 1 ]; then
  IFS= read -r OS_PATH
else
  OS_PATH="$2"
  OS_USER="$3"
  OS_STEAL="$5"
fi
case "$OS_PATH" in
  *'?\'[0-9][0-9][0-9]*|*'{U+'*)
    if [ "$OS_NONASCII" = 1 ]; then
      cannot "OpenSvn 锁定规则读不出中文路径（svnserve 没有使用 UTF-8 语言环境）。为安全起见，这次锁定被拒绝，请联系服务器管理员。"
    fi
    ;;
esac
export OS_USER OS_PATH OS_STEAL OS_REPOS
# Standard output of pre-lock is the lock token: nothing may be written there.
LC_ALL=C awk "$LIB"'
BEGIN {
  e = ENVIRON["OS_PATH"]
  if (substr(e, 1, 1) != "/") e = "/" e
  n = split(ENVIRON["OS_PATHS"], p, "\n")
  in_path = n == 0
  for (i = 1; i <= n; i++) if (under(e, p[i])) in_path = 1
  m = split(ENVIRON["OS_EXTS"], x, " ")
  in_ext = m == 0
  low = tolower(e)
  for (i = 1; i <= m; i++) {
    tail = "." x[i]
    if (length(low) > length(tail) && substr(low, length(low) - length(tail) + 1) == tail) in_ext = 1
  }
  # Only these folders and file types may be locked, whoever asks.
  if (!in_path || !in_ext) { print ENVIRON["OS_MESSAGE"]; exit 1 }
  user = ENVIRON["OS_USER"]
  if (ENVIRON["OS_ALLOWED"] != "" && !listed(ENVIRON["OS_ALLOWED"], user)) { print ENVIRON["OS_MESSAGE"]; exit 1 }
  if (ENVIRON["OS_STEAL"] == "1" && ENVIRON["OS_FORBID_STEAL"] == "1" && !listed(ENVIRON["OS_STEAL_EXCEPT"], user)) { print ENVIRON["OS_MESSAGE"]; exit 1 }
  exit 0
}' >&2
finish $?
"##;

const SH_PRE_UNLOCK: &str = r##"if [ "$TRY" = 1 ]; then
  IFS= read -r OS_PATH
else
  OS_PATH="$2"
  OS_USER="$3"
  OS_STEAL="$5"
fi
if [ "$OS_RESTRICT" != 1 ] || [ "$OS_STEAL" != 1 ]; then
  finish 0
fi
# Releasing one's own lock by force is not breaking somebody's lock.
# A trial run takes the caller's word that the lock is somebody else's.
if [ "$TRY" = 0 ] && [ -n "$OS_USER" ]; then
  OWNER=$("$OS_SVNLOOK" lock "$REPOS" "$OS_PATH" 2>/dev/null | sed -n 's/^Owner: //p')
  if [ "$OWNER" = "$OS_USER" ]; then
    finish 0
  fi
fi
export OS_USER OS_REPOS
LC_ALL=C awk "$LIB"'
BEGIN {
  if (!listed(ENVIRON["OS_ALLOWED"], ENVIRON["OS_USER"])) { print ENVIRON["OS_MESSAGE"]; exit 1 }
  exit 0
}' >&2
finish $?
"##;

/// Records and notifications of the post hooks. Nothing here may delay the client or fail loudly.
const SH_POST_LIB: &str = r##"LOGDIR="$REPOS/opensvn-logs"
URLFILE="$HERE/opensvn-$OPENSVN_KEY.url"
NAME="${REPOS%/}"
NAME="${NAME##*/}"
NOW=$(date '+%Y-%m-%d %H:%M:%S')
NL='
'

# One line out of a text: backslash, newline, tab and return are written as two characters.
esc() {
  LC_ALL=C awk 'BEGIN { b = sprintf("%c", 92) }
  {
    n = split($0, a, /\\/); s = a[1]; for (i = 2; i <= n; i++) s = s b b a[i]
    n = split(s, a, /\t/); s = a[1]; for (i = 2; i <= n; i++) s = s b "t" a[i]
    n = split(s, a, /\r/); s = a[1]; for (i = 2; i <= n; i++) s = s b "r" a[i]
    printf "%s%s", (NR > 1 ? b "n" : ""), s
  }'
}

# Appends standard input to the record of this hook; over 10 MB one older file is kept.
record() {
  if [ "$OS_LOG" != 1 ]; then
    cat >/dev/null
    return 0
  fi
  if [ ! -d "$LOGDIR" ]; then
    mkdir "$LOGDIR" 2>/dev/null
  fi
  FILE="$LOGDIR/$OPENSVN_KEY.log"
  if [ -f "$FILE" ] && [ "$(wc -c <"$FILE" 2>/dev/null)" -gt 10485760 ]; then
    mv -f "$FILE" "$FILE.1" 2>/dev/null
  fi
  { cat 2>/dev/null >>"$FILE"; } 2>/dev/null || cat >/dev/null
}

# The curl settings, address and body included, so that neither is a process argument.
NOTIFY_AWK='
function rep(s, re, with,    n, a, i, o) { n = split(s, a, re); o = a[1]; for (i = 2; i <= n; i++) o = o with a[i]; return o }
BEGIN { b = sprintf("%c", 92); q = sprintf("%c", 34) }
{ t = t (NR > 1 ? "\n" : "") $0 }
END {
  if (length(t) > 1800) {
    cut = 1800
    for (i = 128; i < 192; i++) cont[sprintf("%c", i)] = 1
    while (cut > 0 && (substr(t, cut + 1, 1) in cont)) cut--
    t = substr(t, 1, cut) "..."
  }
  t = rep(t, "\\\\", b b)
  # Newlines first: splitting on one character, this awk also splits at newlines.
  t = rep(t, "\n", b "n")
  t = rep(t, "\r", b "r")
  t = rep(t, "\t", b "t")
  t = rep(t, q, b q)
  for (i = 1; i < 32; i++) {
    c = sprintf("%c", i)
    if (index(t, c)) t = rep(t, c, b sprintf("u%04x", i))
  }
  f = ENVIRON["OS_FORMAT"]
  if (f == "wecom" || f == "dingtalk") j = "{\"msgtype\":\"text\",\"text\":{\"content\":\"" t "\"}}"
  else if (f == "feishu") j = "{\"msg_type\":\"text\",\"content\":{\"text\":\"" t "\"}}"
  else j = "{\"text\":\"" t "\"}"
  j = rep(j, "\\\\", b b)
  j = rep(j, q, b q)
  if ((getline url < ENVIRON["OS_URLFILE"]) <= 0) exit 1
  print "url = " q url q
  print "header = " q "Content-Type: application/json; charset=utf-8" q
  print "data-binary = " q j q
  print "proto = " q "=http,https" q
  print "max-time = 5"
  print "silent"
  print "globoff"
  print "noproxy = " q "127.0.0.1,localhost" q
  print "write-out = " q b "n%{http_code}" q
}'

# Sends in the background, detached from the hook's output so that nobody waits for it.
notify() {
  if [ "$OS_NOTIFY" != 1 ]; then
    return 0
  fi
  (
    if [ ! -d "$LOGDIR" ]; then mkdir "$LOGDIR"; fi
    RESULT=""
    if ! command -v curl >/dev/null; then
      RESULT=nocurl
    elif [ ! -r "$URLFILE" ]; then
      RESULT=nourl
    else
      OUT=$(printf '%s' "$1" | OS_URLFILE="$URLFILE" LC_ALL=C awk "$NOTIFY_AWK" | curl -q --config -)
      ST=$?
      CODE="${OUT##*"$NL"}"
      BODY="${OUT%"$NL"*}"
      KEY=errcode
      if [ "$OS_FORMAT" = feishu ]; then KEY=code; fi
      REPLY=$(printf '%s' "$BODY" | tr '\n' ' ' | sed -n "s/.*\"$KEY\"[ ]*:[ ]*\(-\{0,1\}[0-9][0-9]*\).*/\1/p")
      if [ "$ST" = 28 ]; then
        RESULT=timeout
      elif [ "$ST" != 0 ]; then
        RESULT="curl:$ST"
      else
        case "$CODE" in
          2??)
            case "$OS_FORMAT" in
              wecom|dingtalk|feishu) if [ -n "$REPLY" ] && [ "$REPLY" != 0 ]; then RESULT="reply:$REPLY"; fi ;;
            esac
            ;;
          *) RESULT="http:$CODE" ;;
        esac
      fi
    fi
    STATE=ok
    if [ -n "$RESULT" ]; then STATE=fail; fi
    printf '%s\t%s\t%s\n' "$STATE" "$(date '+%Y-%m-%dT%H:%M:%S%z')" "$RESULT" >"$LOGDIR/$OPENSVN_KEY.notify.$$" &&
      mv -f "$LOGDIR/$OPENSVN_KEY.notify.$$" "$LOGDIR/$OPENSVN_KEY.notify"
  ) </dev/null >/dev/null 2>&1 &
}
"##;

const SH_POST_COMMIT: &str = r##"REV="$2"
AUTHOR=$("$OS_SVNLOOK" author -r "$REV" "$REPOS" 2>/dev/null)
MESSAGE=$("$OS_SVNLOOK" propget --revprop -r "$REV" "$REPOS" svn:log 2>/dev/null)
notify "仓库 $NAME 版本 ${REV}：${AUTHOR:-匿名用户} 提交了修改$NL$MESSAGE"
exit 0
"##;

const SH_POST_REVPROP: &str = r##"REV="$2"
WHO="${3:-匿名用户}"
PROP="$4"
ACTION="$5"
OLD=$(cat)
NEW=$("$OS_SVNLOOK" propget --revprop -r "$REV" "$REPOS" "$PROP" 2>/dev/null)
printf '%s\t%s\tr%s\t%s\t%s\t旧：%s\t新：%s\n' "$NOW" "$WHO" "$REV" "$PROP" "$ACTION" \
  "$(printf '%s' "$OLD" | esc)" "$(printf '%s' "$NEW" | esc)" | record
notify "仓库 $NAME 版本 ${REV}：$WHO 修改了 $PROP$NL$NEW"
exit 0
"##;

/// post-lock and post-unlock: the paths come on standard input.
const SH_POST_LOCK: &str = r##"WHO="${2:-匿名用户}"
PATHS=$(cat)
VERB=锁定
if [ "$OPENSVN_KEY" = post-unlock ]; then VERB=解锁; fi
printf '%s\n' "$PATHS" | OS_WHO="$WHO" OS_NOW="$NOW" OS_VERB="$VERB" LC_ALL=C awk '
BEGIN { b = sprintf("%c", 92) }
$0 != "" {
  n = split($0, a, /\\/); s = a[1]; for (i = 2; i <= n; i++) s = s b b a[i]
  n = split(s, a, /\t/); s = a[1]; for (i = 2; i <= n; i++) s = s b "t" a[i]
  print ENVIRON["OS_NOW"] "\t" ENVIRON["OS_WHO"] "\t" ENVIRON["OS_VERB"] "\t" s
}' | record
COUNT=$(printf '%s\n' "$PATHS" | grep -c .)
FIRST=$(printf '%s\n' "$PATHS" | head -n 10)
notify "仓库 ${NAME}：$WHO ${VERB}了 $COUNT 个文件$NL$FIRST"
exit 0
"##;
// i18n-ignore-end

/// The check script of `key` (a hook name, or `DIRS`).
pub fn check_text(platform: &str, key: &str) -> String {
    if platform == "windows" {
        return super::hook_scripts_ps::check_text(key);
    }
    let conf = format!("OPENSVN_KEY={key}\nCONF=\"$HERE/{}\"\n{SH_CONF}", conf_name(key));
    let mut out = format!("{SH_HEAD}{conf}");
    if is_post(key) {
        let body = match key {
            "post-commit" => SH_POST_COMMIT,
            "post-revprop-change" => SH_POST_REVPROP,
            _ => SH_POST_LOCK,
        };
        out.push_str(&format!("REPOS=\"$1\"\n{UTF8_LOCALE_SH}{SH_POST_LIB}{body}"));
        return out;
    }
    out.push_str(SH_TRY_INPUT);
    out.push_str(UTF8_LOCALE_SH);
    out.push_str(SH_AWK_LIB);
    if key == DIRS {
        out.push_str(SH_NEEDS_UTF8);
    }
    out.push_str(match key {
        "start-commit" => SH_START_COMMIT,
        DIRS => SH_DIRS,
        "pre-revprop-change" => SH_REVPROP,
        "pre-lock" => SH_PRE_LOCK,
        _ => SH_PRE_UNLOCK,
    });
    out
}

/// The hook svn runs: OpenSvn's check, then the repository's own script (`<hook>.local`).
/// Not for pre-commit and post-commit, which have chains of their own.
pub fn entry_text(platform: &str, hook: &str) -> String {
    if platform == "windows" {
        return super::hook_scripts_ps::entry_text(hook);
    }
    let script = script_name(platform, hook);
    let head = format!(
        "#!/bin/sh\n\
# {HOOK_MARKER}\n\
# Written by OpenSvn. Runs OpenSvn's {hook} first, then the repository's own {hook}\n\
# (kept as {hook}.local).\n\
HERE=\"${{0%/*}}\"\n\
LOCAL=\"$HERE/{hook}.local\"\n"
    );
    match hook {
        // They read standard input: keep it, so that both get all of it.
        "post-revprop-change" | "post-lock" | "post-unlock" => format!(
            "{head}if [ -x \"$LOCAL\" ]; then\n\
\x20 PATH=${{PATH:-/usr/bin:/bin}}\n\
\x20 KEEP=$(mktemp \"${{TMPDIR:-/tmp}}/opensvn-hook.XXXXXX\" 2>/dev/null)\n\
\x20 if [ -n \"$KEEP\" ]; then\n\
\x20   cat >\"$KEEP\"\n\
\x20   \"$HERE/{script}\" \"$@\" <\"$KEEP\" >/dev/null 2>&1\n\
\x20   \"$LOCAL\" \"$@\" <\"$KEEP\"\n\
\x20   STATUS=$?\n\
\x20   rm -f \"$KEEP\"\n\
\x20   exit $STATUS\n\
\x20 fi\n\
\x20 exec \"$LOCAL\" \"$@\"\n\
fi\n\
\"$HERE/{script}\" \"$@\" >/dev/null 2>&1\n\
exit 0\n"
        ),
        // Standard output of pre-lock is the lock token: only the repository's own script may write it.
        _ => format!(
            "{head}\"$HERE/{script}\" \"$@\" </dev/null >/dev/null || exit $?\n\
if [ -x \"$LOCAL\" ]; then\n\
\x20 exec \"$LOCAL\" \"$@\"\n\
fi\n\
exit 0\n"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_are_told_by_the_host() {
        for (url, format) in [
            ("https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=x", "wecom"),
            ("https://oapi.dingtalk.com/robot/send?access_token=x", "dingtalk"),
            ("https://open.feishu.cn/open-apis/bot/v2/hook/x", "feishu"),
            ("https://open.larksuite.com/open-apis/bot/v2/hook/x", "feishu"),
            ("https://HOOKS.slack.com/services/x", "slack"),
            ("https://user@oapi.dingtalk.com:443/robot", "dingtalk"),
            ("http://127.0.0.1:8080/qyapi.weixin.qq.com", "generic"),
            ("https://qyapi.weixin.qq.com.evil.example/x", "generic"),
        ] {
            assert_eq!(notify_format(url), format, "{url}");
        }
    }
}
