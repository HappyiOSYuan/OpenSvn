// OpenSvn original code. The "only administrators may merge" pre-commit hook: generated scripts
// (sh for macOS / Linux, .bat + PowerShell for Windows), chained in front of any pre-commit
// the repository already has, installed with a backup, self-tested, and removable.
//
// A commit is refused when its author is not on the administrator list and it
//  - changes `svn:mergeinfo` on a protected path or below it (compared with HEAD), or
//  - copies something into a protected path from outside that same path (another branch).
// Hooks run with an empty environment, so the scripts use absolute tool paths from the config.

use serde::{Deserialize, Serialize};

use super::env::{file_url, Env};
use super::hook_scripts;
use super::hook_rules::{RULES_PS1, RULES_SH, UTF8_LOCALE_SH};
use super::node::NodeResult;
use super::repos::require_repo;
use super::timeutil::{stamp_local, unix_now};
use crate::svn::conflict::sha256_hex;
use crate::svn::error::{CommandError, ErrorKind};

pub const GUARD_SH: &str = "opensvn-merge-guard.sh";
pub const GUARD_PS1: &str = "opensvn-merge-guard.ps1";
pub const CONF_NAME: &str = "opensvn-merge-guard.conf";
pub const CHAIN_MARKER: &str = "OPENSVN-MERGE-GUARD-CHAIN";
pub const SELFTEST_MARKER: &str = "OPENSVN-SELFTEST";
pub const RESULT_PREFIX: &str = "OPENSVN-SELFTEST-RESULT:";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HookConfig {
    /// Accounts (passwd names) allowed to merge; `[A-Za-z0-9._@-]` only.
    pub admins: Vec<String>,
    /// Protected paths inside the repository, e.g. `/trunk`.
    pub protected: Vec<String>,
    /// What the refused user sees, as it is.
    #[serde(default = "default_message")]
    pub message: String,
}

/// What a new form starts with; once saved it is the user's own text.
fn default_message() -> String {
    tr!("只有管理员可以把分支合并到受保护的目录。请联系管理员合并。")
}

pub(super) fn bad(message: impl Into<String>) -> CommandError {
    CommandError::with_kind(ErrorKind::InvalidName, message)
}

/// Check and normalize a config (paths cleaned, no duplicates).
pub fn validate(cfg: &HookConfig) -> Result<HookConfig, CommandError> {
    let mut admins: Vec<String> = Vec::new();
    for a in &cfg.admins {
        let a = a.trim();
        if a.is_empty() || a.len() > 64 || !a.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '@' | '-')) {
            return Err(bad(tr!("管理员名单里只能写字母、数字和 . _ @ -")));
        }
        if !admins.iter().any(|x| x == a) {
            admins.push(a.to_string());
        }
    }
    if admins.is_empty() {
        return Err(bad(tr!("管理员名单不能为空")));
    }
    let mut protected: Vec<String> = Vec::new();
    for p in &cfg.protected {
        let path = super::authz::protect_path(p)?;
        if path.len() > 300 || path.chars().any(char::is_control) {
            return Err(bad(tr!("受保护的路径无效：{p}", p)));
        }
        if !protected.contains(&path) {
            protected.push(path);
        }
    }
    if protected.is_empty() {
        return Err(bad(tr!("至少要有一个受保护的目录")));
    }
    let message = cfg.message.trim().to_string();
    if message.is_empty() || message.chars().count() > 500 || message.contains('\0') {
        return Err(bad(tr!("拒绝说明不能为空，最多 500 个字")));
    }
    Ok(HookConfig { admins, protected, message })
}

pub(super) fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The shell-sourceable config (values single-quoted, so nothing in them is ever executed).
pub fn unix_conf(cfg: &HookConfig, svnlook: &str) -> String {
    format!(
        "# OpenSvn merge guard config. Written by OpenSvn; change it in OpenSvn.\n\
SVNLOOK={}\n\
ADMINS={}\n\
PROTECTED={}\n\
MESSAGE={}\n",
        sh_quote(svnlook),
        sh_quote(&cfg.admins.join(" ")),
        sh_quote(&cfg.protected.join("\n")),
        sh_quote(&cfg.message),
    )
}

/// Read back what `unix_conf` wrote.
pub fn parse_unix_conf(text: &str) -> Option<(HookConfig, String)> {
    fn value(text: &str, key: &str) -> Option<String> {
        let start = text.find(&format!("\n{key}='"))? + key.len() + 3;
        let mut out = String::new();
        let mut rest = &text[start..];
        loop {
            let end = rest.find('\'')?;
            out.push_str(&rest[..end]);
            rest = &rest[end + 1..];
            if let Some(after) = rest.strip_prefix("\\''") {
                out.push('\'');
                rest = after;
            } else {
                return Some(out);
            }
        }
    }
    let text = format!("\n{text}");
    let cfg = HookConfig {
        admins: value(&text, "ADMINS")?.split_whitespace().map(str::to_string).collect(),
        protected: value(&text, "PROTECTED")?.lines().map(str::to_string).collect(),
        message: value(&text, "MESSAGE")?,
    };
    Some((cfg, value(&text, "SVNLOOK")?))
}

pub fn windows_conf(cfg: &HookConfig, svnlook: &str) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "svnlook": svnlook,
        "admins": cfg.admins,
        "protected": cfg.protected,
        "message": cfg.message,
    }))
    .unwrap_or_default()
}

pub fn parse_windows_conf(text: &str) -> Option<(HookConfig, String)> {
    let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let strings = |key: &str| -> Option<Vec<String>> {
        v.get(key)?.as_array()?.iter().map(|x| x.as_str().map(str::to_string)).collect()
    };
    Some((
        HookConfig {
            admins: strings("admins")?,
            protected: strings("protected")?,
            message: v.get("message")?.as_str()?.to_string(),
        },
        v.get("svnlook")?.as_str()?.to_string(),
    ))
}

// i18n-ignore-start: script written to the server, the same in both languages
const GUARD_SH_TEXT: &str = r##"#!/bin/sh
# OPENSVN-MERGE-GUARD
# Written by OpenSvn. Do not edit; change the settings in OpenSvn and install again.
# pre-commit check: only administrators may merge into protected paths.
PATH=/usr/bin:/bin:/usr/local/bin:/opt/homebrew/bin
export PATH
REPOS="$1"
TXN="$2"
HERE="${0%/*}"
CONF="$HERE/opensvn-merge-guard.conf"
if [ ! -r "$CONF" ]; then
  echo "OpenSvn 合并检查的配置文件读不到：$CONF。为安全起见，现在所有提交都会被拒绝，请联系服务器管理员。" >&2
  exit 1
fi
. "$CONF" || exit 1

LOG=$("$SVNLOOK" log -t "$TXN" "$REPOS" 2>/dev/null)
AUTHOR=$("$SVNLOOK" author -t "$TXN" "$REPOS" 2>/dev/null)

is_admin() {
  for a in $ADMINS; do
    if [ "$a" = "$AUTHOR" ]; then
      return 0
    fi
  done
  return 1
}

# under PATH ROOT: PATH is ROOT or inside it.
under() {
  case "$1" in
    "$2"|"$2"/*) return 0 ;;
  esac
  return 1
}

# protected_root PATH: sets ROOT to the protected path that holds PATH.
protected_root() {
  ROOT=""
  while IFS= read -r T; do
    if [ -n "$T" ] && under "$1" "$T"; then
      ROOT="$T"
      return 0
    fi
  done <<OPENSVN_PROTECTED
$PROTECTED
OPENSVN_PROTECTED
  return 1
}

CHANGED=$("$SVNLOOK" changed -t "$TXN" --copy-info "$REPOS" 2>/dev/null)
if [ $? -ne 0 ]; then
  echo "OpenSvn 合并检查读不到这次提交的内容（svnlook 运行失败）。为安全起见，这次提交被拒绝。" >&2
  exit 1
fi

HIT=""
COPY_ROOT=""
while IFS= read -r LINE; do
  case "$LINE" in
    "    (from "*)
      if [ -n "$COPY_ROOT" ]; then
        SRC="${LINE#    (from }"
        SRC="${SRC%)}"
        SRC="/${SRC%:r*}"
        if ! under "$SRC" "$COPY_ROOT"; then
          HIT="copy"
        fi
      fi
      COPY_ROOT=""
      continue
      ;;
  esac
  COPY_ROOT=""
  [ -z "$LINE" ] && continue
  REST="${LINE#?}"
  C1="${LINE%"$REST"}"
  R2="${REST#?}"
  C2="${REST%"$R2"}"
  R3="${R2#?}"
  C3="${R2%"$R3"}"
  ENTRY="${R3#?}"
  ENTRY="${ENTRY%/}"
  [ "$C1" = "D" ] && continue
  P="/$ENTRY"
  if protected_root "$P"; then
    if [ "$C3" = "+" ]; then
      COPY_ROOT="$ROOT"
    fi
    if [ "$C2" = "U" ]; then
      NEW=$("$SVNLOOK" propget -t "$TXN" "$REPOS" svn:mergeinfo "$ENTRY" 2>/dev/null)
      OLD=$("$SVNLOOK" propget "$REPOS" svn:mergeinfo "$ENTRY" 2>/dev/null)
      if [ "$NEW" != "$OLD" ]; then
        HIT="mergeinfo"
      fi
    fi
  fi
done <<OPENSVN_CHANGED
$CHANGED
OPENSVN_CHANGED

VERDICT="allow"
if [ -n "$HIT" ] && ! is_admin; then
  VERDICT="reject"
fi

case "$LOG" in
  *OPENSVN-SELFTEST*)
    echo "OPENSVN-SELFTEST-RESULT: $VERDICT" >&2
    exit 1
    ;;
esac

if [ "$VERDICT" = "reject" ]; then
  printf '%s\n' "$MESSAGE" >&2
  exit 1
fi
exit 0
"##;
// i18n-ignore-end

const CHAIN_SH_TEXT: &str = r##"#!/bin/sh
# OPENSVN-MERGE-GUARD-CHAIN
# Written by OpenSvn. Runs the merge check first, then the repository's own pre-commit
# (kept as pre-commit.local). Either one refusing refuses the commit.
HERE="${0%/*}"
"$HERE/opensvn-merge-guard.sh" "$@" || exit $?
if [ -x "$HERE/pre-commit.local" ]; then
  "$HERE/pre-commit.local" "$@" || exit $?
fi
exit 0
"##;

/// sha256 of the guard scripts earlier releases installed (1.8.0 to 2.7.3): such a file was not
/// edited by hand, installing again brings it up to date.
const OLD_GUARDS: [&str; 2] = [
    "476605851745bb579309116c51c3d8ae1339eb6151c165881bf5d2bd74cda18b", // sh
    "ab7be00081c9bf7ee0e7ea982b381000e321462a81e8de1f1fca224287c765b2", // ps1
];

/// Without a UTF-8 locale svnlook writes a Chinese path as `{U+9879}...`, which matches no
/// protected path. Added after the line that reads the config.
const GUARD_SH_LOCALE_HEAD: &str = "# Hooks start without a locale; svnlook needs a UTF-8 one for paths beyond ASCII.\n";
// i18n-ignore-start: script written to the server, the same in both languages
const GUARD_SH_LOCALE_CHECK: &str = r##"case "${LC_ALL:-}" in
  *[Uu][Tt][Ff]*) ;;
  *)
    if [ "$(printf '%s' "$PROTECTED" | LC_ALL=C tr -d '\000-\177' | wc -c)" -gt 0 ]; then
      echo "OpenSvn 合并检查无法运行：这台服务器没有 UTF-8 语言环境，读不出受保护目录里的中文路径。为安全起见，现在所有提交都会被拒绝，请联系服务器管理员。" >&2
      exit 1
    fi
    ;;
esac
"##;
// i18n-ignore-end

// i18n-ignore-start: script written to the server, the same in both languages
const GUARD_PS1_PATH_CHECK: &str = r##"
# A code page that cannot carry a path leaves {U+....}, ?\nnn or U+FFFD: refuse rather than miss it.
if ((($protected -join '') -match '[^\x00-\x7F]') -and ($changed.Text -match '\{U\+[0-9A-Fa-f]{4,}\}|\?\\\d{3}|\uFFFD')) {
  Write-Err 'OpenSvn 合并检查读不出这次提交里的中文路径。为安全起见，这次提交被拒绝，请联系服务器管理员。'
  exit 1
}
"##;
// i18n-ignore-end

/// `text` with `added` right after `anchor`.
fn inserted(text: &str, anchor: &str, added: &str) -> String {
    text.replacen(anchor, &format!("{anchor}{added}"), 1)
}

/// The merge check script this version installs.
pub fn guard_text(platform: &str) -> String {
    if platform == "windows" {
        // i18n-ignore: matches a line of the script above
        let anchor = "svnlook 运行失败）。为安全起见，这次提交被拒绝。'\n  exit 1\n}\n";
        format!("\u{feff}{}", inserted(GUARD_PS1_TEXT, anchor, GUARD_PS1_PATH_CHECK))
    } else {
        let added = format!("{GUARD_SH_LOCALE_HEAD}{UTF8_LOCALE_SH}{GUARD_SH_LOCALE_CHECK}");
        inserted(GUARD_SH_TEXT, ". \"$CONF\" || exit 1\n", &added)
    }
}

/// The pre-commit that runs the installed checks (merge check, then commit rules), then the
/// repository's own `pre-commit.local`. With the merge check alone it is the text earlier
/// versions installed.
pub fn chain_text(platform: &str, guard: bool, rules: bool, dirs: bool) -> String {
    if platform == "windows" {
        return windows_chain_text(guard, rules, dirs);
    }
    if guard && !rules && !dirs {
        return CHAIN_SH_TEXT.to_string();
    }
    let mut text = String::from(
        "#!/bin/sh\n\
# OPENSVN-MERGE-GUARD-CHAIN\n\
# Written by OpenSvn. Runs OpenSvn's checks in order, then the repository's own pre-commit\n\
# (kept as pre-commit.local). Any one refusing refuses the commit.\n\
HERE=\"${0%/*}\"\n",
    );
    let dir_rules = hook_scripts::script_name(platform, hook_scripts::DIRS);
    for (on, script) in [(guard, GUARD_SH), (rules, RULES_SH), (dirs, dir_rules.as_str())] {
        if on {
            text.push_str(&format!("\"$HERE/{script}\" \"$@\" || exit $?\n"));
        }
    }
    text.push_str("if [ -x \"$HERE/pre-commit.local\" ]; then\n  \"$HERE/pre-commit.local\" \"$@\" || exit $?\nfi\nexit 0\n");
    text
}

fn windows_chain_text(guard: bool, rules: bool, dirs: bool) -> String {
    if guard && !rules && !dirs {
        return CHAIN_BAT_TEXT.to_string();
    }
    let mut run = String::new();
    let dir_rules = hook_scripts::script_name("windows", hook_scripts::DIRS);
    for (on, script) in [(guard, GUARD_PS1), (rules, RULES_PS1), (dirs, dir_rules.as_str())] {
        if on {
            run.push_str(&format!(
                "powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"%~dp0{script}\" %1 %2\r\n\
if errorlevel 1 exit /b 1\r\n"
            ));
        }
    }
    let local_from = CHAIN_BAT_TEXT.find("if exist").unwrap_or(CHAIN_BAT_TEXT.len());
    format!(
        "@echo off\r\n\
rem OPENSVN-MERGE-GUARD-CHAIN\r\n\
rem Written by OpenSvn. Runs OpenSvn's checks in order, then the repository's own pre-commit\r\n\
rem (kept as pre-commit.local.*). Any one refusing refuses the commit.\r\n\
{run}{}",
        &CHAIN_BAT_TEXT[local_from..]
    )
}

// i18n-ignore-start: script written to the server, the same in both languages
const GUARD_PS1_TEXT: &str = r##"# OPENSVN-MERGE-GUARD
# Written by OpenSvn. Do not edit; change the settings in OpenSvn and install again.
param([string]$Repos, [string]$Txn)
$ErrorActionPreference = 'Continue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

function Write-Err([string]$Text) {
  $stream = [Console]::OpenStandardError()
  $bytes = (New-Object System.Text.UTF8Encoding($false)).GetBytes($Text + "`n")
  $stream.Write($bytes, 0, $bytes.Length)
  $stream.Flush()
}

$confPath = Join-Path $PSScriptRoot 'opensvn-merge-guard.conf'
try {
  $conf = Get-Content -Raw -Encoding UTF8 -LiteralPath $confPath | ConvertFrom-Json
} catch {
  Write-Err "OpenSvn 合并检查的配置文件读不到：$confPath。为安全起见，现在所有提交都会被拒绝，请联系服务器管理员。"
  exit 1
}
$svnlook = $conf.svnlook
$admins = @($conf.admins)
$protected = @($conf.protected)

function Look([string[]]$Arguments) {
  $out = & $svnlook @Arguments 2>$null
  [pscustomobject]@{ Code = $LASTEXITCODE; Text = (($out | ForEach-Object { "$_" }) -join "`n") }
}
function IsUnder([string]$Path, [string]$Root) { return ($Path -eq $Root) -or $Path.StartsWith($Root + '/') }
function ProtectedRoot([string]$Path) {
  foreach ($t in $protected) { if (IsUnder $Path $t) { return $t } }
  return $null
}

$log = (Look @('log', '-t', $Txn, $Repos)).Text
$author = (Look @('author', '-t', $Txn, $Repos)).Text.Trim()
$changed = Look @('changed', '-t', $Txn, '--copy-info', $Repos)
if ($changed.Code -ne 0) {
  Write-Err 'OpenSvn 合并检查读不到这次提交的内容（svnlook 运行失败）。为安全起见，这次提交被拒绝。'
  exit 1
}

$hit = $false
$copyRoot = $null
foreach ($raw in ($changed.Text -split "`n")) {
  $line = $raw.TrimEnd("`r")
  if ($line.StartsWith('    (from ')) {
    if ($copyRoot) {
      $src = $line.Substring(10).TrimEnd(')') -replace ':r\d+$', ''
      if (-not (IsUnder ('/' + $src) $copyRoot)) { $hit = $true }
    }
    $copyRoot = $null
    continue
  }
  $copyRoot = $null
  if ($line.Length -lt 5) { continue }
  $c1 = $line[0]; $c2 = $line[1]; $c3 = $line[2]
  if ($c1 -eq 'D') { continue }
  $entry = $line.Substring(4).TrimEnd('/')
  $path = '/' + $entry
  $root = ProtectedRoot $path
  if (-not $root) { continue }
  if ($c3 -eq '+') { $copyRoot = $root }
  if ($c2 -eq 'U') {
    $new = (Look @('propget', '-t', $Txn, $Repos, 'svn:mergeinfo', $entry)).Text
    $old = (Look @('propget', $Repos, 'svn:mergeinfo', $entry)).Text
    if ($new -ne $old) { $hit = $true }
  }
}

$verdict = 'allow'
if ($hit -and -not ($admins -ccontains $author)) { $verdict = 'reject' }

if ($log -like '*OPENSVN-SELFTEST*') {
  Write-Err "OPENSVN-SELFTEST-RESULT: $verdict"
  exit 1
}
if ($verdict -eq 'reject') {
  Write-Err $conf.message
  exit 1
}
exit 0
"##;
// i18n-ignore-end

const CHAIN_BAT_TEXT: &str = "@echo off\r\n\
rem OPENSVN-MERGE-GUARD-CHAIN\r\n\
rem Written by OpenSvn. Runs the merge check first, then the repository's own pre-commit\r\n\
rem (kept as pre-commit.local.*). Either one refusing refuses the commit.\r\n\
powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"%~dp0opensvn-merge-guard.ps1\" %1 %2\r\n\
if errorlevel 1 exit /b 1\r\n\
if exist \"%~dp0pre-commit.local.bat\" (\r\n\
  call \"%~dp0pre-commit.local.bat\" %*\r\n\
  if errorlevel 1 exit /b 1\r\n\
)\r\n\
if exist \"%~dp0pre-commit.local.cmd\" (\r\n\
  call \"%~dp0pre-commit.local.cmd\" %*\r\n\
  if errorlevel 1 exit /b 1\r\n\
)\r\n\
if exist \"%~dp0pre-commit.local.exe\" (\r\n\
  \"%~dp0pre-commit.local.exe\" %*\r\n\
  if errorlevel 1 exit /b 1\r\n\
)\r\n\
exit /b 0\r\n";

#[derive(Debug, Clone, Serialize)]
pub struct HookFile {
    pub name: String,
    pub content: String,
    /// What the file is for: `guard`, `config` or `chain`.
    pub role: String,
}

/// The files OpenSvn writes into `hooks/` for `platform` (`unix` or `windows`).
pub fn generate(platform: &str, cfg: &HookConfig, svnlook: &str) -> Vec<HookFile> {
    let file = |name: &str, role: &str, content: String| HookFile { name: name.into(), content, role: role.into() };
    if platform == "windows" {
        vec![
            file(GUARD_PS1, "guard", guard_text(platform)),
            file(CONF_NAME, "config", windows_conf(cfg, svnlook)),
            file("pre-commit.bat", "chain", chain_text(platform, true, false, false)),
        ]
    } else {
        vec![
            file(GUARD_SH, "guard", guard_text(platform)),
            file(CONF_NAME, "config", unix_conf(cfg, svnlook)),
            file("pre-commit", "chain", chain_text(platform, true, false, false)),
        ]
    }
}

pub(super) const BACKUPS_KEPT: usize = 20;

pub(super) fn chain_name(platform: &str) -> &'static str {
    if platform == "windows" {
        "pre-commit.bat"
    } else {
        "pre-commit"
    }
}

/// Where the OpenSvn pre-commit goes when `hook_disable` switches it off.
pub(super) fn disabled_name(chain: &str) -> String {
    format!("{chain}.disabled")
}

pub(super) fn extensions(platform: &str) -> &'static [&'static str] {
    if platform == "windows" {
        &[".bat", ".cmd", ".exe"]
    } else {
        &[""]
    }
}

pub(super) fn file_text(env: &Env, path: &std::path::Path) -> Option<String> {
    env.node.read(path).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn contains(env: &Env, path: &std::path::Path, needle: &str) -> bool {
    file_text(env, path).map(|t| t.contains(needle)).unwrap_or(false)
}

/// The non-OpenSvn hook `stem` (file name, extension including the dot).
pub(super) fn existing_hook(env: &Env, hooks: &std::path::Path, stem: &str, marker: &str) -> Option<(String, String)> {
    for ext in extensions(env.node.platform()) {
        let name = format!("{stem}{ext}");
        let path = hooks.join(&name);
        if env.node.exists(&path) && !contains(env, &path, marker) {
            return Some((name, ext.to_string()));
        }
    }
    None
}

/// Whether `name` is the SVN sample `<stem>.tmpl` as it came (line endings aside). Such a file
/// calls programs that are not there, so it is never kept running behind OpenSvn's hook.
pub(super) fn is_pristine_sample(env: &Env, hooks: &std::path::Path, stem: &str, name: &str) -> bool {
    let text = |n: &str| file_text(env, &hooks.join(n)).map(|t| t.replace("\r\n", "\n"));
    text(&format!("{stem}.tmpl")).is_some_and(|t| text(name) == Some(t))
}

/// Refuse early when chaining would overwrite a `<stem>.local` somebody else made.
pub(super) fn check_can_chain(env: &Env, hooks: &std::path::Path, stem: &str, marker: &str) -> NodeResult<()> {
    if let Some((name, ext)) = existing_hook(env, hooks, stem, marker) {
        if is_pristine_sample(env, hooks, stem, &name) {
            return Ok(());
        }
        if env.node.exists(&hooks.join(format!("{stem}.local{ext}"))) {
            return Err(CommandError::other(tr!("hooks 目录里已经有 {stem}.local{ext}，OpenSvn 不会覆盖它。请先处理这个文件再安装。", stem, ext)));
        }
    }
    Ok(())
}

/// Back up the repository's own hook and move it to `<stem>.local`. An unchanged SVN sample is
/// only backed up: kept running, it would refuse every commit.
pub(super) fn move_aside(env: &Env, hooks: &std::path::Path, stem: &str, marker: &str) -> NodeResult<()> {
    check_can_chain(env, hooks, stem, marker)?;
    if let Some((name, ext)) = existing_hook(env, hooks, stem, marker) {
        // A copy first, then the original moves aside; the chain takes its place.
        backup_file(env, hooks, &name)?;
        if is_pristine_sample(env, hooks, stem, &name) {
            env.node.remove_file(&hooks.join(&name))?;
        } else {
            env.node.rename(&hooks.join(&name), &hooks.join(format!("{stem}.local{ext}")))?;
        }
    }
    Ok(())
}

/// Sort key of a backup: the time stamp, then the number added within one second.
pub(super) fn backup_key(suffix: &str) -> (String, u32) {
    let stamp: String = suffix.chars().take(15).collect();
    let seq = suffix.get(16..).and_then(|s| s.parse().ok()).unwrap_or(1);
    (stamp, seq)
}

/// Copy `name` to `name.bak-<time>`; keeps the newest `BACKUPS_KEPT` of that file.
pub(super) fn backup_file(env: &Env, hooks: &std::path::Path, name: &str) -> NodeResult<String> {
    let prefix = format!("{name}.bak-");
    let mut old: Vec<String> = env
        .node
        .list_dir(hooks)?
        .into_iter()
        .filter(|e| !e.is_dir && e.name.starts_with(&prefix))
        .map(|e| e.name)
        .collect();
    let stamp = stamp_local(unix_now());
    let seq = old
        .iter()
        .map(|n| backup_key(&n[prefix.len()..]))
        .filter(|(s, _)| *s == stamp)
        .map(|(_, n)| n + 1)
        .max();
    let backup = match seq {
        Some(n) => format!("{prefix}{stamp}-{n}"),
        None => format!("{prefix}{stamp}"),
    };
    env.node.copy_file(&hooks.join(name), &hooks.join(&backup))?;
    old.push(backup.clone());
    old.sort_by_key(|n| backup_key(&n[prefix.len()..]));
    let extra = old.len().saturating_sub(BACKUPS_KEPT);
    for n in old.into_iter().take(extra) {
        env.node.remove_file(&hooks.join(n))?;
    }
    Ok(backup)
}

/// OpenSvn's pre-commit, switched on or off.
fn chain_paths(env: &Env, hooks: &std::path::Path) -> Vec<std::path::PathBuf> {
    let name = chain_name(env.node.platform());
    [name.to_string(), disabled_name(name)]
        .iter()
        .map(|n| hooks.join(n))
        .filter(|p| contains(env, p, CHAIN_MARKER))
        .collect()
}

/// Which checks the pre-commit chain (switched on or off) runs.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Chained {
    pub guard: bool,
    pub rules: bool,
    /// The directory rules of the hook forms.
    pub dirs: bool,
}

fn chained_in(env: &Env, path: &std::path::Path) -> Chained {
    let text = file_text(env, path).filter(|t| t.contains(CHAIN_MARKER)).unwrap_or_default();
    let guard = if env.node.platform() == "windows" { GUARD_PS1 } else { GUARD_SH };
    let rules = if env.node.platform() == "windows" { RULES_PS1 } else { RULES_SH };
    let dirs = hook_scripts::script_name(env.node.platform(), hook_scripts::DIRS);
    Chained { guard: text.contains(guard), rules: text.contains(rules), dirs: text.contains(&dirs) }
}

/// The checks of the active pre-commit.
pub(super) fn active_chain(env: &Env, hooks: &std::path::Path) -> Chained {
    chained_in(env, &hooks.join(chain_name(env.node.platform())))
}

/// The checks of the pre-commit that is switched off.
pub(super) fn disabled_chain(env: &Env, hooks: &std::path::Path) -> Chained {
    let name = disabled_name(chain_name(env.node.platform()));
    chained_in(env, &hooks.join(name))
}

pub(super) fn all_chained(env: &Env, hooks: &std::path::Path) -> Chained {
    let (a, d) = (active_chain(env, hooks), disabled_chain(env, hooks));
    Chained { guard: a.guard || d.guard, rules: a.rules || d.rules, dirs: a.dirs || d.dirs }
}

/// Chain files (active or switched off) that differ from what OpenSvn writes: edited by hand.
pub(super) fn modified_chains(env: &Env, hooks: &std::path::Path) -> Vec<String> {
    chain_paths(env, hooks)
        .into_iter()
        .filter(|p| {
            let c = chained_in(env, p);
            file_text(env, p) != Some(chain_text(env.node.platform(), c.guard, c.rules, c.dirs))
        })
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect()
}

/// Put the chain for `want` in place as the active pre-commit (installing switches it on).
pub(super) fn install_chain(env: &Env, hooks: &std::path::Path, want: Chained) -> NodeResult<()> {
    let platform = env.node.platform();
    let name = chain_name(platform);
    let text = chain_text(platform, want.guard, want.rules, want.dirs);
    for n in modified_chains(env, hooks) {
        backup_file(env, hooks, &n)?;
    }
    move_aside(env, hooks, "pre-commit", CHAIN_MARKER)?;
    let path = hooks.join(name);
    env.node.write_atomic(&path, text.as_bytes())?;
    env.node.set_executable(&path)?;
    let off = hooks.join(disabled_name(name));
    if contains(env, &off, CHAIN_MARKER) {
        env.node.remove_file(&off)?;
    }
    Ok(())
}

/// After removing a check: rewrite the chain for what is left, or, with nothing left, put the
/// repository's own pre-commit back (switched off if the chain was switched off).
pub(super) fn shrink_chain(env: &Env, hooks: &std::path::Path, left: Chained) -> NodeResult<()> {
    let platform = env.node.platform();
    let name = chain_name(platform);
    for n in modified_chains(env, hooks) {
        backup_file(env, hooks, &n)?;
    }
    for path in chain_paths(env, hooks) {
        if left.guard || left.rules || left.dirs {
            env.node.write_atomic(&path, chain_text(platform, left.guard, left.rules, left.dirs).as_bytes())?;
            env.node.set_executable(&path)?;
            continue;
        }
        env.node.remove_file(&path)?;
        let active = path == hooks.join(name);
        for ext in extensions(platform) {
            let local = hooks.join(format!("pre-commit.local{ext}"));
            let own = format!("pre-commit{ext}");
            let target = hooks.join(if active { own } else { disabled_name(&own) });
            if env.node.exists(&local) && !env.node.exists(&target) {
                env.node.rename(&local, &target)?;
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct HookStatus {
    pub platform: String,
    pub installed: bool,
    pub config: Option<HookConfig>,
    pub svnlook: Option<String>,
    /// The repository's own pre-commit that runs after the merge check (`pre-commit.local`).
    pub chained_original: Option<String>,
    /// A pre-commit exists that OpenSvn has not chained yet (installing will chain it).
    pub existing_pre_commit: Option<String>,
    /// That pre-commit is the unchanged SVN sample: it is only backed up, not kept running.
    pub existing_sample: bool,
    /// The merge check's files that are there.
    pub files: Vec<String>,
    pub backups: Vec<String>,
    /// The merge check's pre-commit is switched off (`hook_disable`).
    pub disabled: bool,
    /// The merge check script is an earlier release's, untouched: `hook_install` with `config`
    /// brings it up to date.
    pub outdated: bool,
    /// The merge check script was edited by hand.
    pub modified: bool,
    /// Outdated, and a protected path has characters beyond ASCII: merges into it are not stopped.
    pub non_ascii_unprotected: bool,
    /// Files whose permissions the account running svnserve may not be able to use
    /// (the config is not readable by others, a script is not executable); `fix_permissions` repairs them.
    pub permission_issues: Vec<String>,
}

/// The merge check script differs from this release's and from the earlier ones: edited.
pub(super) fn guard_modified(env: &Env, hooks: &std::path::Path) -> bool {
    let platform = env.node.platform();
    let guard = if platform == "windows" { GUARD_PS1 } else { GUARD_SH };
    env.node
        .read(&hooks.join(guard))
        .is_ok_and(|b| !OLD_GUARDS.contains(&sha256_hex(&b).as_str()) && b != guard_text(platform).as_bytes())
}

/// The mode each file needs: scripts 755, the config 644 (it holds no passwords).
fn wanted_modes(platform: &str) -> Vec<(&'static str, u32)> {
    if platform == "windows" {
        return vec![];
    }
    vec![(GUARD_SH, 0o755), ("pre-commit", 0o755), (CONF_NAME, 0o644)]
}

fn mode_problem(name: &str, mode: u32) -> bool {
    if name == CONF_NAME {
        mode & 0o004 == 0
    } else {
        mode & 0o105 != 0o105
    }
}

fn permission_issues(env: &Env, hooks: &std::path::Path, installed: bool) -> Vec<String> {
    if !installed {
        return vec![];
    }
    wanted_modes(env.node.platform())
        .into_iter()
        .filter(|(name, _)| env.node.exists(&hooks.join(name)))
        .filter(|(name, _)| env.node.file_mode(&hooks.join(name)).map(|m| mode_problem(name, m)).unwrap_or(false))
        .map(|(name, _)| name.to_string())
        .collect()
}

/// Repair the permissions `HookStatus::permission_issues` names: scripts 755, config 644.
/// Returns the files that were changed.
pub fn fix_permissions(env: &Env, repo: &str) -> NodeResult<Vec<String>> {
    let hooks = require_repo(env, repo)?.join("hooks");
    let st = status(env, repo)?;
    let mut fixed = Vec::new();
    for (name, mode) in wanted_modes(env.node.platform()) {
        if st.permission_issues.iter().any(|n| n == name) {
            env.node.set_mode(&hooks.join(name), mode)?;
            fixed.push(name.to_string());
        }
    }
    Ok(fixed)
}

pub fn status(env: &Env, repo: &str) -> NodeResult<HookStatus> {
    let repo_path = require_repo(env, repo)?;
    let hooks = repo_path.join("hooks");
    let platform = env.node.platform();
    let installed = active_chain(env, &hooks).guard;
    let chained = contains(env, &hooks.join(chain_name(platform)), CHAIN_MARKER);
    let conf_text = env.read_text(&hooks.join(CONF_NAME)).ok();
    let parsed = conf_text.and_then(|t| if platform == "windows" { parse_windows_conf(&t) } else { parse_unix_conf(&t) });
    let entries = env.node.list_dir(&hooks).unwrap_or_default();
    let names: Vec<String> = entries.iter().map(|e| e.name.clone()).collect();
    let guard = if platform == "windows" { GUARD_PS1 } else { GUARD_SH };
    let files = [guard, CONF_NAME, chain_name(platform)]
        .iter()
        .filter(|n| names.iter().any(|x| x == *n) && (**n != chain_name(platform) || installed))
        .map(|n| n.to_string())
        .collect();
    let chained_original = chained_local(env, &names, "pre-commit");
    let existing = if chained { None } else { existing_hook(env, &hooks, "pre-commit", CHAIN_MARKER).map(|(n, _)| n) };
    let existing_sample = existing.as_deref().is_some_and(|n| is_pristine_sample(env, &hooks, "pre-commit", n));
    let backups = names.iter().filter(|n| n.contains(".bak-") && n.starts_with("pre-commit")).cloned().collect();
    let fully_installed = installed && parsed.is_some() && names.iter().any(|n| n == guard);
    let disabled = disabled_chain(env, &hooks).guard;
    let script = env.node.read(&hooks.join(guard)).ok();
    let outdated = script.as_deref().map(|b| OLD_GUARDS.contains(&sha256_hex(b).as_str())).unwrap_or(false);
    let modified = !outdated && script.map(|b| b != guard_text(platform).as_bytes()).unwrap_or(false);
    let non_ascii_unprotected = outdated && parsed.as_ref().is_some_and(|(c, _)| c.protected.iter().any(|p| !p.is_ascii()));
    Ok(HookStatus {
        platform: platform.into(),
        permission_issues: permission_issues(env, &hooks, fully_installed),
        installed: fully_installed,
        svnlook: parsed.as_ref().map(|(_, s)| s.clone()),
        config: parsed.map(|(c, _)| c),
        chained_original,
        existing_pre_commit: existing,
        existing_sample,
        files,
        backups,
        disabled,
        outdated,
        modified,
        non_ascii_unprotected,
    })
}

/// The repository's own `<stem>.local` that OpenSvn's hook calls (not a backup of it).
pub(super) fn chained_local(env: &Env, names: &[String], stem: &str) -> Option<String> {
    extensions(env.node.platform())
        .iter()
        .map(|ext| format!("{stem}.local{ext}"))
        .find(|n| names.contains(n))
}

#[derive(Debug, Clone, Serialize)]
pub struct HookPreview {
    pub platform: String,
    pub files: Vec<HookFile>,
    /// A pre-commit exists and will be kept as `pre-commit.local`, called after the merge check.
    pub existing_pre_commit: Option<String>,
    pub existing_sample: bool,
    pub config: HookConfig,
}

pub fn preview(env: &Env, repo: &str, cfg: &HookConfig) -> NodeResult<HookPreview> {
    let cfg = validate(cfg)?;
    let svnlook = super::tools::require(env.node.as_ref(), "svnlook")?;
    let st = status(env, repo)?;
    let hooks = require_repo(env, repo)?.join("hooks");
    let c = all_chained(env, &hooks);
    let mut files = generate(env.node.platform(), &cfg, &svnlook.path);
    for f in files.iter_mut().filter(|f| f.role == "chain") {
        f.content = chain_text(env.node.platform(), true, c.rules, c.dirs);
    }
    Ok(HookPreview {
        platform: env.node.platform().into(),
        files,
        existing_pre_commit: st.existing_pre_commit,
        existing_sample: st.existing_sample,
        config: cfg,
    })
}

pub fn install(env: &Env, repo: &str, cfg: &HookConfig) -> NodeResult<HookStatus> {
    let cfg = validate(cfg)?;
    let repo_path = require_repo(env, repo)?;
    let svnlook = super::tools::require(env.node.as_ref(), "svnlook")?;
    let hooks = repo_path.join("hooks");
    env.node.mkdir_all(&hooks)?;
    let platform = env.node.platform();
    check_can_chain(env, &hooks, "pre-commit", CHAIN_MARKER)?;
    for f in generate(platform, &cfg, &svnlook.path).into_iter().filter(|f| f.role != "chain") {
        let path = hooks.join(&f.name);
        // A script edited by hand is kept as a backup.
        if f.role == "guard" && file_text(env, &path).map(|t| t != f.content).unwrap_or(false) {
            backup_file(env, &hooks, &f.name)?;
        }
        env.node.write_atomic(&path, f.content.as_bytes())?;
        if f.role != "config" {
            env.node.set_executable(&path)?;
        }
    }
    let c = all_chained(env, &hooks);
    install_chain(env, &hooks, Chained { guard: true, ..c })?;
    // The config must be readable by whoever runs svnserve.
    status(env, repo)
}

pub fn uninstall(env: &Env, repo: &str) -> NodeResult<HookStatus> {
    let repo_path = require_repo(env, repo)?;
    let hooks = repo_path.join("hooks");
    let c = all_chained(env, &hooks);
    shrink_chain(env, &hooks, Chained { guard: false, ..c })?;
    for name in [GUARD_SH, GUARD_PS1, CONF_NAME] {
        let p = hooks.join(name);
        if env.node.exists(&p) {
            env.node.remove_file(&p)?;
        }
    }
    status(env, repo)
}

// ------------------------------------------------------------------ self test

#[derive(Debug, Clone, Serialize)]
pub struct SelftestCase {
    pub name: String,
    pub user: String,
    /// `reject` or `allow`
    pub expected: String,
    pub actual: Option<String>,
    pub ok: bool,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SelftestReport {
    /// `svnmucc` (test transactions) or `static` (files only).
    pub method: String,
    pub ok: bool,
    pub cases: Vec<SelftestCase>,
    pub notes: Vec<String>,
}

fn find_result(text: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let l = l.trim();
        let at = l.find(RESULT_PREFIX)?;
        Some(l[at + RESULT_PREFIX.len()..].trim().to_string())
    })
}

fn static_check(env: &Env, repo: &str, notes: &mut Vec<String>) -> NodeResult<bool> {
    let st = status(env, repo)?;
    if !st.installed {
        notes.push(tr!("合并检查没有安装，或配置文件读不到。"));
        return Ok(false);
    }
    let hooks = env.repo_path(repo).join("hooks");
    let conf_ok = env.read_text(&hooks.join(CONF_NAME)).is_ok();
    notes.push(if conf_ok { tr!("配置文件可以读取。") } else { tr!("配置文件读不到。") });
    let guard = if env.node.platform() == "windows" { GUARD_PS1 } else { GUARD_SH };
    let guard_ok = env.node.exists(&hooks.join(guard));
    notes.push(if guard_ok { tr!("合并检查脚本在位。") } else { tr!("合并检查脚本不在。") });
    Ok(conf_ok && guard_ok)
}

pub fn selftest(env: &Env, repo: &str) -> NodeResult<SelftestReport> {
    let repo_path = require_repo(env, repo)?;
    let st = status(env, repo)?;
    let mut notes = Vec::new();
    let Some(cfg) = st.config.clone().filter(|_| st.installed) else {
        notes.push(tr!("合并检查没有安装，没有可自检的内容。"));
        return Ok(SelftestReport { method: "static".into(), ok: false, cases: vec![], notes });
    };
    let have_mucc = super::tools::find(env.node.as_ref(), "svnmucc", false).is_some();
    // The target must exist in HEAD for a property change to be possible.
    let target = cfg.protected.iter().find(|p| {
        env.run_tool("svnlook", &["tree", &repo_path.to_string_lossy(), p, "--non-recursive"])
            .map(|o| o.success())
            .unwrap_or(false)
    });
    let (Some(target), true) = (target, have_mucc) else {
        notes.push(if have_mucc {
            tr!("受保护的目录在仓库里还不存在，没法发测试事务，只做了静态检查。")
        } else {
            tr!("找不到 svnmucc，没法发测试事务，只做了静态检查。")
        });
        let ok = static_check(env, repo, &mut notes)?;
        return Ok(SelftestReport { method: "static".into(), ok, cases: vec![], notes });
    };
    let url = format!("{}{}", file_url(&repo_path), target);
    let mut plain = "opensvn-selftest-user".to_string();
    while cfg.admins.contains(&plain) {
        plain.push('x');
    }
    let admin = cfg.admins[0].clone();
    let plan = [
        (tr!("普通账号合并到受保护目录"), plain.clone(), "svn:mergeinfo", "/branches/opensvn-selftest:1", "reject"),
        (tr!("管理员合并到受保护目录"), admin, "svn:mergeinfo", "/branches/opensvn-selftest:1", "allow"),
        (tr!("普通账号一般提交"), plain, "opensvn:selftest", "1", "allow"),
    ];
    let mut cases = Vec::new();
    for (name, user, prop, value, expected) in plan {
        let message = format!("{SELFTEST_MARKER} {name}");
        let out = env.run_tool(
            "svnmucc",
            &["--non-interactive", "--username", &user, "-m", &message, "propset", prop, value, &url],
        )?;
        let text = format!("{}\n{}", out.stderr, out.stdout);
        let actual = find_result(&text);
        let mut detail = None;
        if out.success() {
            detail = Some(tr!("自检提交居然成功了，说明合并检查没有运行，仓库里多了一个版本。"));
        } else if actual.is_none() {
            detail = Some(out.failure_text());
        }
        cases.push(SelftestCase {
            name,
            ok: actual.as_deref() == Some(expected) && !out.success(),
            user,
            expected: expected.into(),
            actual,
            detail,
        });
    }
    Ok(SelftestReport { method: "svnmucc".into(), ok: cases.iter().all(|c| c.ok), cases, notes })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> HookConfig {
        HookConfig {
            admins: vec!["zhou.mh".into(), "gao.yuan".into()],
            protected: vec!["/trunk".into()],
            message: "只有管理员可以合并。it's 'quoted' $(rm -rf /) `x`".into(),
        }
    }

    #[test]
    fn unix_conf_round_trips_and_stays_inert() {
        let text = unix_conf(&cfg(), "/opt/homebrew/bin/svnlook");
        let (back, svnlook) = parse_unix_conf(&text).unwrap();
        assert_eq!(back, cfg());
        assert_eq!(svnlook, "/opt/homebrew/bin/svnlook");
        assert!(text.contains("MESSAGE='"));
    }

    #[test]
    fn windows_conf_round_trips() {
        let text = windows_conf(&cfg(), "C:\\SlikSvn\\bin\\svnlook.exe");
        let (back, svnlook) = parse_windows_conf(&text).unwrap();
        assert_eq!(back, cfg());
        assert_eq!(svnlook, "C:\\SlikSvn\\bin\\svnlook.exe");
    }

    #[test]
    fn config_is_validated() {
        let mut c = cfg();
        assert!(validate(&c).is_ok());
        c.admins = vec!["bob; rm -rf /".into()];
        assert!(validate(&c).is_err());
        c.admins = vec!["bob'$(x)".into()];
        assert!(validate(&c).is_err());
        c.admins = vec![];
        assert!(validate(&c).is_err());
        let mut c = cfg();
        c.protected = vec!["trunk".into()];
        assert!(validate(&c).is_err());
        c.protected = vec!["/".into()];
        assert!(validate(&c).is_err());
        c.protected = vec!["/a/../b".into()];
        assert!(validate(&c).is_err());
        let mut c = cfg();
        c.message = "  ".into();
        assert!(validate(&c).is_err());
        let ok = HookConfig { protected: vec!["/trunk/".into(), "/trunk".into()], ..cfg() };
        assert_eq!(validate(&ok).unwrap().protected, vec!["/trunk".to_string()]);
    }

    #[test]
    fn released_guard_texts_are_the_ones_on_record() {
        let sh = guard_text("unix");
        assert!(sh.contains("locale -a") && sh.contains(GUARD_SH_LOCALE_CHECK));
        let ps1 = guard_text("windows");
        assert!(ps1.contains(GUARD_PS1_PATH_CHECK));
        assert_eq!(sha256_hex(GUARD_SH_TEXT.as_bytes()), OLD_GUARDS[0]);
        assert_eq!(sha256_hex(format!("\u{feff}{GUARD_PS1_TEXT}").as_bytes()), OLD_GUARDS[1]);
    }

    #[test]
    fn generated_files_per_platform() {
        let unix = generate("unix", &cfg(), "/x/svnlook");
        assert_eq!(unix.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), vec![GUARD_SH, CONF_NAME, "pre-commit"]);
        assert!(unix[0].content.starts_with("#!/bin/sh"));
        assert!(unix[2].content.contains(CHAIN_MARKER));
        // The message and names live only in the quoted config, never in the script text.
        assert!(!unix[0].content.contains("zhou.mh"));
        let win = generate("windows", &cfg(), "C:\\svnlook.exe");
        assert_eq!(win.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), vec![GUARD_PS1, CONF_NAME, "pre-commit.bat"]);
        assert!(win[0].content.starts_with('\u{feff}'));
        assert!(win[2].content.contains("-File"));
        assert!(!win[0].content.contains("zhou.mh"));
    }
}
