// OpenSvn original code. Commit rules checked by pre-commit: a message of a minimum length, a
// ticket number in it, a largest file size, forbidden extensions. One script per platform plus a
// config, run by the same pre-commit chain as the merge check (`hooks::chain_text`).
//
// Like the merge check, the script refuses the commit when it cannot do its job (config
// unreadable, svnlook failing). Everything the user types lives in the quoted config only.

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::env::Env;
use super::hooks::{self, bad, sh_quote, Chained, HookFile, CHAIN_MARKER};
use super::node::{NodeResult, RUN_TIMEOUT};
use super::repos::require_repo;
use crate::svn::error::CommandError;

pub const RULES_SH: &str = "opensvn-commit-rules.sh";
pub const RULES_PS1: &str = "opensvn-commit-rules.ps1";
pub const RULES_CONF: &str = "opensvn-commit-rules.conf";

const MAX_TEXT: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct MessageRule {
    pub enabled: bool,
    /// Counted in characters, leading and trailing blanks not counted.
    pub min_chars: u32,
    pub message: String,
}

impl Default for MessageRule {
    fn default() -> Self {
        MessageRule { enabled: false, min_chars: 5, message: tr!("请写提交说明（至少 5 个字）。") }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TicketRule {
    pub enabled: bool,
    /// What the user typed: literal text where `{n}` is a number and `{KEY}` capital letters,
    /// or, with `regex`, an extended regular expression.
    pub format: String,
    pub regex: bool,
    pub message: String,
}

impl Default for TicketRule {
    fn default() -> Self {
        TicketRule { enabled: false, format: "{KEY}-{n}".into(), regex: false, message: tr!("提交说明里要写单号，例如 PROJ-123。") }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SizeRule {
    pub enabled: bool,
    pub max_bytes: u64,
    pub message: String,
}

impl Default for SizeRule {
    fn default() -> Self {
        SizeRule { enabled: false, max_bytes: 10 * 1024 * 1024, message: tr!("有文件超过大小上限，不能提交：") }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ExtensionRule {
    pub enabled: bool,
    /// Without the dot, any case (`exe`, `tar.gz`).
    pub extensions: Vec<String>,
    pub message: String,
}

impl Default for ExtensionRule {
    fn default() -> Self {
        ExtensionRule { enabled: false, extensions: vec![], message: tr!("这些类型的文件不能提交：") }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct RulesConfig {
    pub require_message: MessageRule,
    pub ticket: TicketRule,
    pub max_file_size: SizeRule,
    pub forbidden_extensions: ExtensionRule,
}

fn refusal(text: &str) -> Result<String, CommandError> {
    let text = text.replace("\r\n", "\n").trim().to_string();
    if text.is_empty() || text.chars().count() > MAX_TEXT || text.contains('\0') {
        return Err(bad(tr!("拒绝说明不能为空，最多 500 个字")));
    }
    Ok(text)
}

/// Check and normalize. A rule that is off keeps its values when they are usable.
pub fn validate(cfg: &RulesConfig) -> Result<RulesConfig, CommandError> {
    let mut c = cfg.clone();
    if !(c.require_message.enabled || c.ticket.enabled || c.max_file_size.enabled || c.forbidden_extensions.enabled) {
        return Err(bad(tr!("至少要启用一条规则；要全部关掉请卸载提交规则")));
    }
    if c.require_message.enabled {
        if !(1..=1000).contains(&c.require_message.min_chars) {
            return Err(bad(tr!("最少字数要在 1 到 1000 之间")));
        }
        c.require_message.message = refusal(&c.require_message.message)?;
    }
    if c.ticket.enabled {
        let f = &c.ticket.format;
        if f.trim().is_empty() || f.chars().count() > 200 || f.chars().any(char::is_control) {
            return Err(bad(tr!("单号格式不能为空，只能写一行，最多 200 个字")));
        }
        c.ticket.message = refusal(&c.ticket.message)?;
    }
    if c.max_file_size.enabled {
        if c.max_file_size.max_bytes == 0 || c.max_file_size.max_bytes > i64::MAX as u64 {
            return Err(bad(tr!("文件大小上限要大于 0")));
        }
        c.max_file_size.message = refusal(&c.max_file_size.message)?;
    }
    let mut list: Vec<String> = Vec::new();
    for e in &c.forbidden_extensions.extensions {
        let e = e.trim().trim_start_matches("*.").trim_start_matches('.').to_ascii_lowercase();
        if e.is_empty() {
            continue;
        }
        if e.len() > 32 || !e.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '+' | '-' | '~')) {
            return Err(bad(tr!("扩展名无效：{e}", e)));
        }
        if !list.contains(&e) {
            list.push(e);
        }
    }
    c.forbidden_extensions.extensions = list;
    if c.forbidden_extensions.enabled {
        if c.forbidden_extensions.extensions.is_empty() || c.forbidden_extensions.extensions.len() > 100 {
            return Err(bad(tr!("禁止的扩展名要写 1 到 100 个")));
        }
        c.forbidden_extensions.message = refusal(&c.forbidden_extensions.message)?;
    }
    Ok(c)
}

/// The regular expression the script matches the message against.
pub fn ticket_pattern(rule: &TicketRule) -> String {
    if rule.regex {
        return rule.format.clone();
    }
    let mut out = String::new();
    let mut rest = rule.format.as_str();
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("{n}") {
            out.push_str("[0-9]+");
            rest = after;
        } else if let Some(after) = rest.strip_prefix("{KEY}") {
            out.push_str("[A-Z][A-Z0-9]*");
            rest = after;
        } else {
            if ".[]()*+?{}|^$\\".contains(c) {
                out.push('\\');
            }
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

fn check_pattern(env: &Env, pattern: &str) -> NodeResult<()> {
    let invalid = |why: &str| Err(bad(tr!("单号格式的正则表达式无效：{why}", why)));
    let out = if env.node.platform() == "windows" {
        let script = format!(
            "try {{ [void][regex]::new([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{}'))) }} catch {{ exit 2 }}; exit 0",
            crate::repo::base64_encode(pattern.as_bytes())
        );
        let args: Vec<String> = ["-NoProfile", "-NonInteractive", "-Command", &script].iter().map(|s| s.to_string()).collect();
        env.node.run(Path::new("powershell.exe"), &args, None, RUN_TIMEOUT, &mut |_| {})?
    } else {
        // grep -E knows \w \s \b only; \d would silently mean the letter d.
        let mut chars = pattern.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some(n) if n.is_ascii_alphanumeric() && !"wWsSbB".contains(n) => {
                        return invalid(&tr!("不支持 \\{n}，数字请写 [0-9]", n));
                    }
                    _ => {}
                }
            }
        }
        let args: Vec<String> = ["-E", "-e", pattern].iter().map(|s| s.to_string()).collect();
        env.node.run(Path::new("/usr/bin/grep"), &args, Some(b""), RUN_TIMEOUT, &mut |_| {})?
    };
    if out.status >= 2 {
        return invalid(&out.failure_text());
    }
    Ok(())
}

fn flag(on: bool) -> &'static str {
    if on {
        "1"
    } else {
        "0"
    }
}

/// The shell-sourceable config; every value is single-quoted.
pub fn unix_conf(cfg: &RulesConfig, svnlook: &str) -> String {
    let pairs = [
        ("SVNLOOK", svnlook.to_string()),
        ("REQUIRE_MESSAGE", flag(cfg.require_message.enabled).into()),
        ("MIN_CHARS", cfg.require_message.min_chars.to_string()),
        ("MESSAGE_TEXT", cfg.require_message.message.clone()),
        ("TICKET", flag(cfg.ticket.enabled).into()),
        ("TICKET_PATTERN", ticket_pattern(&cfg.ticket)),
        ("TICKET_FORMAT", cfg.ticket.format.clone()),
        ("TICKET_REGEX", flag(cfg.ticket.regex).into()),
        ("TICKET_TEXT", cfg.ticket.message.clone()),
        ("SIZE", flag(cfg.max_file_size.enabled).into()),
        ("MAX_BYTES", cfg.max_file_size.max_bytes.to_string()),
        ("SIZE_TEXT", cfg.max_file_size.message.clone()),
        ("EXT", flag(cfg.forbidden_extensions.enabled).into()),
        ("EXTENSIONS", cfg.forbidden_extensions.extensions.join(" ")),
        ("EXT_TEXT", cfg.forbidden_extensions.message.clone()),
    ];
    let mut out = String::from("# OpenSvn commit rules config. Written by OpenSvn; change it in OpenSvn.\n");
    for (key, value) in pairs {
        out.push_str(&format!("{key}={}\n", sh_quote(&value)));
    }
    out
}

/// `KEY='value'` lines (a value may span lines; `'\''` stands for a quote).
pub(super) fn parse_quoted_conf(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut rest = text;
    while !rest.is_empty() {
        let line_end = rest.find('\n').map(|i| i + 1).unwrap_or(rest.len());
        let Some((key, after)) = rest.split_once("='").filter(|(k, _)| k.len() < line_end && !k.starts_with('#')) else {
            rest = &rest[line_end..];
            continue;
        };
        let mut value = String::new();
        let mut tail = after;
        loop {
            let Some(end) = tail.find('\'') else { return map };
            value.push_str(&tail[..end]);
            tail = &tail[end + 1..];
            match tail.strip_prefix("\\''") {
                Some(more) => {
                    value.push('\'');
                    tail = more;
                }
                None => break,
            }
        }
        map.insert(key.to_string(), value);
        rest = tail.strip_prefix('\n').unwrap_or(tail);
    }
    map
}

pub fn parse_unix_conf(text: &str) -> Option<(RulesConfig, String)> {
    let m = parse_quoted_conf(text);
    let get = |k: &str| m.get(k).cloned();
    let on = |k: &str| m.get(k).map(|v| v == "1");
    let cfg = RulesConfig {
        require_message: MessageRule {
            enabled: on("REQUIRE_MESSAGE")?,
            min_chars: get("MIN_CHARS")?.parse().ok()?,
            message: get("MESSAGE_TEXT")?,
        },
        ticket: TicketRule { enabled: on("TICKET")?, format: get("TICKET_FORMAT")?, regex: on("TICKET_REGEX")?, message: get("TICKET_TEXT")? },
        max_file_size: SizeRule { enabled: on("SIZE")?, max_bytes: get("MAX_BYTES")?.parse().ok()?, message: get("SIZE_TEXT")? },
        forbidden_extensions: ExtensionRule {
            enabled: on("EXT")?,
            extensions: get("EXTENSIONS")?.split_whitespace().map(str::to_string).collect(),
            message: get("EXT_TEXT")?,
        },
    };
    Some((cfg, get("SVNLOOK")?))
}

pub fn windows_conf(cfg: &RulesConfig, svnlook: &str) -> String {
    let mut value = serde_json::to_value(cfg).unwrap_or_default();
    value["svnlook"] = svnlook.into();
    value["ticket_pattern"] = ticket_pattern(&cfg.ticket).into();
    serde_json::to_string_pretty(&value).unwrap_or_default()
}

pub fn parse_windows_conf(text: &str) -> Option<(RulesConfig, String)> {
    let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let svnlook = v.get("svnlook")?.as_str()?.to_string();
    Some((serde_json::from_value(v).ok()?, svnlook))
}

/// Hooks start with an empty environment; svnlook and grep need a UTF-8 locale for Chinese.
pub(super) const UTF8_LOCALE_SH: &str = r##"for L in C.UTF-8 C.utf8 en_US.UTF-8 en_US.utf8 $(locale -a 2>/dev/null | grep -i '\.utf-*8$'); do
  if locale -a 2>/dev/null | grep -qx "$L"; then
    LC_ALL="$L"
    export LC_ALL
    break
  fi
done
"##;

const RULES_SH_HEAD: &str = r##"#!/bin/sh
# OPENSVN-COMMIT-RULES
# Written by OpenSvn. Do not edit; change the settings in OpenSvn and save again.
# pre-commit check: message, ticket number, file size, file types.
PATH=/usr/bin:/bin:/usr/local/bin:/opt/homebrew/bin
export PATH
"##;

// i18n-ignore-start: script written to the server, the same in both languages
const RULES_SH_BODY: &str = r##"set -f
REPOS="$1"
TXN="$2"
HERE="${0%/*}"
CONF="$HERE/opensvn-commit-rules.conf"
if [ ! -r "$CONF" ]; then
  echo "OpenSvn 提交规则的配置文件读不到：$CONF。为安全起见，现在所有提交都会被拒绝，请联系服务器管理员。" >&2
  exit 1
fi
. "$CONF" || exit 1

broken() {
  echo "OpenSvn 提交规则读不到这次提交的内容（svnlook 运行失败）。为安全起见，这次提交被拒绝。" >&2
  exit 1
}

CHANGED=$("$SVNLOOK" changed -t "$TXN" "$REPOS" 2>/dev/null) || broken
LOG=$("$SVNLOOK" propget --revprop -t "$TXN" "$REPOS" svn:log 2>/dev/null)

REASONS=""
NL='
'
refuse() {
  REASONS="$REASONS$1$NL"
}

if [ "$REQUIRE_MESSAGE" = 1 ]; then
  T="${LOG#"${LOG%%[![:space:]]*}"}"
  T="${T%"${T##*[![:space:]]}"}"
  # Characters, not bytes: UTF-8 continuation bytes are not counted.
  COUNT=$(printf '%s' "$T" | LC_ALL=C tr -d '\200-\277' | wc -c | tr -d ' ')
  if [ "$COUNT" -lt "$MIN_CHARS" ]; then
    refuse "$MESSAGE_TEXT"
  fi
fi

if [ "$TICKET" = 1 ]; then
  printf '%s\n' "$LOG" | grep -E -e "$TICKET_PATTERN" >/dev/null 2>&1
  case $? in
    0) ;;
    1) refuse "$TICKET_TEXT" ;;
    *) refuse "OpenSvn 提交规则里的单号格式无法使用，请联系服务器管理员。" ;;
  esac
fi

BIG=""
BANNED=""
if [ "$SIZE" = 1 ] || [ "$EXT" = 1 ]; then
  while IFS= read -r LINE; do
    case "$LINE" in
      A*|U*|R*) ;;
      *) continue ;;
    esac
    ENTRY="${LINE#????}"
    case "$ENTRY" in
      ""|*/) continue ;;
    esac
    if [ "$EXT" = 1 ]; then
      LOWER=$(printf '%s' "$ENTRY" | LC_ALL=C tr 'A-Z' 'a-z')
      for E in $EXTENSIONS; do
        case "$LOWER" in
          *".$E")
            BANNED="$BANNED$NL  $ENTRY"
            break
            ;;
        esac
      done
    fi
    if [ "$SIZE" = 1 ]; then
      BYTES=$("$SVNLOOK" filesize -t "$TXN" "$REPOS" "/$ENTRY" 2>/dev/null) || broken
      if [ "$BYTES" -gt "$MAX_BYTES" ]; then
        BIG="$BIG$NL  $ENTRY"
      fi
    fi
  done <<OPENSVN_CHANGED
$CHANGED
OPENSVN_CHANGED
fi
if [ -n "$BIG" ]; then
  refuse "$SIZE_TEXT$BIG"
fi
if [ -n "$BANNED" ]; then
  refuse "$EXT_TEXT$BANNED"
fi

if [ -n "$REASONS" ]; then
  printf '%s' "$REASONS" >&2
  exit 1
fi
exit 0
"##;
// i18n-ignore-end

// i18n-ignore-start: script written to the server, the same in both languages
const RULES_PS1_TEXT: &str = r##"# OPENSVN-COMMIT-RULES
# Written by OpenSvn. Do not edit; change the settings in OpenSvn and save again.
param([string]$Repos, [string]$Txn)
$ErrorActionPreference = 'Continue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

function Write-Err([string]$Text) {
  $stream = [Console]::OpenStandardError()
  $bytes = (New-Object System.Text.UTF8Encoding($false)).GetBytes($Text + "`n")
  $stream.Write($bytes, 0, $bytes.Length)
  $stream.Flush()
}

$confPath = Join-Path $PSScriptRoot 'opensvn-commit-rules.conf'
try {
  $conf = Get-Content -Raw -Encoding UTF8 -LiteralPath $confPath | ConvertFrom-Json
} catch {
  Write-Err "OpenSvn 提交规则的配置文件读不到：$confPath。为安全起见，现在所有提交都会被拒绝，请联系服务器管理员。"
  exit 1
}

function Broken {
  Write-Err 'OpenSvn 提交规则读不到这次提交的内容（svnlook 运行失败）。为安全起见，这次提交被拒绝。'
  exit 1
}
function Look([string[]]$Arguments) {
  try { $out = & $conf.svnlook @Arguments 2>$null } catch { Broken }
  [pscustomobject]@{ Code = $LASTEXITCODE; Text = (($out | ForEach-Object { "$_" }) -join "`n") }
}

$changed = Look @('changed', '-t', $Txn, $Repos)
if ($changed.Code -ne 0) { Broken }
$log = (Look @('propget', '--revprop', '-t', $Txn, $Repos, 'svn:log')).Text
$reasons = @()

if ($conf.require_message.enabled) {
  $t = $log.Trim()
  $count = 0
  foreach ($ch in $t.ToCharArray()) { if (-not [char]::IsLowSurrogate($ch)) { $count++ } }
  if ($count -lt $conf.require_message.min_chars) { $reasons += $conf.require_message.message }
}

if ($conf.ticket.enabled) {
  try {
    if (-not [regex]::IsMatch($log, $conf.ticket_pattern, 'Multiline')) { $reasons += $conf.ticket.message }
  } catch {
    $reasons += 'OpenSvn 提交规则里的单号格式无法使用，请联系服务器管理员。'
  }
}

$big = ''
$banned = ''
if ($conf.max_file_size.enabled -or $conf.forbidden_extensions.enabled) {
  foreach ($raw in ($changed.Text -split "`n")) {
    $line = $raw.TrimEnd("`r")
    if ($line.Length -lt 5 -or 'AUR'.IndexOf($line[0]) -lt 0) { continue }
    $entry = $line.Substring(4)
    if ($entry.EndsWith('/')) { continue }
    if ($conf.forbidden_extensions.enabled) {
      foreach ($e in @($conf.forbidden_extensions.extensions)) {
        if ($entry.ToLowerInvariant().EndsWith('.' + $e)) { $banned += "`n  $entry"; break }
      }
    }
    if ($conf.max_file_size.enabled) {
      $size = Look @('filesize', '-t', $Txn, $Repos, "/$entry")
      if ($size.Code -ne 0) { Broken }
      if ([long]$size.Text.Trim() -gt [long]$conf.max_file_size.max_bytes) { $big += "`n  $entry" }
    }
  }
}
if ($big) { $reasons += $conf.max_file_size.message + $big }
if ($banned) { $reasons += $conf.forbidden_extensions.message + $banned }

if ($reasons.Count -gt 0) {
  Write-Err ($reasons -join "`n")
  exit 1
}
exit 0
"##;
// i18n-ignore-end

pub fn script_name(platform: &str) -> &'static str {
    if platform == "windows" {
        RULES_PS1
    } else {
        RULES_SH
    }
}

pub fn script_text(platform: &str) -> String {
    if platform == "windows" {
        format!("\u{feff}{RULES_PS1_TEXT}")
    } else {
        format!("{RULES_SH_HEAD}{UTF8_LOCALE_SH}{RULES_SH_BODY}")
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RulesStatus {
    pub platform: String,
    pub installed: bool,
    /// The pre-commit that runs the rules is switched off.
    pub disabled: bool,
    pub config: Option<RulesConfig>,
    /// Every rule off, with the default values: what a new form starts from.
    pub defaults: RulesConfig,
    pub svnlook: Option<String>,
    pub files: Vec<String>,
    pub chained_original: Option<String>,
    pub existing_pre_commit: Option<String>,
    /// It is the unchanged SVN sample: only backed up, not kept running.
    pub existing_sample: bool,
    /// OpenSvn scripts edited by hand: saving or removing needs `confirmOverwrite`.
    pub modified: Vec<String>,
    pub permission_issues: Vec<String>,
}

fn modified(env: &Env, hooks_dir: &Path) -> Vec<String> {
    let platform = env.node.platform();
    let script = script_name(platform);
    let mut out = Vec::new();
    if hooks::file_text(env, &hooks_dir.join(script)).map(|t| t != script_text(platform)).unwrap_or(false) {
        out.push(script.to_string());
    }
    out.extend(hooks::modified_chains(env, hooks_dir));
    out
}

pub fn status(env: &Env, repo: &str) -> NodeResult<RulesStatus> {
    let hooks_dir = require_repo(env, repo)?.join("hooks");
    let platform = env.node.platform();
    let names: Vec<String> = env.node.list_dir(&hooks_dir).unwrap_or_default().into_iter().map(|e| e.name).collect();
    let parsed = env
        .read_text(&hooks_dir.join(RULES_CONF))
        .ok()
        .and_then(|t| if platform == "windows" { parse_windows_conf(&t) } else { parse_unix_conf(&t) });
    let script = script_name(platform);
    let present = names.iter().any(|n| n == script) && parsed.is_some();
    let installed = present && hooks::active_chain(env, &hooks_dir).rules;
    let active = hooks::file_text(env, &hooks_dir.join(hooks::chain_name(platform)));
    let existing = match active {
        Some(t) if t.contains(CHAIN_MARKER) => None,
        _ => hooks::existing_hook(env, &hooks_dir, "pre-commit", CHAIN_MARKER).map(|(n, _)| n),
    };
    let mut permission_issues = Vec::new();
    if installed && platform != "windows" {
        for (name, need) in [(script, 0o105), (hooks::chain_name(platform), 0o105), (RULES_CONF, 0o004)] {
            if env.node.file_mode(&hooks_dir.join(name)).map(|m| m & need != need).unwrap_or(false) {
                permission_issues.push(name.to_string());
            }
        }
    }
    Ok(RulesStatus {
        platform: platform.into(),
        installed,
        disabled: present && hooks::disabled_chain(env, &hooks_dir).rules,
        svnlook: parsed.as_ref().map(|(_, s)| s.clone()),
        config: parsed.map(|(c, _)| c),
        defaults: RulesConfig::default(),
        files: [script, RULES_CONF].iter().filter(|n| names.iter().any(|x| x == **n)).map(|n| n.to_string()).collect(),
        chained_original: hooks::chained_local(env, &names, "pre-commit"),
        existing_sample: existing.as_deref().is_some_and(|n| hooks::is_pristine_sample(env, &hooks_dir, "pre-commit", n)),
        existing_pre_commit: existing,
        modified: modified(env, &hooks_dir),
        permission_issues,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct RulesPreview {
    pub platform: String,
    pub config: RulesConfig,
    pub files: Vec<HookFile>,
    /// The ticket format as the regular expression the script uses.
    pub ticket_pattern: Option<String>,
    pub existing_pre_commit: Option<String>,
    /// It is the unchanged SVN sample: only backed up, not kept running.
    pub existing_sample: bool,
    pub modified: Vec<String>,
}

/// Validate the config (including the regular expression) and build the files.
pub(super) fn prepare(env: &Env, repo: &str, cfg: &RulesConfig) -> NodeResult<(RulesConfig, Vec<HookFile>)> {
    let cfg = validate(cfg)?;
    let hooks_dir = require_repo(env, repo)?.join("hooks");
    if cfg.ticket.enabled {
        check_pattern(env, &ticket_pattern(&cfg.ticket))?;
    }
    let svnlook = super::tools::require(env.node.as_ref(), "svnlook")?.path;
    let platform = env.node.platform();
    let conf = if platform == "windows" { windows_conf(&cfg, &svnlook) } else { unix_conf(&cfg, &svnlook) };
    let chained = hooks::all_chained(env, &hooks_dir);
    let file = |name: &str, role: &str, content: String| HookFile { name: name.into(), content, role: role.into() };
    let files = vec![
        file(script_name(platform), "rules", script_text(platform)),
        file(RULES_CONF, "config", conf),
        file(hooks::chain_name(platform), "chain", hooks::chain_text(platform, chained.guard, true, chained.dirs)),
    ];
    Ok((cfg, files))
}

pub fn preview(env: &Env, repo: &str, cfg: &RulesConfig) -> NodeResult<RulesPreview> {
    let (cfg, files) = prepare(env, repo, cfg)?;
    let st = status(env, repo)?;
    Ok(RulesPreview {
        platform: st.platform,
        ticket_pattern: cfg.ticket.enabled.then(|| ticket_pattern(&cfg.ticket)),
        config: cfg,
        files,
        existing_pre_commit: st.existing_pre_commit,
        existing_sample: st.existing_sample,
        modified: st.modified,
    })
}

/// The answer to a save or a removal.
#[derive(Debug, Clone, Serialize)]
pub struct Changed<S> {
    pub saved: bool,
    /// Nothing was written: the files in `modified` were edited by hand.
    pub needs_confirm: bool,
    pub modified: Vec<String>,
    pub status: S,
}

pub fn save(env: &Env, repo: &str, cfg: &RulesConfig, confirm_overwrite: bool) -> NodeResult<Changed<RulesStatus>> {
    let (_, files) = prepare(env, repo, cfg)?;
    let hooks_dir = require_repo(env, repo)?.join("hooks");
    let edited = modified(env, &hooks_dir);
    if !edited.is_empty() && !confirm_overwrite {
        return Ok(Changed { saved: false, needs_confirm: true, modified: edited, status: status(env, repo)? });
    }
    env.node.mkdir_all(&hooks_dir)?;
    hooks::check_can_chain(env, &hooks_dir, "pre-commit", CHAIN_MARKER)?;
    let script = script_name(env.node.platform());
    if edited.iter().any(|n| n == script) {
        hooks::backup_file(env, &hooks_dir, script)?;
    }
    for f in files.iter().filter(|f| f.role != "chain") {
        let path = hooks_dir.join(&f.name);
        env.node.write_atomic(&path, f.content.as_bytes())?;
        env.node.set_mode(&path, if f.role == "config" { 0o644 } else { 0o755 })?;
    }
    let chained = hooks::all_chained(env, &hooks_dir);
    hooks::install_chain(env, &hooks_dir, Chained { rules: true, ..chained })?;
    Ok(Changed { saved: true, needs_confirm: false, modified: edited, status: status(env, repo)? })
}

pub fn remove(env: &Env, repo: &str, confirm_overwrite: bool) -> NodeResult<Changed<RulesStatus>> {
    let hooks_dir = require_repo(env, repo)?.join("hooks");
    let edited = modified(env, &hooks_dir);
    if !edited.is_empty() && !confirm_overwrite {
        return Ok(Changed { saved: false, needs_confirm: true, modified: edited, status: status(env, repo)? });
    }
    let script = script_name(env.node.platform());
    if edited.iter().any(|n| n == script) {
        hooks::backup_file(env, &hooks_dir, script)?;
    }
    let chained = hooks::all_chained(env, &hooks_dir);
    hooks::shrink_chain(env, &hooks_dir, Chained { rules: false, ..chained })?;
    for name in [RULES_SH, RULES_PS1, RULES_CONF] {
        let p = hooks_dir.join(name);
        if env.node.exists(&p) {
            env.node.remove_file(&p)?;
        }
    }
    Ok(Changed { saved: true, needs_confirm: false, modified: edited, status: status(env, repo)? })
}
