// OpenSvn original code. The message a committer sees after a successful commit: a post-commit
// script that prints it and exits with a fixed code, chained behind any post-commit the
// repository already has (kept as `post-commit.local`).
//
// svn only sends hook output back when the hook fails, so the script "fails" with `EXIT_CODE`
// (the commit is already done) and OpenSvn's client recognises that code (`svn::postcommit`).

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::env::Env;
use super::hook_rules::{parse_quoted_conf, Changed, UTF8_LOCALE_SH};
use super::hooks::{self, bad, sh_quote, HookFile};
use super::node::NodeResult;
use super::repos::require_repo;
use crate::svn::error::CommandError;
use crate::svn::postcommit::MESSAGE_EXIT_CODE;

pub const MESSAGE_SH: &str = "opensvn-post-message.sh";
pub const MESSAGE_PS1: &str = "opensvn-post-message.ps1";
pub const MESSAGE_CONF: &str = "opensvn-post-message.conf";
pub const POST_MARKER: &str = "OPENSVN-POST-MESSAGE-CHAIN";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MessageConfig {
    /// `{rev}`, `{author}` and `{repo}` are filled in.
    pub message: String,
}

pub fn validate(cfg: &MessageConfig) -> Result<MessageConfig, CommandError> {
    let message = cfg.message.replace("\r\n", "\n").trim().to_string();
    if message.is_empty() || message.chars().count() > 500 || message.contains('\0') {
        return Err(bad(tr!("提交成功信息不能为空，最多 500 个字")));
    }
    Ok(MessageConfig { message })
}

/// What the script prints (the same order of substitution as the script).
pub fn render(message: &str, rev: u64, author: &str, repo: &str) -> String {
    message.replace("{rev}", &rev.to_string()).replace("{repo}", repo).replace("{author}", author)
}

fn unix_conf(cfg: &MessageConfig, svnlook: &str) -> String {
    format!(
        "# OpenSvn post-commit message config. Written by OpenSvn; change it in OpenSvn.\nSVNLOOK={}\nMESSAGE={}\n",
        sh_quote(svnlook),
        sh_quote(&cfg.message)
    )
}

fn windows_conf(cfg: &MessageConfig, svnlook: &str) -> String {
    serde_json::to_string_pretty(&serde_json::json!({ "svnlook": svnlook, "message": cfg.message })).unwrap_or_default()
}

/// The message of the settings file, when it can be read.
pub(super) fn read_config(env: &Env, hooks_dir: &Path) -> Option<MessageConfig> {
    let text = env.read_text(&hooks_dir.join(MESSAGE_CONF)).ok()?;
    parse_conf(env.node.platform(), &text)
}

fn parse_conf(platform: &str, text: &str) -> Option<MessageConfig> {
    let message = if platform == "windows" {
        let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        v.get("message")?.as_str()?.to_string()
    } else {
        parse_quoted_conf(text).remove("MESSAGE")?
    };
    Some(MessageConfig { message })
}

const SH_HEAD: &str = r##"#!/bin/sh
# OPENSVN-POST-MESSAGE
# Written by OpenSvn. Do not edit; change the settings in OpenSvn and save again.
# post-commit: print the message for the committer. The commit is already done; the exit
# code tells OpenSvn's client that this is a message and not a failure.
PATH=/usr/bin:/bin:/usr/local/bin:/opt/homebrew/bin
export PATH
"##;

// i18n-ignore-start: script written to the server, the same in both languages
const SH_BODY: &str = r##"REPOS="$1"
REV="$2"
HERE="${0%/*}"
CONF="$HERE/opensvn-post-message.conf"
if [ ! -r "$CONF" ]; then
  echo "OpenSvn 提交成功信息的配置文件读不到：$CONF。提交已经成功。" >&2
  exit 1
fi
. "$CONF" || exit 1
AUTHOR=$("$SVNLOOK" author -r "$REV" "$REPOS" 2>/dev/null)
NAME="${REPOS%/}"
NAME="${NAME##*/}"
TEXT="$MESSAGE"
# fill TOKEN VALUE: replace every TOKEN in TEXT, taking VALUE as it is.
fill() {
  LEFT="$TEXT"
  DONE=""
  while :; do
    case "$LEFT" in
      *"$1"*)
        DONE="$DONE${LEFT%%"$1"*}$2"
        LEFT="${LEFT#*"$1"}"
        ;;
      *) break ;;
    esac
  done
  TEXT="$DONE$LEFT"
}
fill '{rev}' "$REV"
fill '{repo}' "$NAME"
fill '{author}' "$AUTHOR"
printf '%s\n' "$TEXT" >&2
"##;
// i18n-ignore-end

const CHAIN_SH: &str = r##"#!/bin/sh
# OPENSVN-POST-MESSAGE-CHAIN
# Written by OpenSvn. Runs the repository's own post-commit first (kept as post-commit.local).
# If it fails, its output and exit code are passed on; otherwise the success message follows.
HERE="${0%/*}"
if [ -x "$HERE/post-commit.local" ]; then
  ERRORS=$("$HERE/post-commit.local" "$@" 2>&1 >/dev/null)
  STATUS=$?
  if [ "$STATUS" -ne 0 ]; then
    [ -n "$ERRORS" ] && printf '%s\n' "$ERRORS" >&2
    exit "$STATUS"
  fi
fi
exec "$HERE/opensvn-post-message.sh" "$@"
"##;

// i18n-ignore-start: script written to the server, the same in both languages
const PS1_TEXT: &str = r##"# OPENSVN-POST-MESSAGE
# Written by OpenSvn. Do not edit; change the settings in OpenSvn and save again.
param([string]$Repos, [string]$Rev, [string]$Txn)
$ErrorActionPreference = 'Continue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

function Write-Err([string]$Text) {
  $stream = [Console]::OpenStandardError()
  $bytes = (New-Object System.Text.UTF8Encoding($false)).GetBytes($Text + "`n")
  $stream.Write($bytes, 0, $bytes.Length)
  $stream.Flush()
}

# The repository's own post-commit first; a failure is passed on as it is.
foreach ($ext in '.bat', '.cmd', '.exe') {
  $local = Join-Path $PSScriptRoot "post-commit.local$ext"
  if (-not (Test-Path -LiteralPath $local)) { continue }
  $info = New-Object System.Diagnostics.ProcessStartInfo
  $info.FileName = 'cmd.exe'
  $info.Arguments = '/d /s /c ""' + $local + '" "' + $Repos + '" ' + $Rev + ' "' + $Txn + '""'
  $info.UseShellExecute = $false
  $info.RedirectStandardOutput = $true
  $info.RedirectStandardError = $true
  $process = [System.Diagnostics.Process]::Start($info)
  $ignored = $process.StandardOutput.ReadToEndAsync()
  $errors = New-Object System.IO.MemoryStream
  $process.StandardError.BaseStream.CopyTo($errors)
  $process.WaitForExit()
  if ($process.ExitCode -ne 0) {
    $bytes = $errors.ToArray()
    $stream = [Console]::OpenStandardError()
    $stream.Write($bytes, 0, $bytes.Length)
    $stream.Flush()
    exit $process.ExitCode
  }
}

$confPath = Join-Path $PSScriptRoot 'opensvn-post-message.conf'
try {
  $conf = Get-Content -Raw -Encoding UTF8 -LiteralPath $confPath | ConvertFrom-Json
} catch {
  Write-Err "OpenSvn 提交成功信息的配置文件读不到：$confPath。提交已经成功。"
  exit 1
}
$author = ''
try { $author = "$(& $conf.svnlook author -r $Rev $Repos 2>$null)".Trim() } catch { }
$name = Split-Path -Leaf $Repos.TrimEnd('/', '\')
$text = $conf.message.Replace('{rev}', $Rev).Replace('{repo}', $name).Replace('{author}', $author)
Write-Err $text
"##;
// i18n-ignore-end

const CHAIN_BAT: &str = "@echo off\r\n\
rem OPENSVN-POST-MESSAGE-CHAIN\r\n\
rem Written by OpenSvn. The PowerShell script runs post-commit.local.* first, then prints the message.\r\n\
powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"%~dp0opensvn-post-message.ps1\" %1 %2 %3\r\n\
exit /b %errorlevel%\r\n";

pub(super) fn script_name(platform: &str) -> &'static str {
    if platform == "windows" {
        MESSAGE_PS1
    } else {
        MESSAGE_SH
    }
}

fn chain_name(platform: &str) -> &'static str {
    if platform == "windows" {
        "post-commit.bat"
    } else {
        "post-commit"
    }
}

fn script_text(platform: &str) -> String {
    if platform == "windows" {
        format!("\u{feff}{PS1_TEXT}exit {MESSAGE_EXIT_CODE}\r\n")
    } else {
        format!("{SH_HEAD}{UTF8_LOCALE_SH}{SH_BODY}exit {MESSAGE_EXIT_CODE}\n")
    }
}

/// The post-commit for the message and / or the notification script of the hook forms
/// (`opensvn-post-commit`). With the message alone it is the text earlier releases installed.
fn chain_text(platform: &str, message: bool, notify: bool) -> String {
    let script = super::hook_scripts::script_name(platform, "post-commit");
    if platform == "windows" {
        let run = format!(
            "powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"%~dp0{script}\" %1 %2 %3 >nul 2>nul\r\n"
        );
        return match (message, notify) {
            (true, false) => CHAIN_BAT.to_string(),
            (true, true) => CHAIN_BAT.replacen("powershell.exe", &format!("{run}powershell.exe"), 1),
            (false, _) => {
                let mut out = format!(
                    "@echo off\r\nrem {POST_MARKER}\r\nrem Written by OpenSvn. Sends the notification, then runs post-commit.local.*.\r\n{run}"
                );
                for ext in ["bat", "cmd", "exe"] {
                    let call = if ext == "exe" { "" } else { "call " };
                    out.push_str(&format!(
                        "if exist \"%~dp0post-commit.local.{ext}\" (\r\n  {call}\"%~dp0post-commit.local.{ext}\" %*\r\n  if errorlevel 1 exit /b 1\r\n)\r\n"
                    ));
                }
                out.push_str("exit /b 0\r\n");
                out
            }
        };
    }
    let send = format!("\"$HERE/{script}\" \"$@\" </dev/null >/dev/null 2>&1\n");
    match (message, notify) {
        (true, false) => CHAIN_SH.to_string(),
        (true, true) => CHAIN_SH.replacen("HERE=\"${0%/*}\"\n", &format!("HERE=\"${{0%/*}}\"\n{send}"), 1),
        (false, _) => format!(
            "#!/bin/sh\n# {POST_MARKER}\n\
# Written by OpenSvn. Sends the notification, then runs the repository's own post-commit\n\
# (kept as post-commit.local).\n\
HERE=\"${{0%/*}}\"\n{send}if [ -x \"$HERE/post-commit.local\" ]; then\n  exec \"$HERE/post-commit.local\" \"$@\"\nfi\nexit 0\n"
        ),
    }
}

/// Which parts the post-commit chain (switched on, else off) runs: (message, notification).
pub(super) fn chain_parts(env: &Env, hooks_dir: &Path) -> (bool, bool) {
    let platform = env.node.platform();
    let front = chain_name(platform);
    for name in [front.to_string(), hooks::disabled_name(front)] {
        let Some(text) = hooks::file_text(env, &hooks_dir.join(name)).filter(|t| t.contains(POST_MARKER)) else { continue };
        return (
            text.contains(script_name(platform)),
            text.contains(&super::hook_scripts::script_name(platform, "post-commit")),
        );
    }
    (false, false)
}

/// Write the chain as the active post-commit (the repository's own one is moved aside before).
pub(super) fn write_chain(env: &Env, hooks_dir: &Path, message: bool, notify: bool) -> NodeResult<()> {
    let platform = env.node.platform();
    let chain = chain_name(platform);
    let path = hooks_dir.join(chain);
    env.node.write_atomic(&path, chain_text(platform, message, notify).as_bytes())?;
    env.node.set_executable(&path)?;
    let off = hooks_dir.join(hooks::disabled_name(chain));
    if is_ours(env, &off) {
        env.node.remove_file(&off)?;
    }
    Ok(())
}

pub fn generate(platform: &str, cfg: &MessageConfig, svnlook: &str) -> Vec<HookFile> {
    let file = |name: &str, role: &str, content: String| HookFile { name: name.into(), content, role: role.into() };
    let conf = if platform == "windows" { windows_conf(cfg, svnlook) } else { unix_conf(cfg, svnlook) };
    vec![
        file(script_name(platform), "message", script_text(platform)),
        file(MESSAGE_CONF, "config", conf),
        file(chain_name(platform), "chain", chain_text(platform, true, false)),
    ]
}

#[derive(Debug, Clone, Serialize)]
pub struct MessageStatus {
    pub platform: String,
    pub installed: bool,
    /// The post-commit that prints the message is switched off.
    pub disabled: bool,
    pub config: Option<MessageConfig>,
    pub defaults: MessageConfig,
    pub files: Vec<String>,
    pub chained_original: Option<String>,
    pub existing_post_commit: Option<String>,
    /// It is the unchanged SVN sample: only backed up, not kept running.
    pub existing_sample: bool,
    pub modified: Vec<String>,
    pub permission_issues: Vec<String>,
}

fn is_ours(env: &Env, path: &Path) -> bool {
    hooks::file_text(env, path).map(|t| t.contains(POST_MARKER)).unwrap_or(false)
}

pub(super) fn modified(env: &Env, hooks_dir: &Path) -> Vec<String> {
    let platform = env.node.platform();
    let chain = chain_name(platform);
    let mut out = Vec::new();
    let script = script_name(platform);
    if hooks::file_text(env, &hooks_dir.join(script)).map(|t| t != script_text(platform)).unwrap_or(false) {
        out.push(script.to_string());
    }
    for name in [chain.to_string(), hooks::disabled_name(chain)] {
        let path = hooks_dir.join(&name);
        let expected = |text: &str| {
            let message = text.contains(script_name(platform));
            let notify = text.contains(&super::hook_scripts::script_name(platform, "post-commit"));
            text == chain_text(platform, message, notify)
        };
        if is_ours(env, &path) && hooks::file_text(env, &path).is_some_and(|t| !expected(&t)) {
            out.push(name);
        }
    }
    out
}

/// What a new form starts with; once saved it is the user's own text. `{rev}` is for the script.
fn default_config() -> MessageConfig {
    MessageConfig { message: tr!("提交成功，版本 {rev}。", rev = "{rev}") }
}

pub fn status(env: &Env, repo: &str) -> NodeResult<MessageStatus> {
    let hooks_dir = require_repo(env, repo)?.join("hooks");
    let platform = env.node.platform();
    let names: Vec<String> = env.node.list_dir(&hooks_dir).unwrap_or_default().into_iter().map(|e| e.name).collect();
    let config = env.read_text(&hooks_dir.join(MESSAGE_CONF)).ok().and_then(|t| parse_conf(platform, &t));
    let script = script_name(platform);
    let chain = chain_name(platform);
    let present = names.iter().any(|n| n == script) && config.is_some();
    let active = is_ours(env, &hooks_dir.join(chain));
    let prints = |name: &str| hooks::file_text(env, &hooks_dir.join(name)).is_some_and(|t| t.contains(POST_MARKER) && t.contains(script));
    let installed = present && prints(chain);
    let existing = if active { None } else { hooks::existing_hook(env, &hooks_dir, "post-commit", POST_MARKER).map(|(n, _)| n) };
    let mut permission_issues = Vec::new();
    if installed && platform != "windows" {
        for (name, need) in [(script, 0o105), (chain, 0o105), (MESSAGE_CONF, 0o004)] {
            if env.node.file_mode(&hooks_dir.join(name)).map(|m| m & need != need).unwrap_or(false) {
                permission_issues.push(name.to_string());
            }
        }
    }
    Ok(MessageStatus {
        platform: platform.into(),
        installed,
        disabled: present && prints(&hooks::disabled_name(chain)),
        config,
        defaults: default_config(),
        files: [script, MESSAGE_CONF].iter().filter(|n| names.iter().any(|x| x == **n)).map(|n| n.to_string()).collect(),
        chained_original: hooks::chained_local(env, &names, "post-commit"),
        existing_sample: existing.as_deref().is_some_and(|n| hooks::is_pristine_sample(env, &hooks_dir, "post-commit", n)),
        existing_post_commit: existing,
        modified: modified(env, &hooks_dir),
        permission_issues,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct MessagePreview {
    pub platform: String,
    pub config: MessageConfig,
    /// The message with example values filled in.
    pub sample: String,
    pub files: Vec<HookFile>,
    pub existing_post_commit: Option<String>,
    /// It is the unchanged SVN sample: only backed up, not kept running.
    pub existing_sample: bool,
    pub modified: Vec<String>,
}

fn prepare(env: &Env, cfg: &MessageConfig) -> NodeResult<(MessageConfig, Vec<HookFile>)> {
    let cfg = validate(cfg)?;
    let svnlook = super::tools::require(env.node.as_ref(), "svnlook")?.path;
    let files = generate(env.node.platform(), &cfg, &svnlook);
    Ok((cfg, files))
}

pub fn preview(env: &Env, repo: &str, cfg: &MessageConfig) -> NodeResult<MessagePreview> {
    let st = status(env, repo)?;
    let (cfg, files) = prepare(env, cfg)?;
    Ok(MessagePreview {
        platform: st.platform,
        sample: render(&cfg.message, 128, "zhou.mh", repo),
        config: cfg,
        files,
        existing_post_commit: st.existing_post_commit,
        existing_sample: st.existing_sample,
        modified: st.modified,
    })
}

pub fn save(env: &Env, repo: &str, cfg: &MessageConfig, confirm_overwrite: bool) -> NodeResult<Changed<MessageStatus>> {
    let hooks_dir = require_repo(env, repo)?.join("hooks");
    let (_, files) = prepare(env, cfg)?;
    let edited = modified(env, &hooks_dir);
    if !edited.is_empty() && !confirm_overwrite {
        return Ok(Changed { saved: false, needs_confirm: true, modified: edited, status: status(env, repo)? });
    }
    env.node.mkdir_all(&hooks_dir)?;
    hooks::check_can_chain(env, &hooks_dir, "post-commit", POST_MARKER)?;
    for name in &edited {
        hooks::backup_file(env, &hooks_dir, name)?;
    }
    for f in files.iter().filter(|f| f.role != "chain") {
        let path = hooks_dir.join(&f.name);
        env.node.write_atomic(&path, f.content.as_bytes())?;
        env.node.set_mode(&path, if f.role == "config" { 0o644 } else { 0o755 })?;
    }
    let notify = chain_parts(env, &hooks_dir).1;
    hooks::move_aside(env, &hooks_dir, "post-commit", POST_MARKER)?;
    write_chain(env, &hooks_dir, true, notify)?;
    Ok(Changed { saved: true, needs_confirm: false, modified: edited, status: status(env, repo)? })
}

pub fn remove(env: &Env, repo: &str, confirm_overwrite: bool) -> NodeResult<Changed<MessageStatus>> {
    let hooks_dir = require_repo(env, repo)?.join("hooks");
    let platform = env.node.platform();
    let edited = modified(env, &hooks_dir);
    if !edited.is_empty() && !confirm_overwrite {
        return Ok(Changed { saved: false, needs_confirm: true, modified: edited, status: status(env, repo)? });
    }
    for name in &edited {
        hooks::backup_file(env, &hooks_dir, name)?;
    }
    let chain = chain_name(platform);
    // The notification of the hook forms stays, in a chain without the message.
    let notify = chain_parts(env, &hooks_dir).1;
    for (name, active) in [(chain.to_string(), true), (hooks::disabled_name(chain), false)] {
        let path = hooks_dir.join(&name);
        if !is_ours(env, &path) {
            continue;
        }
        if notify {
            env.node.write_atomic(&path, chain_text(platform, false, true).as_bytes())?;
            env.node.set_executable(&path)?;
            continue;
        }
        env.node.remove_file(&path)?;
        for ext in hooks::extensions(platform) {
            let local = hooks_dir.join(format!("post-commit.local{ext}"));
            let own = format!("post-commit{ext}");
            let target = hooks_dir.join(if active { own } else { hooks::disabled_name(&own) });
            if env.node.exists(&local) && !env.node.exists(&target) {
                env.node.rename(&local, &target)?;
            }
        }
    }
    for name in [MESSAGE_SH, MESSAGE_PS1, MESSAGE_CONF] {
        let p = hooks_dir.join(name);
        if env.node.exists(&p) {
            env.node.remove_file(&p)?;
        }
    }
    Ok(Changed { saved: true, needs_confirm: false, modified: edited, status: status(env, repo)? })
}
