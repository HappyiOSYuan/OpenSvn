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
use super::node::NodeResult;
use super::repos::require_repo;
use super::timeutil::{stamp_local, unix_now};
use crate::svn::error::{CommandError, ErrorKind};

pub const GUARD_SH: &str = "opensvn-merge-guard.sh";
pub const GUARD_PS1: &str = "opensvn-merge-guard.ps1";
pub const CONF_NAME: &str = "opensvn-merge-guard.conf";
pub const CHAIN_MARKER: &str = "OPENSVN-MERGE-GUARD-CHAIN";
pub const SELFTEST_MARKER: &str = "OPENSVN-SELFTEST";
pub const RESULT_PREFIX: &str = "OPENSVN-SELFTEST-RESULT:";
pub const DEFAULT_MESSAGE: &str = "只有管理员可以把分支合并到受保护的目录。请联系管理员合并。";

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

fn default_message() -> String {
    DEFAULT_MESSAGE.to_string()
}

fn bad(message: impl Into<String>) -> CommandError {
    CommandError::with_kind(ErrorKind::InvalidName, message)
}

/// Check and normalize a config (paths cleaned, no duplicates).
pub fn validate(cfg: &HookConfig) -> Result<HookConfig, CommandError> {
    let mut admins: Vec<String> = Vec::new();
    for a in &cfg.admins {
        let a = a.trim();
        if a.is_empty() || a.len() > 64 || !a.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '@' | '-')) {
            return Err(bad("管理员名单里只能写字母、数字和 . _ @ -"));
        }
        if !admins.iter().any(|x| x == a) {
            admins.push(a.to_string());
        }
    }
    if admins.is_empty() {
        return Err(bad("管理员名单不能为空"));
    }
    let mut protected: Vec<String> = Vec::new();
    for p in &cfg.protected {
        let path = super::authz::protect_path(p)?;
        if path.len() > 300 || path.chars().any(char::is_control) {
            return Err(bad(format!("受保护的路径无效：{p}")));
        }
        if !protected.contains(&path) {
            protected.push(path);
        }
    }
    if protected.is_empty() {
        return Err(bad("至少要有一个受保护的目录"));
    }
    let message = cfg.message.trim().to_string();
    if message.is_empty() || message.chars().count() > 500 || message.contains('\0') {
        return Err(bad("拒绝说明不能为空，最多 500 个字"));
    }
    Ok(HookConfig { admins, protected, message })
}

fn sh_quote(text: &str) -> String {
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
            file(GUARD_PS1, "guard", format!("\u{feff}{GUARD_PS1_TEXT}")),
            file(CONF_NAME, "config", windows_conf(cfg, svnlook)),
            file("pre-commit.bat", "chain", CHAIN_BAT_TEXT.to_string()),
        ]
    } else {
        vec![
            file(GUARD_SH, "guard", GUARD_SH_TEXT.to_string()),
            file(CONF_NAME, "config", unix_conf(cfg, svnlook)),
            file("pre-commit", "chain", CHAIN_SH_TEXT.to_string()),
        ]
    }
}

fn chain_name(platform: &str) -> &'static str {
    if platform == "windows" {
        "pre-commit.bat"
    } else {
        "pre-commit"
    }
}

/// Where an existing, non-OpenSvn pre-commit lives: (file name, extension including the dot).
fn existing_pre_commit(env: &Env, hooks: &std::path::Path) -> Option<(String, String)> {
    let candidates: &[&str] = if env.node.platform() == "windows" { &[".bat", ".cmd", ".exe"] } else { &[""] };
    for ext in candidates {
        let name = format!("pre-commit{ext}");
        let path = hooks.join(&name);
        if env.node.exists(&path) {
            let text = String::from_utf8_lossy(&env.node.read(&path).unwrap_or_default()).into_owned();
            if !text.contains(CHAIN_MARKER) {
                return Some((name, ext.to_string()));
            }
        }
    }
    None
}

fn is_chain(env: &Env, path: &std::path::Path) -> bool {
    env.node
        .read(path)
        .map(|b| String::from_utf8_lossy(&b).contains(CHAIN_MARKER))
        .unwrap_or(false)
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
    /// The merge check's files that are there.
    pub files: Vec<String>,
    pub backups: Vec<String>,
    /// Files whose permissions the account running svnserve may not be able to use
    /// (the config is not readable by others, a script is not executable); `fix_permissions` repairs them.
    pub permission_issues: Vec<String>,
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
    let installed = is_chain(env, &hooks.join(chain_name(platform)));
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
    let chained_original = names.iter().find(|n| n.starts_with("pre-commit.local")).cloned();
    let existing = if installed { None } else { existing_pre_commit(env, &hooks).map(|(n, _)| n) };
    let backups = names.iter().filter(|n| n.contains(".bak-") && n.starts_with("pre-commit")).cloned().collect();
    let fully_installed = installed && parsed.is_some() && names.iter().any(|n| n == guard);
    Ok(HookStatus {
        platform: platform.into(),
        permission_issues: permission_issues(env, &hooks, fully_installed),
        installed: fully_installed,
        svnlook: parsed.as_ref().map(|(_, s)| s.clone()),
        config: parsed.map(|(c, _)| c),
        chained_original,
        existing_pre_commit: existing,
        files,
        backups,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct HookPreview {
    pub platform: String,
    pub files: Vec<HookFile>,
    /// A pre-commit exists and will be kept as `pre-commit.local`, called after the merge check.
    pub existing_pre_commit: Option<String>,
    pub config: HookConfig,
}

pub fn preview(env: &Env, repo: &str, cfg: &HookConfig) -> NodeResult<HookPreview> {
    let cfg = validate(cfg)?;
    let svnlook = super::tools::require(env.node.as_ref(), "svnlook")?;
    let st = status(env, repo)?;
    Ok(HookPreview {
        platform: env.node.platform().into(),
        files: generate(env.node.platform(), &cfg, &svnlook.path),
        existing_pre_commit: st.existing_pre_commit,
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
    if let Some((name, ext)) = existing_pre_commit(env, &hooks) {
        let local = hooks.join(format!("pre-commit.local{ext}"));
        if env.node.exists(&local) {
            return Err(CommandError::other(format!(
                "hooks 目录里已经有 pre-commit.local{ext}，OpenSvn 不会覆盖它。请先处理这个文件再安装。"
            )));
        }
        // A copy first, then the original moves aside; the chain takes its place.
        let original = hooks.join(&name);
        env.node.copy_file(&original, &hooks.join(format!("{name}.bak-{}", stamp_local(unix_now()))))?;
        env.node.rename(&original, &local)?;
    }
    for f in generate(platform, &cfg, &svnlook.path) {
        let path = hooks.join(&f.name);
        env.node.write_atomic(&path, f.content.as_bytes())?;
        if f.role != "config" {
            env.node.set_executable(&path)?;
        }
    }
    // The config must be readable by whoever runs svnserve.
    status(env, repo)
}

pub fn uninstall(env: &Env, repo: &str) -> NodeResult<HookStatus> {
    let repo_path = require_repo(env, repo)?;
    let hooks = repo_path.join("hooks");
    let platform = env.node.platform();
    let chain = hooks.join(chain_name(platform));
    if is_chain(env, &chain) {
        env.node.remove_file(&chain)?;
        let exts: &[&str] = if platform == "windows" { &[".bat", ".cmd", ".exe"] } else { &[""] };
        for ext in exts {
            let local = hooks.join(format!("pre-commit.local{ext}"));
            if env.node.exists(&local) {
                env.node.rename(&local, &hooks.join(format!("pre-commit{ext}")))?;
            }
        }
    }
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
        notes.push("合并检查没有安装，或配置文件读不到。".into());
        return Ok(false);
    }
    let hooks = env.repo_path(repo).join("hooks");
    let conf_ok = env.read_text(&hooks.join(CONF_NAME)).is_ok();
    notes.push(if conf_ok { "配置文件可以读取。".into() } else { "配置文件读不到。".into() });
    let guard = if env.node.platform() == "windows" { GUARD_PS1 } else { GUARD_SH };
    let guard_ok = env.node.exists(&hooks.join(guard));
    notes.push(if guard_ok { "合并检查脚本在位。".into() } else { "合并检查脚本不在。".into() });
    Ok(conf_ok && guard_ok)
}

pub fn selftest(env: &Env, repo: &str) -> NodeResult<SelftestReport> {
    let repo_path = require_repo(env, repo)?;
    let st = status(env, repo)?;
    let mut notes = Vec::new();
    let Some(cfg) = st.config.clone().filter(|_| st.installed) else {
        notes.push("合并检查没有安装，没有可自检的内容。".into());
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
            "受保护的目录在仓库里还不存在，没法发测试事务，只做了静态检查。".into()
        } else {
            "找不到 svnmucc，没法发测试事务，只做了静态检查。".into()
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
        ("普通账号合并到受保护目录", plain.clone(), "svn:mergeinfo", "/branches/opensvn-selftest:1", "reject"),
        ("管理员合并到受保护目录", admin, "svn:mergeinfo", "/branches/opensvn-selftest:1", "allow"),
        ("普通账号一般提交", plain, "opensvn:selftest", "1", "allow"),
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
            detail = Some("自检提交居然成功了，说明合并检查没有运行，仓库里多了一个版本。".to_string());
        } else if actual.is_none() {
            detail = Some(out.failure_text());
        }
        cases.push(SelftestCase {
            name: name.into(),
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
