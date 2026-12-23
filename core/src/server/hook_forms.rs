// OpenSvn original code. The nine standard hooks as forms: what each one is set to, its state,
// saving (checked first, undone if writing fails half way) and removing (the repository's own
// script goes back to its place). The scripts are in `hook_scripts`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::env::Env;
use super::hook_message::{self, MessageConfig};
use super::hook_rules::{self, RulesConfig};
use super::hook_scripts::{self as scripts, DIRS, HOOK_MARKER, LOG_DIR};
use super::hooks::{self, bad, Chained, HookConfig, CHAIN_MARKER};
use super::node::{run_simple, NodeResult, RUN_TIMEOUT};
use super::repos::{self, require_repo};
use super::timeutil::{days_from_civil, local_civil, unix_now};
use super::{authz, hook_defaults, hook_files, users};
use crate::svn::error::CommandError;

const MAX_LIST: usize = 200;
const MAX_DIR_RULES: usize = 100;

// ------------------------------------------------------------------ what the user sets

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Period {
    /// 1 = Monday .. 7 = Sunday.
    pub days: Vec<u8>,
    /// `HH:MM`.
    pub start: String,
    /// `HH:MM` or `24:00`; before `start` it means the next day.
    pub end: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccessRule {
    /// Who may act while restricted; empty: nobody.
    pub allowed: Vec<String>,
    /// Never restricted.
    pub exceptions: Vec<String>,
    /// Empty: restricted at any time.
    pub periods: Vec<Period>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DirRule {
    pub id: String,
    pub enabled: bool,
    pub name: String,
    pub path: String,
    /// False: the folder itself and its direct children.
    pub recursive: bool,
    #[serde(flatten)]
    pub rule: AccessRule,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StartCommitCfg {
    #[serde(flatten)]
    pub rule: AccessRule,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PreCommitCfg {
    pub rules: RulesConfig,
    pub guard: Option<HookConfig>,
    pub dirs: Vec<DirRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RevpropCfg {
    /// `own`, `listed` or `own_or_listed`.
    pub mode: String,
    pub allowed: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PreLockCfg {
    /// Empty: everybody.
    pub allowed: Vec<String>,
    pub paths: Vec<String>,
    pub extensions: Vec<String>,
    pub forbid_steal: bool,
    pub steal_exceptions: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PreUnlockCfg {
    pub restrict: bool,
    pub allowed: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Notify {
    pub enabled: bool,
    #[serde(default)]
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PostCommitCfg {
    pub message_enabled: bool,
    pub message: String,
    pub notify: Notify,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PostRevpropCfg {
    pub log: bool,
    pub notify: Notify,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PostLockCfg {
    pub log: bool,
    pub notify: Notify,
}

/// The settings of one check script.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum CheckCfg {
    StartCommit(StartCommitCfg),
    Dirs(Vec<DirRule>),
    Revprop(RevpropCfg),
    PreLock(PreLockCfg),
    PreUnlock(PreUnlockCfg),
    PostCommit(PostCommitCfg),
    PostRevprop(PostRevpropCfg),
    PostLock(PostLockCfg),
}

impl CheckCfg {
    /// Read the settings of `key` (a hook, or the directory rules).
    pub fn from_value(key: &str, v: Value) -> Result<CheckCfg, serde_json::Error> {
        use serde_json::from_value;
        Ok(match key {
            "start-commit" => CheckCfg::StartCommit(from_value(v)?),
            DIRS => CheckCfg::Dirs(from_value(v)?),
            "pre-revprop-change" => CheckCfg::Revprop(from_value(v)?),
            "pre-lock" => CheckCfg::PreLock(from_value(v)?),
            "pre-unlock" => CheckCfg::PreUnlock(from_value(v)?),
            "post-commit" => CheckCfg::PostCommit(from_value(v)?),
            "post-revprop-change" => CheckCfg::PostRevprop(from_value(v)?),
            _ => CheckCfg::PostLock(from_value(v)?),
        })
    }

    pub fn notify(&self) -> Option<&Notify> {
        match self {
            CheckCfg::PostCommit(c) => Some(&c.notify),
            CheckCfg::PostRevprop(c) => Some(&c.notify),
            CheckCfg::PostLock(c) => Some(&c.notify),
            _ => None,
        }
    }

    fn notify_mut(&mut self) -> Option<&mut Notify> {
        match self {
            CheckCfg::PostCommit(c) => Some(&mut c.notify),
            CheckCfg::PostRevprop(c) => Some(&mut c.notify),
            CheckCfg::PostLock(c) => Some(&mut c.notify),
            _ => None,
        }
    }

    /// As stored in the settings file: the notification address has a file of its own.
    pub fn without_url(&self) -> Value {
        let mut c = self.clone();
        if let Some(n) = c.notify_mut() {
            n.url.clear();
        }
        serde_json::to_value(c).unwrap_or_default()
    }
}

fn default_access(message: String) -> AccessRule {
    AccessRule { message, ..AccessRule::default() }
}

/// What a new form starts with.
pub fn default_config(hook: &str) -> Value {
    let notify = Notify::default();
    let value = match hook {
        "start-commit" => serde_json::to_value(StartCommitCfg { rule: default_access(tr!("现在不能提交。")) }),
        "pre-commit" => serde_json::to_value(PreCommitCfg { rules: RulesConfig::default(), guard: None, dirs: vec![] }),
        "post-commit" => serde_json::to_value(PostCommitCfg {
            message_enabled: false,
            message: tr!("提交成功，版本 {rev}。", rev = "{rev}"),
            notify,
        }),
        "pre-revprop-change" => {
            serde_json::to_value(RevpropCfg { mode: "own".into(), allowed: vec![], message: tr!("只能修改自己提交的版本说明。") })
        }
        "post-revprop-change" => serde_json::to_value(PostRevpropCfg { log: true, notify }),
        "pre-lock" => serde_json::to_value(PreLockCfg {
            allowed: vec![],
            paths: vec![],
            extensions: vec![],
            forbid_steal: false,
            steal_exceptions: vec![],
            message: tr!("不能锁定这个文件。"),
        }),
        "pre-unlock" => serde_json::to_value(PreUnlockCfg { restrict: true, allowed: vec![], message: tr!("不能强行解开别人的锁。") }),
        _ => serde_json::to_value(PostLockCfg { log: true, notify }),
    };
    value.unwrap_or_default()
}

// ------------------------------------------------------------------ checking what was typed

fn principals(list: &[String]) -> Result<Vec<String>, CommandError> {
    let mut out: Vec<String> = Vec::new();
    for p in list {
        let p = p.trim();
        let ok = match p.strip_prefix('@') {
            Some(group) => users::valid_group_name(group),
            None => users::valid_user_name(p),
        };
        if !ok {
            return Err(bad(tr!("名单里的名称无效：{p}", p)));
        }
        if !out.iter().any(|x| x == p) {
            out.push(p.to_string());
        }
    }
    if out.len() > MAX_LIST {
        return Err(bad(tr!("一个名单最多写 200 项")));
    }
    Ok(out)
}

fn refusal(text: &str) -> Result<String, CommandError> {
    let text = text.replace("\r\n", "\n").trim().to_string();
    if text.is_empty() || text.chars().count() > 500 || text.contains('\0') {
        return Err(bad(tr!("拒绝说明不能为空，最多 500 个字")));
    }
    Ok(text)
}

pub(super) fn minute_of(time: &str, end: bool) -> Option<u32> {
    let (h, m) = time.split_once(':')?;
    if h.len() != 2 || m.len() != 2 || !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    ((h < 24 && m < 60) || (end && h == 24 && m == 0)).then_some(h * 60 + m)
}

fn periods(list: &[Period]) -> Result<Vec<Period>, CommandError> {
    if list.len() > 50 {
        return Err(bad(tr!("时段最多 50 个")));
    }
    list.iter()
        .map(|p| {
            let mut days = p.days.clone();
            days.sort_unstable();
            days.dedup();
            if days.is_empty() || days.iter().any(|d| !(1..=7).contains(d)) {
                return Err(bad(tr!("时段要选星期几")));
            }
            let (start, end) = (minute_of(&p.start, false), minute_of(&p.end, true));
            if start.is_none() || end.is_none() || start == end {
                return Err(bad(tr!("时段的时间无效：{from} 到 {to}", from = p.start, to = p.end)));
            }
            Ok(Period { days, start: p.start.clone(), end: p.end.clone() })
        })
        .collect()
}

fn access(rule: &AccessRule) -> Result<AccessRule, CommandError> {
    Ok(AccessRule {
        allowed: principals(&rule.allowed)?,
        exceptions: principals(&rule.exceptions)?,
        periods: periods(&rule.periods)?,
        message: refusal(&rule.message)?,
    })
}

/// A path inside the repository; `/` is the whole of it.
fn repo_path_of(path: &str) -> Result<String, CommandError> {
    let path = path.trim();
    if path == "/" {
        return Ok("/".into());
    }
    let clean = authz::protect_path(path)?;
    if clean.len() > 300 || clean.chars().any(char::is_control) {
        return Err(bad(tr!("路径无效：{path}", path)));
    }
    Ok(clean)
}

fn extensions(list: &[String]) -> Result<Vec<String>, CommandError> {
    let mut out: Vec<String> = Vec::new();
    for e in list {
        let e = e.trim().trim_start_matches("*.").trim_start_matches('.').to_ascii_lowercase();
        if e.is_empty() {
            continue;
        }
        if e.len() > 32 || !e.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '+' | '-' | '~')) {
            return Err(bad(tr!("扩展名无效：{e}", e)));
        }
        if !out.contains(&e) {
            out.push(e);
        }
    }
    if out.len() > 100 {
        return Err(bad(tr!("扩展名最多写 100 个")));
    }
    Ok(out)
}

/// The address of a group robot. It is secret: no error repeats it.
pub(super) fn check_url(url: &str) -> Result<String, CommandError> {
    let url = url.trim();
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    let host = rest.map(|r| r.split(['/', '?', '#']).next().unwrap_or(""));
    if url.len() > 2000 || host.is_none_or(str::is_empty) || !url.bytes().all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\') {
        return Err(bad(tr!("通知地址无效：要写完整的 http 或 https 地址，不能有空格和引号")));
    }
    Ok(url.to_string())
}

fn notify(n: &Notify) -> Result<Notify, CommandError> {
    let url = if n.enabled || !n.url.trim().is_empty() { check_url(&n.url)? } else { String::new() };
    Ok(Notify { enabled: n.enabled, url })
}

fn dir_rules(list: &[DirRule]) -> Result<Vec<DirRule>, CommandError> {
    if list.len() > MAX_DIR_RULES {
        return Err(bad(tr!("目录规则最多 100 条")));
    }
    let mut ids: Vec<String> = Vec::new();
    list.iter()
        .enumerate()
        .map(|(i, r)| {
            let name = r.name.trim().to_string();
            if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
                return Err(bad(tr!("规则名称不能为空，只能写一行，最多 100 个字")));
            }
            let mut id = r.id.trim().to_string();
            if id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) {
                return Err(bad(tr!("规则的编号无效")));
            }
            if id.is_empty() || ids.contains(&id) {
                id = format!("rule-{}-{}", unix_now(), i + 1);
            }
            ids.push(id.clone());
            Ok(DirRule { id, enabled: r.enabled, name, path: repo_path_of(&r.path)?, recursive: r.recursive, rule: access(&r.rule)? })
        })
        .collect()
}

/// Check and normalize the settings of one check script.
pub fn validate_check(cfg: CheckCfg) -> Result<CheckCfg, CommandError> {
    Ok(match cfg {
        CheckCfg::StartCommit(c) => CheckCfg::StartCommit(StartCommitCfg { rule: access(&c.rule)? }),
        CheckCfg::Dirs(rules) => CheckCfg::Dirs(dir_rules(&rules)?),
        CheckCfg::Revprop(c) => {
            if !["own", "listed", "own_or_listed"].contains(&c.mode.as_str()) {
                return Err(bad(tr!("请选择谁可以修改提交说明")));
            }
            CheckCfg::Revprop(RevpropCfg { mode: c.mode, allowed: principals(&c.allowed)?, message: refusal(&c.message)? })
        }
        CheckCfg::PreLock(c) => {
            if c.paths.len() > MAX_LIST {
                return Err(bad(tr!("一个名单最多写 200 项")));
            }
            let mut paths = Vec::new();
            for p in c.paths.iter().filter(|p| !p.trim().is_empty()) {
                paths.push(repo_path_of(p)?);
            }
            paths.dedup();
            CheckCfg::PreLock(PreLockCfg {
                allowed: principals(&c.allowed)?,
                paths,
                extensions: extensions(&c.extensions)?,
                forbid_steal: c.forbid_steal,
                steal_exceptions: principals(&c.steal_exceptions)?,
                message: refusal(&c.message)?,
            })
        }
        CheckCfg::PreUnlock(c) => CheckCfg::PreUnlock(PreUnlockCfg {
            restrict: c.restrict,
            allowed: principals(&c.allowed)?,
            message: refusal(&c.message)?,
        }),
        CheckCfg::PostCommit(c) => {
            let message = if c.message_enabled {
                hook_message::validate(&MessageConfig { message: c.message })?.message
            } else {
                c.message.replace("\r\n", "\n").trim().chars().take(500).filter(|ch| *ch != '\0').collect()
            };
            CheckCfg::PostCommit(PostCommitCfg { message_enabled: c.message_enabled, message, notify: notify(&c.notify)? })
        }
        CheckCfg::PostRevprop(c) => CheckCfg::PostRevprop(PostRevpropCfg { log: c.log, notify: notify(&c.notify)? }),
        CheckCfg::PostLock(c) => CheckCfg::PostLock(PostLockCfg { log: c.log, notify: notify(&c.notify)? }),
    })
}

fn parse_form<T: serde::de::DeserializeOwned>(config: &Value) -> Result<T, CommandError> {
    // The serde message may quote what was typed, the notification address included.
    serde_json::from_value(config.clone()).map_err(|_| bad(tr!("表单内容无效")))
}

fn check_hook(hook: &str) -> Result<(), CommandError> {
    if hook_files::STANDARD.contains(&hook) {
        Ok(())
    } else {
        Err(bad(tr!("不是标准钩子：{hook}", hook)))
    }
}

// ------------------------------------------------------------------ the files of a repository

pub(super) struct HookDir<'a> {
    pub env: &'a Env,
    pub repo: PathBuf,
    pub dir: PathBuf,
    pub platform: &'static str,
    pub names: Vec<String>,
}

pub(super) fn marker_of(hook: &str) -> &'static str {
    match hook {
        "pre-commit" => CHAIN_MARKER,
        "post-commit" => hook_message::POST_MARKER,
        _ => HOOK_MARKER,
    }
}

impl<'a> HookDir<'a> {
    pub fn open(env: &'a Env, repo: &str) -> NodeResult<HookDir<'a>> {
        let repo = require_repo(env, repo)?;
        let dir = repo.join("hooks");
        let names = env.node.list_dir(&dir).unwrap_or_default().into_iter().filter(|e| !e.is_dir).map(|e| e.name).collect();
        Ok(HookDir { env, repo, dir, platform: env.node.platform(), names })
    }

    pub fn has(&self, name: &str) -> bool {
        self.names.iter().any(|n| n == name)
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    pub fn text(&self, name: &str) -> Option<String> {
        if !self.has(name) {
            return None;
        }
        hooks::file_text(self.env, &self.path(name))
    }

    pub fn front(&self, hook: &str) -> String {
        if self.platform == "windows" {
            format!("{hook}.bat")
        } else {
            hook.to_string()
        }
    }

    /// Whether `name` is OpenSvn's entry script of `hook`.
    fn ours(&self, name: &str, hook: &str) -> bool {
        self.text(name).is_some_and(|t| t.contains(marker_of(hook)))
    }

    pub fn active_ours(&self, hook: &str) -> bool {
        self.ours(&self.front(hook), hook)
    }

    pub fn off_ours(&self, hook: &str) -> bool {
        self.ours(&hooks::disabled_name(&self.front(hook)), hook)
    }

    /// The user's own active script of `hook`.
    pub fn own_script(&self, hook: &str) -> Option<String> {
        hooks::existing_hook(self.env, &self.dir, hook, marker_of(hook)).map(|(n, _)| n)
    }

    pub fn own_disabled(&self, hook: &str) -> bool {
        hooks::extensions(self.platform).iter().any(|ext| self.has(&hooks::disabled_name(&format!("{hook}{ext}"))))
    }

    pub fn local(&self, hook: &str) -> Option<String> {
        hooks::chained_local(self.env, &self.names, hook)
    }

    /// The settings of a check script, the address read from its own file.
    pub fn check_config(&self, key: &str) -> Option<(CheckCfg, String)> {
        let (value, svnlook) = scripts::parse_conf(self.platform, key, &self.text(&scripts::conf_name(key))?)?;
        let mut cfg = CheckCfg::from_value(key, value).ok()?;
        if let Some(n) = cfg.notify_mut() {
            n.url = self.text(&scripts::url_name(key)).map(|u| u.trim().to_string()).unwrap_or_default();
        }
        Some((cfg, svnlook))
    }

    /// The check script and its settings, when they differ from what OpenSvn writes.
    pub fn check_modified(&self, key: &str) -> Vec<String> {
        let mut out = Vec::new();
        let script = scripts::script_name(self.platform, key);
        let conf = scripts::conf_name(key);
        match self.text(&script) {
            Some(t) if t == scripts::check_text(self.platform, key) => {}
            _ => out.push(script),
        }
        let kept = self.check_config(key);
        let same = kept.as_ref().is_some_and(|(cfg, svnlook)| {
            self.text(&conf).is_some_and(|t| t == scripts::conf_text(self.platform, key, cfg, svnlook))
        });
        if !same {
            out.push(conf);
        }
        if kept.is_some_and(|(c, _)| c.notify().is_some_and(|n| n.enabled && n.url.is_empty())) {
            out.push(scripts::url_name(key));
        }
        out
    }

    pub fn guard_config(&self) -> Option<HookConfig> {
        let text = self.text(hooks::CONF_NAME)?;
        let parsed = if self.platform == "windows" { hooks::parse_windows_conf(&text) } else { hooks::parse_unix_conf(&text) };
        parsed.map(|(c, _)| c)
    }

    pub fn rules_config(&self) -> Option<RulesConfig> {
        let text = self.text(hook_rules::RULES_CONF)?;
        let parsed = if self.platform == "windows" { hook_rules::parse_windows_conf(&text) } else { hook_rules::parse_unix_conf(&text) };
        parsed.map(|(c, _)| c)
    }

    pub fn dirs_config(&self) -> Option<Vec<DirRule>> {
        match self.check_config(DIRS)? {
            (CheckCfg::Dirs(d), _) => Some(d),
            _ => None,
        }
    }

    /// Whether the post-commit chain (on or off) prints the message / runs the notification.
    pub fn post_parts(&self) -> (bool, bool) {
        hook_message::chain_parts(self.env, &self.dir)
    }

    /// The settings files of `hook` that are there but cannot be read, whatever the chain says.
    fn unreadable(&self, hook: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut check = |name: String, readable: bool| {
            if self.has(&name) && !readable {
                out.push(name);
            }
        };
        match hook {
            "pre-commit" => {
                check(hooks::CONF_NAME.into(), self.guard_config().is_some());
                check(hook_rules::RULES_CONF.into(), self.rules_config().is_some());
                check(scripts::conf_name(DIRS), self.dirs_config().is_some());
            }
            "post-commit" => {
                check(hook_message::MESSAGE_CONF.into(), hook_message::read_config(self.env, &self.dir).is_some());
                check(scripts::conf_name(hook), self.check_config(hook).is_some());
            }
            _ => check(scripts::conf_name(hook), self.check_config(hook).is_some()),
        }
        out
    }

    /// The settings of `hook` as OpenSvn's files say. A part of pre-commit or post-commit that
    /// cannot be read has its default (`modified` names the file), so that restoring the form
    /// keeps the other parts; any other hook has None.
    fn config_of(&self, hook: &str) -> Option<Value> {
        let value = match hook {
            "pre-commit" => {
                let chained = hooks::all_chained(self.env, &self.dir);
                let guard = if chained.guard { self.guard_config() } else { None };
                let rules = if chained.rules { self.rules_config() } else { None }.unwrap_or_default();
                let dirs = if chained.dirs { self.dirs_config() } else { None }.unwrap_or_default();
                serde_json::to_value(PreCommitCfg { rules, guard, dirs })
            }
            "post-commit" => {
                let (message_on, script) = self.post_parts();
                let kept = match self.check_config(hook) {
                    Some((CheckCfg::PostCommit(c), _)) if script => Some(c),
                    _ => None,
                };
                let message = if message_on {
                    hook_message::read_config(self.env, &self.dir).map(|c| c.message)
                } else {
                    kept.as_ref().map(|c| c.message.clone())
                };
                let message = message.unwrap_or_else(|| default_config(hook)["message"].as_str().unwrap_or_default().to_string());
                // The address has a file of its own: it stays when the settings cannot be read.
                let notify = kept.map(|c| c.notify).unwrap_or_else(|| {
                    let url = if script { self.text(&scripts::url_name(hook)) } else { None };
                    Notify { url: url.map(|u| u.trim().to_string()).unwrap_or_default(), ..Notify::default() }
                });
                serde_json::to_value(PostCommitCfg { message_enabled: message_on, message, notify })
            }
            _ => serde_json::to_value(self.check_config(hook)?.0),
        };
        value.ok()
    }

    /// OpenSvn's files of `hook` that were edited by hand or cannot be read.
    pub fn modified(&self, hook: &str) -> Vec<String> {
        match hook {
            "pre-commit" => {
                let chained = hooks::all_chained(self.env, &self.dir);
                let mut out = Vec::new();
                if chained.guard {
                    let name = if self.platform == "windows" { hooks::GUARD_PS1 } else { hooks::GUARD_SH };
                    if !self.has(name) || hooks::guard_modified(self.env, &self.dir) {
                        out.push(name.to_string());
                    }
                    if self.guard_config().is_none() {
                        out.push(hooks::CONF_NAME.to_string());
                    }
                }
                if chained.rules {
                    let name = hook_rules::script_name(self.platform);
                    if self.text(name).is_none_or(|t| t != hook_rules::script_text(self.platform)) {
                        out.push(name.to_string());
                    }
                    if self.rules_config().is_none() {
                        out.push(hook_rules::RULES_CONF.to_string());
                    }
                }
                if chained.dirs {
                    out.extend(self.check_modified(DIRS));
                }
                out.extend(hooks::modified_chains(self.env, &self.dir));
                out
            }
            "post-commit" => {
                let (message_on, script) = self.post_parts();
                let mut out = hook_message::modified(self.env, &self.dir);
                if message_on {
                    let name = hook_message::script_name(self.platform);
                    if !self.has(name) {
                        out.push(name.to_string());
                    }
                    if hook_message::read_config(self.env, &self.dir).is_none() {
                        out.push(hook_message::MESSAGE_CONF.to_string());
                    }
                }
                if script {
                    out.extend(self.check_modified(hook));
                }
                out
            }
            _ => {
                let front = self.front(hook);
                let mut out = Vec::new();
                let expected = scripts::entry_text(self.platform, hook);
                for name in [front.clone(), hooks::disabled_name(&front)] {
                    if self.ours(&name, hook) && self.text(&name).as_deref() != Some(expected.as_str()) {
                        out.push(name);
                    }
                }
                if self.active_ours(hook) || self.off_ours(hook) {
                    out.extend(self.check_modified(hook));
                }
                out
            }
        }
    }

    /// The files OpenSvn's hook of `hook` runs or reads.
    fn files_of(&self, hook: &str) -> Vec<(String, u32)> {
        let mut out = vec![(self.front(hook), 0o105)];
        let mut check = |key: &str| {
            out.push((scripts::script_name(self.platform, key), 0o105));
            out.push((scripts::conf_name(key), 0o004));
        };
        match hook {
            "pre-commit" => {
                let c = hooks::all_chained(self.env, &self.dir);
                if c.dirs {
                    check(DIRS);
                }
                if c.guard {
                    out.push((hooks::GUARD_SH.into(), 0o105));
                    out.push((hooks::CONF_NAME.into(), 0o004));
                }
                if c.rules {
                    out.push((hook_rules::RULES_SH.into(), 0o105));
                    out.push((hook_rules::RULES_CONF.into(), 0o004));
                }
            }
            "post-commit" => {
                let (message, script) = self.post_parts();
                if script {
                    check(hook);
                }
                if message {
                    out.push((hook_message::MESSAGE_SH.into(), 0o105));
                    out.push((hook_message::MESSAGE_CONF.into(), 0o004));
                }
            }
            _ => check(hook),
        }
        out.retain(|(n, _)| self.has(n));
        out
    }
}

// ------------------------------------------------------------------ state

#[derive(Debug, Clone, Serialize)]
pub struct FormError {
    pub file: String,
    pub line: Option<u32>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LastNotify {
    pub ok: bool,
    pub time: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HookForm {
    pub hook: String,
    /// `active`, `no_rule`, `error`, `sample`, `manual`, `custom`, `disabled` or `none`.
    pub state: String,
    pub config: Option<Value>,
    pub defaults: Value,
    /// The repository's own script that runs after the rules (`<hook>.local`).
    pub local_script: Option<String>,
    pub modified: Vec<String>,
    pub error: Option<FormError>,
    pub permission_issues: Vec<String>,
    pub last_notify: Option<LastNotify>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FormUser {
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FormGroup {
    pub name: String,
    /// Nested groups and aliases resolved.
    pub members: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HookForms {
    pub platform: String,
    pub hooks: Vec<HookForm>,
    pub users: Vec<FormUser>,
    pub groups: Vec<FormGroup>,
    pub accounts_error: Option<String>,
    pub server_time: String,
}

/// Why a notification failed, from the code the scripts record. Never holds the address.
pub(super) fn notify_reason(code: &str) -> String {
    let (kind, detail) = code.split_once(':').unwrap_or((code, ""));
    match kind {
        "timeout" => tr!("连接超时（5 秒）"),
        "curl" => tr!("连不上通知地址（curl 退出码 {detail}）", detail),
        "http" => tr!("对方返回 HTTP {detail}", detail),
        "reply" => tr!("机器人返回错误代码 {detail}", detail),
        "nocurl" => tr!("仓库所在的机器没有 curl"),
        "nourl" => tr!("读不到保存通知地址的文件"),
        "connect" => tr!("连不上通知地址"),
        _ => tr!("发送失败"),
    }
}

/// `+0800` -> `+08:00`.
fn with_colon(stamp: &str) -> String {
    let bytes = stamp.as_bytes();
    let n = bytes.len();
    if n > 5 && stamp.is_char_boundary(n - 2) && matches!(bytes[n - 5], b'+' | b'-') {
        return format!("{}:{}", &stamp[..n - 2], &stamp[n - 2..]);
    }
    stamp.to_string()
}

fn last_notify(d: &HookDir, hook: &str) -> Option<LastNotify> {
    if !scripts::is_post(hook) {
        return None;
    }
    let text = d.env.read_text(&d.repo.join(LOG_DIR).join(format!("{hook}.notify"))).ok()?;
    let mut parts = text.trim_end_matches(['\r', '\n']).split('\t');
    let ok = parts.next()? == "ok";
    let time = with_colon(parts.next()?);
    let code = parts.next().unwrap_or("");
    Some(LastNotify { ok, time, error: (!ok).then(|| notify_reason(code)) })
}

/// Whether this hook writes records or results into the log directory.
fn writes_logs(d: &HookDir, hook: &str) -> bool {
    let on = |log: bool, n: &Notify| log || n.enabled;
    match d.check_config(hook) {
        Some((CheckCfg::PostCommit(c), _)) => d.post_parts().1 && c.notify.enabled,
        Some((CheckCfg::PostRevprop(c), _)) => on(c.log, &c.notify),
        Some((CheckCfg::PostLock(c), _)) => on(c.log, &c.notify),
        _ => false,
    }
}

fn permission_issues(d: &HookDir, hook: &str) -> Vec<String> {
    let mut out = Vec::new();
    if d.platform == "windows" || !d.active_ours(hook) {
        return out;
    }
    for (name, need) in d.files_of(hook) {
        if d.env.node.file_mode(&d.path(&name)).is_some_and(|m| m & need != need) {
            out.push(name);
        }
    }
    if scripts::is_post(hook) && writes_logs(d, hook) {
        // Whoever can write the repository (`db`) must be able to write the records.
        let logs = d.repo.join(LOG_DIR);
        let wanted = d.env.node.file_mode(&d.repo.join("db")).map(|m| m & 0o222 | 0o200).unwrap_or(0o200);
        let short = |path: &Path, wanted: u32| d.env.node.file_mode(path).is_some_and(|m| m & wanted != wanted);
        if !d.env.node.is_dir(&logs) || short(&logs, wanted) {
            out.push(LOG_DIR.to_string());
        } else {
            let file = logs.join(format!("{hook}.log"));
            if d.env.node.is_dir(&file) || (d.env.node.exists(&file) && short(&file, 0o200)) {
                out.push(format!("{LOG_DIR}/{hook}.log"));
            }
        }
    }
    out
}

/// The first syntax error among `names`.
fn syntax_error(d: &HookDir, names: &[String]) -> Option<FormError> {
    if d.platform == "windows" {
        return None;
    }
    for name in names {
        let Ok(bytes) = d.env.node.read(&d.path(name)) else { continue };
        if bytes.len() > 1024 * 1024 || bytes.contains(&0) {
            continue;
        }
        let Ok(check) = hook_files::check_bytes(d.env, &bytes) else { continue };
        if let Some(e) = check.errors.into_iter().next() {
            return Some(FormError { file: name.clone(), line: e.line, message: e.message });
        }
    }
    None
}

fn no_rule(hook: &str, config: &Value) -> bool {
    let is = |v: &Value| v.as_bool() == Some(true);
    let empty = |v: &Value| v.as_array().is_none_or(Vec::is_empty);
    match hook {
        "pre-commit" => {
            let rules = config["rules"].as_object().is_some_and(|m| m.values().any(|r| is(&r["enabled"])));
            let dirs = config["dirs"].as_array().is_some_and(|a| a.iter().any(|r| is(&r["enabled"])));
            config["guard"].is_null() && !rules && !dirs
        }
        "post-commit" => !is(&config["message_enabled"]) && !is(&config["notify"]["enabled"]),
        "pre-lock" => ["allowed", "paths", "extensions"].iter().all(|k| empty(&config[*k])) && !is(&config["forbid_steal"]),
        "pre-unlock" => !is(&config["restrict"]),
        "post-revprop-change" | "post-lock" | "post-unlock" => !is(&config["log"]) && !is(&config["notify"]["enabled"]),
        _ => false,
    }
}

fn form(d: &HookDir, hook: &str) -> HookForm {
    let mut out = HookForm {
        hook: hook.to_string(),
        state: "none".into(),
        config: None,
        defaults: default_config(hook),
        local_script: None,
        modified: vec![],
        error: None,
        permission_issues: vec![],
        last_notify: None,
    };
    let (active, off) = (d.active_ours(hook), d.off_ours(hook));
    if active || off {
        out.config = d.config_of(hook);
        out.modified = d.modified(hook);
        out.local_script = d.local(hook);
        out.last_notify = last_notify(d, hook);
    }
    if active {
        let mut checked = vec![d.front(hook)];
        checked.extend(d.files_of(hook).into_iter().map(|(n, _)| n).filter(|n| n.ends_with(".sh")));
        checked.extend(out.local_script.clone());
        out.error = syntax_error(d, &checked);
        out.permission_issues = permission_issues(d, hook);
        out.state = if out.error.is_some() {
            "error"
        } else if !out.modified.is_empty() || out.config.is_none() {
            "manual"
        } else if out.config.as_ref().is_some_and(|c| no_rule(hook, c)) {
            "no_rule"
        } else {
            "active"
        }
        .into();
    } else if off {
        out.state = "disabled".into();
    } else if let Some(name) = d.own_script(hook) {
        if hooks::is_pristine_sample(d.env, &d.dir, hook, &name) {
            out.state = "sample".into();
        } else {
            out.error = syntax_error(d, &[name]);
            out.state = if out.error.is_some() { "error" } else { "custom" }.into();
        }
    } else if d.own_disabled(hook) {
        out.state = "disabled".into();
    }
    out
}

/// The repository's accounts and groups, as its svnserve.conf names the files.
fn accounts(d: &HookDir) -> (Vec<FormUser>, Vec<FormGroup>, Option<String>) {
    let conf = repos::conf_of(d.env, &d.repo);
    let file = |key: &str| conf.get(key).filter(|v| !v.is_empty()).map(|v| repos::resolve_conf_path(&d.repo, v));
    let mut error = None;
    let mut list = Vec::new();
    match file("password-db").map(|p| d.env.read_text(&p)) {
        Some(Ok(text)) => {
            for (name, disabled) in users::passwd_entries(&text) {
                if !list.iter().any(|u: &FormUser| u.name == name) {
                    list.push(FormUser { name, enabled: !disabled });
                }
            }
        }
        Some(Err(e)) => error = Some(e.message),
        None => error = Some(tr!("仓库的 svnserve.conf 没有设置 password-db")),
    }
    let mut groups = Vec::new();
    if let Some(path) = file("groups-db").or_else(|| file("authz-db")) {
        match d.env.read_text(&path) {
            Ok(text) => {
                let parsed = authz::parse(&text);
                let aliases: HashMap<&str, &str> = parsed.aliases.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
                for g in &parsed.groups {
                    let mut members = Vec::new();
                    let mut seen = vec![g.name.as_str()];
                    let mut queue: Vec<&str> = g.members.iter().map(String::as_str).collect();
                    let mut at = 0;
                    while at < queue.len() {
                        let m = queue[at];
                        at += 1;
                        if let Some(sub) = m.strip_prefix('@') {
                            if !seen.contains(&sub) {
                                seen.push(sub);
                                if let Some(s) = parsed.groups.iter().find(|x| x.name == sub) {
                                    queue.extend(s.members.iter().map(String::as_str));
                                }
                            }
                            continue;
                        }
                        let name = match m.strip_prefix('&') {
                            Some(alias) => match aliases.get(alias) {
                                Some(v) => v,
                                None => continue,
                            },
                            None => m,
                        };
                        if !members.iter().any(|x| x == name) {
                            members.push(name.to_string());
                        }
                    }
                    groups.push(FormGroup { name: g.name.clone(), members });
                }
            }
            Err(e) => error = Some(e.message),
        }
    }
    (list, groups, error)
}

/// The server's local time, `2026-12-23T14:35:00+08:00`.
fn server_time(env: &Env) -> String {
    if env.node.platform() != "windows" {
        let told = run_simple(env.node.as_ref(), Path::new("/bin/date"), &["+%Y-%m-%dT%H:%M:%S%z"], RUN_TIMEOUT);
        if let Some(out) = told.ok().filter(|o| o.success()) {
            return with_colon(out.stdout.trim());
        }
    }
    let now = unix_now();
    let c = local_civil(now);
    let local = days_from_civil(c.year, c.month, c.day) * 86400 + c.hour as i64 * 3600 + c.minute as i64 * 60 + c.second as i64;
    let offset = local - now;
    let (sign, o) = if offset < 0 { ('-', -offset) } else { ('+', offset) };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{sign}{:02}:{:02}",
        c.year,
        c.month,
        c.day,
        c.hour,
        c.minute,
        c.second,
        o / 3600,
        o % 3600 / 60
    )
}

pub fn get(env: &Env, repo: &str) -> NodeResult<HookForms> {
    let d = HookDir::open(env, repo)?;
    let (users, groups, accounts_error) = accounts(&d);
    Ok(HookForms {
        platform: if d.platform == "windows" { "windows" } else { "unix" }.into(),
        hooks: hook_files::STANDARD.iter().map(|h| form(&d, h)).collect(),
        users,
        groups,
        accounts_error,
        server_time: server_time(env),
    })
}

// ------------------------------------------------------------------ saving and removing

#[derive(Debug, Clone, Serialize)]
pub struct FormChanged {
    pub saved: bool,
    /// Nothing was written: the files in `modified` were edited by hand.
    pub needs_confirm: bool,
    pub modified: Vec<String>,
    pub forms: HookForms,
}

/// A file of `hooks/` as it was before a change.
struct Kept {
    name: String,
    data: Vec<u8>,
    mode: Option<u32>,
}

/// The files a change of `hook` may touch (backups stay as they are).
fn snapshot(env: &Env, dir: &Path, hook: &str) -> NodeResult<Vec<Kept>> {
    let mut out = Vec::new();
    for e in env.node.list_dir(dir)? {
        let ours = e.name.starts_with(hook) || e.name.starts_with("opensvn-");
        if e.is_dir || !ours || e.name.contains(".bak-") || e.name.ends_with(".tmpl") {
            continue;
        }
        let path = dir.join(&e.name);
        let data = env.node.read(&path)?;
        out.push(Kept { mode: env.node.file_mode(&path), name: e.name, data });
    }
    Ok(out)
}

/// Put `hooks/` back the way `before` says. Returns the first failure.
fn restore(env: &Env, dir: &Path, hook: &str, before: &[Kept]) -> NodeResult<()> {
    let now = snapshot(env, dir, hook)?;
    let mut new: Vec<&Kept> = now.iter().filter(|n| !before.iter().any(|b| b.name == n.name)).collect();
    let mut result = Ok(());
    let mut keep = |r: NodeResult<()>| {
        if result.is_ok() {
            result = r;
        }
    };
    // A renamed file goes back by renaming (a symbolic link stays one).
    for b in before {
        if now.iter().any(|n| n.name == b.name) {
            continue;
        }
        if let Some(at) = new.iter().position(|n| n.data == b.data) {
            let from = new.remove(at);
            keep(env.node.rename(&dir.join(&from.name), &dir.join(&b.name)));
        }
    }
    for n in new {
        keep(env.node.remove_file(&dir.join(&n.name)));
    }
    let after = snapshot(env, dir, hook)?;
    for b in before {
        let path = dir.join(&b.name);
        if after.iter().any(|a| a.name == b.name && a.data == b.data && a.mode == b.mode) {
            continue;
        }
        keep(env.node.write_atomic(&path, &b.data));
        if let Some(mode) = b.mode {
            keep(env.node.set_mode(&path, mode));
        }
    }
    result
}

/// Run `change`; if it fails, `hooks/` is as before.
fn all_or_nothing(env: &Env, dir: &Path, hook: &str, change: impl FnOnce() -> NodeResult<()>) -> NodeResult<()> {
    let before = snapshot(env, dir, hook)?;
    change().map_err(|mut e| {
        if let Err(undo) = restore(env, dir, hook, &before) {
            e.message = tr!("{message}\n而且没能恢复原样，请检查 hooks 目录：{undo}", message = e.message, undo = undo.message);
        }
        e
    })
}

fn write_file(env: &Env, path: &Path, data: &[u8], mode: u32) -> NodeResult<()> {
    env.node.write_atomic(path, data)?;
    env.node.set_mode(path, mode)
}

fn remove_if_there(env: &Env, path: &Path) -> NodeResult<()> {
    if env.node.exists(path) {
        env.node.remove_file(path)?;
    }
    Ok(())
}

/// Write the check script of `key`, its settings and its address.
fn write_check(env: &Env, dir: &Path, key: &str, cfg: &CheckCfg, svnlook: &str) -> NodeResult<()> {
    let platform = env.node.platform();
    write_file(env, &dir.join(scripts::script_name(platform, key)), scripts::check_text(platform, key).as_bytes(), 0o755)?;
    write_file(env, &dir.join(scripts::conf_name(key)), scripts::conf_text(platform, key, cfg, svnlook).as_bytes(), 0o644)?;
    let url = dir.join(scripts::url_name(key));
    match cfg.notify().filter(|n| !n.url.is_empty()) {
        Some(n) => {
            env.node.write_atomic(&url, n.url.as_bytes())?;
            env.node.set_private(&url)
        }
        None => remove_if_there(env, &url),
    }
}

fn remove_check(env: &Env, dir: &Path, key: &str) -> NodeResult<()> {
    for name in [scripts::script_name(env.node.platform(), key), scripts::conf_name(key), scripts::url_name(key)] {
        remove_if_there(env, &dir.join(name))?;
    }
    Ok(())
}

/// A script that lets everything through, as OpenSvn wrote it, is not worth keeping behind the
/// rules: it is only backed up.
fn drop_default(env: &Env, dir: &Path, hook: &str) -> NodeResult<()> {
    if let Some((name, _)) = hooks::existing_hook(env, dir, hook, marker_of(hook)) {
        let text = hooks::file_text(env, &dir.join(&name)).map(|t| t.replace("\r\n", "\n"));
        if text == Some(hook_defaults::script(env.node.platform(), hook)) {
            hooks::backup_file(env, dir, &name)?;
            env.node.remove_file(&dir.join(&name))?;
        }
    }
    Ok(())
}

/// Remove OpenSvn's entry script of a hook (on or off) and put the repository's own one back.
fn remove_entry(env: &Env, dir: &Path, hook: &str) -> NodeResult<()> {
    let platform = env.node.platform();
    let front = if platform == "windows" { format!("{hook}.bat") } else { hook.to_string() };
    let marker = marker_of(hook);
    for (name, active) in [(front.clone(), true), (hooks::disabled_name(&front), false)] {
        let path = dir.join(&name);
        if !hooks::file_text(env, &path).is_some_and(|t| t.contains(marker)) {
            continue;
        }
        env.node.remove_file(&path)?;
        for ext in hooks::extensions(platform) {
            let local = dir.join(format!("{hook}.local{ext}"));
            let own = format!("{hook}{ext}");
            let target = dir.join(if active { own } else { hooks::disabled_name(&own) });
            if env.node.exists(&local) && !env.node.exists(&target) {
                env.node.rename(&local, &target)?;
            }
        }
    }
    Ok(())
}

/// Copy the files edited by hand aside before they are written over (never the address).
fn keep_edits(d: &HookDir, edited: &[String]) -> NodeResult<()> {
    for name in edited {
        if d.has(name) && !name.ends_with(".url") {
            hooks::backup_file(d.env, &d.dir, name)?;
        }
    }
    Ok(())
}

fn svnlook(env: &Env) -> NodeResult<String> {
    Ok(super::tools::require(env.node.as_ref(), "svnlook")?.path)
}

/// What a save writes, once everything typed has been checked.
type Change = Box<dyn FnOnce(&HookDir) -> NodeResult<()>>;

fn save_pre_commit(env: &Env, repo: &str, config: &Value) -> NodeResult<Change> {
    let cfg: PreCommitCfg = parse_form(config)?;
    let guard = match &cfg.guard {
        Some(g) => {
            if g.admins.iter().any(|a| a.trim().starts_with('@')) {
                return Err(bad(tr!("合并检查的名单只能写账号，不能写组")));
            }
            Some(hooks::validate(g)?)
        }
        None => None,
    };
    let any_rule = cfg.rules.require_message.enabled
        || cfg.rules.ticket.enabled
        || cfg.rules.max_file_size.enabled
        || cfg.rules.forbidden_extensions.enabled;
    let rules = if any_rule { Some(hook_rules::prepare(env, repo, &cfg.rules)?.1) } else { None };
    let CheckCfg::Dirs(dirs) = validate_check(CheckCfg::Dirs(cfg.dirs))? else { return Err(bad(tr!("表单内容无效"))) };
    let svnlook = svnlook(env)?;
    Ok(Box::new(move |d: &HookDir| {
        let (env, dir, platform) = (d.env, &d.dir, d.platform);
        let want = Chained { guard: guard.is_some(), rules: rules.is_some(), dirs: !dirs.is_empty() };
        let any = want.guard || want.rules || want.dirs;
        if any {
            drop_default(env, dir, "pre-commit")?;
            hooks::check_can_chain(env, dir, "pre-commit", CHAIN_MARKER)?;
        }
        match &guard {
            Some(cfg) => {
                for f in hooks::generate(platform, cfg, &svnlook).into_iter().filter(|f| f.role != "chain") {
                    write_file(env, &dir.join(&f.name), f.content.as_bytes(), if f.role == "config" { 0o644 } else { 0o755 })?;
                }
            }
            None => {
                for name in [hooks::GUARD_SH, hooks::GUARD_PS1, hooks::CONF_NAME] {
                    remove_if_there(env, &dir.join(name))?;
                }
            }
        }
        match &rules {
            Some(files) => {
                for f in files.iter().filter(|f| f.role != "chain") {
                    write_file(env, &dir.join(&f.name), f.content.as_bytes(), if f.role == "config" { 0o644 } else { 0o755 })?;
                }
            }
            None => {
                for name in [hook_rules::RULES_SH, hook_rules::RULES_PS1, hook_rules::RULES_CONF] {
                    remove_if_there(env, &dir.join(name))?;
                }
            }
        }
        if want.dirs {
            write_check(env, dir, DIRS, &CheckCfg::Dirs(dirs), &svnlook)?;
        } else {
            remove_check(env, dir, DIRS)?;
        }
        if any {
            hooks::install_chain(env, dir, want)
        } else {
            hooks::shrink_chain(env, dir, want)
        }
    }))
}

fn save_post_commit(env: &Env, config: &Value) -> NodeResult<Change> {
    let CheckCfg::PostCommit(cfg) = validate_check(CheckCfg::PostCommit(parse_form(config)?))? else {
        return Err(bad(tr!("表单内容无效")));
    };
    let svnlook = svnlook(env)?;
    Ok(Box::new(move |d: &HookDir| {
        let (env, dir, platform) = (d.env, &d.dir, d.platform);
        // Without the notification the chain is the one earlier releases wrote.
        let message = cfg.message_enabled;
        let script = cfg.notify.enabled || !cfg.notify.url.is_empty() || !message;
        drop_default(env, dir, "post-commit")?;
        hooks::check_can_chain(env, dir, "post-commit", hook_message::POST_MARKER)?;
        if message {
            let files = hook_message::generate(platform, &MessageConfig { message: cfg.message.clone() }, &svnlook);
            for f in files.iter().filter(|f| f.role != "chain") {
                write_file(env, &dir.join(&f.name), f.content.as_bytes(), if f.role == "config" { 0o644 } else { 0o755 })?;
            }
        } else {
            for name in [hook_message::MESSAGE_SH, hook_message::MESSAGE_PS1, hook_message::MESSAGE_CONF] {
                remove_if_there(env, &dir.join(name))?;
            }
        }
        if script {
            write_check(env, dir, "post-commit", &CheckCfg::PostCommit(cfg), &svnlook)?;
        } else {
            remove_check(env, dir, "post-commit")?;
        }
        hooks::move_aside(env, dir, "post-commit", hook_message::POST_MARKER)?;
        hook_message::write_chain(env, dir, message, script)
    }))
}

fn save_other(env: &Env, hook: &str, config: &Value) -> NodeResult<Change> {
    let cfg = CheckCfg::from_value(hook, config.clone()).map_err(|_| bad(tr!("表单内容无效")))?;
    let cfg = validate_check(cfg)?;
    // start-commit and pre-lock decide without reading the repository.
    let svnlook = if matches!(hook, "start-commit" | "pre-lock") { String::new() } else { svnlook(env)? };
    let hook = hook.to_string();
    Ok(Box::new(move |d: &HookDir| {
        let (env, dir, platform) = (d.env, &d.dir, d.platform);
        drop_default(env, dir, &hook)?;
        hooks::check_can_chain(env, dir, &hook, HOOK_MARKER)?;
        write_check(env, dir, &hook, &cfg, &svnlook)?;
        hooks::move_aside(env, dir, &hook, HOOK_MARKER)?;
        let front = d.front(&hook);
        write_file(env, &dir.join(&front), scripts::entry_text(platform, &hook).as_bytes(), 0o755)?;
        let off = dir.join(hooks::disabled_name(&front));
        if hooks::file_text(env, &off).is_some_and(|t| t.contains(HOOK_MARKER)) {
            env.node.remove_file(&off)?;
        }
        Ok(())
    }))
}

fn changed(env: &Env, repo: &str, saved: bool, modified: Vec<String>) -> NodeResult<FormChanged> {
    Ok(FormChanged { saved, needs_confirm: !saved, modified, forms: get(env, repo)? })
}

/// Save the form of `hook` (which also switches it on).
pub fn save(env: &Env, repo: &str, hook: &str, config: &Value, confirm_overwrite: bool) -> NodeResult<FormChanged> {
    check_hook(hook)?;
    // Everything is checked before anything is written.
    let change = match hook {
        "pre-commit" => save_pre_commit(env, repo, config)?,
        "post-commit" => save_post_commit(env, config)?,
        _ => save_other(env, hook, config)?,
    };
    let (mut edited, drops_guard) = {
        let d = HookDir::open(env, repo)?;
        let edited = if d.active_ours(hook) || d.off_ours(hook) { d.modified(hook) } else { vec![] };
        // The merge check has its own uninstall: a form without it does not remove it unasked.
        let drops_guard = hook == "pre-commit" && config["guard"].is_null() && hooks::all_chained(env, &d.dir).guard;
        (edited, drops_guard)
    };
    if !confirm_overwrite && (drops_guard || !edited.is_empty()) {
        if drops_guard && !edited.iter().any(|n| n == hooks::CONF_NAME) {
            edited.push(hooks::CONF_NAME.to_string());
        }
        return changed(env, repo, false, edited);
    }
    env.node.mkdir_all(&require_repo(env, repo)?.join("hooks"))?;
    let d = HookDir::open(env, repo)?;
    all_or_nothing(env, &d.dir, hook, || {
        let mut aside = edited.clone();
        aside.extend(d.unreadable(hook).into_iter().filter(|n| !edited.contains(n)));
        keep_edits(&d, &aside)?;
        change(&d)
    })?;
    // The records go where whoever can write the repository can write.
    if scripts::is_post(hook) && !env.node.is_dir(&d.repo.join(LOG_DIR)) {
        let logs = d.repo.join(LOG_DIR);
        if env.node.mkdir_all(&logs).is_ok() {
            if let Some(mode) = env.node.file_mode(&d.repo.join("db")) {
                let _ = env.node.set_mode(&logs, mode & 0o7777 | 0o700);
            }
        }
    }
    changed(env, repo, true, edited)
}

/// Remove OpenSvn's rules of `hook`; the repository's own script goes back to its place.
pub fn remove(env: &Env, repo: &str, hook: &str, confirm_overwrite: bool) -> NodeResult<FormChanged> {
    check_hook(hook)?;
    let d = HookDir::open(env, repo)?;
    if !(d.active_ours(hook) || d.off_ours(hook)) {
        return changed(env, repo, true, vec![]);
    }
    let edited = d.modified(hook);
    if !edited.is_empty() && !confirm_overwrite {
        return changed(env, repo, false, edited);
    }
    all_or_nothing(env, &d.dir, hook, || {
        keep_edits(&d, &edited)?;
        let dir = &d.dir;
        match hook {
            "pre-commit" => {
                hooks::shrink_chain(env, dir, Chained::default())?;
                for name in [hooks::GUARD_SH, hooks::GUARD_PS1, hooks::CONF_NAME] {
                    remove_if_there(env, &dir.join(name))?;
                }
                for name in [hook_rules::RULES_SH, hook_rules::RULES_PS1, hook_rules::RULES_CONF] {
                    remove_if_there(env, &dir.join(name))?;
                }
                remove_check(env, dir, DIRS)
            }
            "post-commit" => {
                remove_entry(env, dir, hook)?;
                for name in [hook_message::MESSAGE_SH, hook_message::MESSAGE_PS1, hook_message::MESSAGE_CONF] {
                    remove_if_there(env, &dir.join(name))?;
                }
                remove_check(env, dir, hook)
            }
            _ => {
                remove_entry(env, dir, hook)?;
                remove_check(env, dir, hook)
            }
        }
    })?;
    changed(env, repo, true, edited)
}
