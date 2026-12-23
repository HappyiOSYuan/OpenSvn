// OpenSvn original code. What the hook forms do without saving: a trial run (the check scripts
// on the server, run with `--try`), a test notification and reading the records.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::env::Env;
use super::hook_forms::{check_url, minute_of, notify_reason, HookDir};
use super::hook_rules;
use super::hook_scripts::{self as scripts, DIRS, LOG_DIR, TRY_RULE};
use super::hooks::{self, bad};
use super::node::{NodeResult, RunOutput};
use super::{hook_files, users};

const TRY_TIMEOUT: Duration = Duration::from_secs(30);
const LOG_LIMIT: usize = 2000;

#[derive(Debug, Clone, Deserialize)]
pub struct TryInput {
    /// `commit`, `revprop`, `lock` or `unlock`.
    pub op: String,
    /// Empty: anonymous.
    pub user: String,
    pub day: u8,
    pub time: String,
    pub paths: Vec<String>,
    /// lock: taking over a lock; unlock: by force (the default).
    pub steal: Option<bool>,
    /// revprop: the revision (the youngest by default).
    pub rev: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TryStep {
    pub hook: String,
    pub script: String,
    /// `pass`, `refuse`, `error`, `unknown`, `skipped` or `none`.
    pub result: String,
    pub rule: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TryResult {
    pub verdict: String,
    /// What the other side's client shows.
    pub output: String,
    pub steps: Vec<TryStep>,
}

struct Trial<'a> {
    d: HookDir<'a>,
    input: TryInput,
    steps: Vec<TryStep>,
    /// The first refusal or error: its result and what the client shows.
    stopped: Option<(&'static str, String)>,
}

/// The first line svn's client prints for a hook that refused.
fn client_text(hook: &str, said: &str) -> String {
    let (program, what) = match hook {
        "start-commit" | "pre-commit" => ("svn: E165001", "Commit"),
        "pre-revprop-change" => ("svn: E165001", "Revprop change"),
        "pre-lock" => ("svn: warning: W165001", "Lock"),
        _ => ("svn: warning: W165001", "Unlock"),
    };
    let head = format!("{program}: {what} blocked by {hook} hook (exit code 1)");
    let mut out = if said.trim().is_empty() {
        format!("{head} with no output.\n")
    } else {
        format!("{head} with output:\n{}\n", said.trim_end_matches('\n'))
    };
    match hook {
        "pre-lock" => out.push_str("\nsvn: E200009: One or more locks could not be obtained\n"),
        "pre-unlock" => out.push_str("\nsvn: E200009: One or more locks could not be released\n"),
        _ => {}
    }
    out
}

impl Trial<'_> {
    fn step(&mut self, hook: &str, script: &str, result: &str, note: Option<String>) {
        self.steps.push(TryStep { hook: hook.into(), script: script.into(), result: result.into(), rule: None, note });
    }

    /// True (and a `skipped` step) once an earlier step stopped the operation.
    fn after_stop(&mut self, hook: &str, script: &str) -> bool {
        if self.stopped.is_some() {
            self.step(hook, script, "skipped", Some(tr!("前面已经拒绝")));
            return true;
        }
        false
    }

    /// The lines a check script reads in a trial run.
    fn stdin(&self, path: Option<&str>) -> NodeResult<Vec<u8>> {
        let i = &self.input;
        let steal = i.steal.unwrap_or(i.op == "unlock");
        let rev = match i.rev {
            Some(r) => r.to_string(),
            None if i.op == "revprop" => {
                let repo = self.d.repo.to_string_lossy().into_owned();
                self.d.env.run_tool_ok("svnlook", &["youngest", &repo])?.trim().to_string()
            }
            None => String::new(),
        };
        let mut text = format!("{}\n{}\n{}\n{}\n{rev}\n", i.user, i.day, i.time, u8::from(steal));
        match path {
            Some(p) => text.push_str(&format!("{p}\n")),
            None => i.paths.iter().for_each(|p| text.push_str(&format!("{p}\n"))),
        }
        Ok(text.into_bytes())
    }

    fn run(&self, script: &str, stdin: &[u8]) -> NodeResult<RunOutput> {
        let path = self.d.path(script).to_string_lossy().into_owned();
        let (program, args): (&str, Vec<&str>) = if self.d.platform == "windows" {
            ("powershell.exe", vec!["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", &path, "--try"])
        } else {
            ("/bin/sh", vec![&path, "--try"])
        };
        let args: Vec<String> = args.into_iter().map(str::to_string).collect();
        self.d.env.node.run(Path::new(program), &args, Some(stdin), TRY_TIMEOUT, &mut |_| {})
    }

    /// Run one check script of `hook`, once for each of `paths` (or once with all of them).
    fn check(&mut self, hook: &str, script: &str, each_path: bool) -> NodeResult<()> {
        if self.after_stop(hook, script) {
            return Ok(());
        }
        if !self.d.has(script) {
            self.step(hook, script, "error", Some(tr!("检查脚本不在，实际操作会被拒绝")));
            self.stopped = Some(("error", client_text(hook, "")));
            return Ok(());
        }
        let paths: Vec<Option<String>> =
            if each_path && !self.input.paths.is_empty() { self.input.paths.iter().cloned().map(Some).collect() } else { vec![None] };
        let mut result = "pass";
        let mut rules = Vec::new();
        for path in paths {
            let out = self.run(script, &self.stdin(path.as_deref())?)?;
            if out.status == 0 {
                continue;
            }
            result = if out.status == 1 { "refuse" } else { "error" };
            let mut said = String::new();
            for line in out.stderr.lines() {
                match line.strip_prefix(TRY_RULE) {
                    Some(rule) => rules.push(rule.to_string()),
                    None => {
                        said.push_str(line);
                        said.push('\n');
                    }
                }
            }
            self.stopped = Some((result, client_text(hook, &said)));
            break;
        }
        self.step(hook, script, result, None);
        if !rules.is_empty() {
            if let Some(step) = self.steps.last_mut() {
                step.rule = Some(crate::i18n::list(&rules));
            }
        }
        Ok(())
    }

    /// A step that cannot be tried.
    fn unknown(&mut self, hook: &str, script: &str, note: String) {
        if !self.after_stop(hook, script) {
            self.step(hook, script, "unknown", Some(note));
        }
    }

    /// The steps of one hook. False when the hook is not there at all.
    fn hook(&mut self, hook: &str) -> NodeResult<bool> {
        let front = self.d.front(hook);
        if !self.d.active_ours(hook) {
            if let Some(name) = self.d.own_script(hook) {
                let note = if hooks::is_pristine_sample(self.d.env, &self.d.dir, hook, &name) {
                    tr!("这是原样的 SVN 示例脚本，试运行不运行它")
                } else {
                    tr!("这是自己写的脚本，试运行不运行它")
                };
                self.unknown(hook, &name, note);
            } else if self.d.off_ours(hook) || self.d.own_disabled(hook) {
                self.step(hook, &front, "skipped", Some(tr!("钩子已停用")));
            } else {
                self.step(hook, &front, "none", None);
                return Ok(false);
            }
            return Ok(true);
        }
        let windows = self.d.platform == "windows";
        if hook == "pre-commit" {
            let chained = hooks::active_chain(self.d.env, &self.d.dir);
            if chained.guard {
                let script = if windows { hooks::GUARD_PS1 } else { hooks::GUARD_SH };
                self.unknown(hook, script, tr!("合并检查要有真实的提交内容，试运行不检查"));
            }
            if chained.rules {
                self.unknown(hook, hook_rules::script_name(self.d.platform), tr!("提交规则要有真实的提交内容，试运行不检查"));
            }
            if chained.dirs {
                self.check(hook, &scripts::script_name(self.d.platform, DIRS), false)?;
            }
        } else {
            let script = scripts::script_name(self.d.platform, hook);
            self.check(hook, &script, matches!(hook, "pre-lock" | "pre-unlock"))?;
        }
        if let Some(local) = self.d.local(hook) {
            self.unknown(hook, &local, tr!("试运行不运行原有脚本"));
        }
        Ok(true)
    }
}

fn check_input(input: &TryInput) -> Result<(), crate::svn::error::CommandError> {
    if !input.user.is_empty() && !users::valid_user_name(&input.user) {
        return Err(bad(tr!("账号名无效")));
    }
    if !(1..=7).contains(&input.day) || minute_of(&input.time, false).is_none() {
        return Err(bad(tr!("试运行的星期或时间无效")));
    }
    if input.paths.len() > 20_000 || input.paths.iter().any(|p| p.len() > 1000 || p.chars().any(char::is_control)) {
        return Err(bad(tr!("试运行的路径无效")));
    }
    Ok(())
}

pub fn try_op(env: &Env, repo: &str, mut input: TryInput) -> NodeResult<TryResult> {
    for p in &mut input.paths {
        *p = p.trim().to_string();
        if !p.is_empty() && !p.starts_with('/') {
            p.insert(0, '/');
        }
    }
    input.paths.retain(|p| !p.is_empty());
    check_input(&input)?;
    let hooks_of: &[&str] = match input.op.as_str() {
        "commit" => &["start-commit", "pre-commit"],
        "revprop" => &["pre-revprop-change"],
        "lock" => &["pre-lock"],
        "unlock" => &["pre-unlock"],
        _ => return Err(bad(tr!("不认识的试运行操作"))),
    };
    let revprop = input.op == "revprop";
    let mut t = Trial { d: HookDir::open(env, repo)?, input, steps: vec![], stopped: None };
    let mut present = false;
    for hook in hooks_of {
        present = t.hook(hook)? || present;
    }
    // Without this hook svn refuses every change of a revision property.
    if revprop && !present {
        t.stopped = Some((
            "refuse",
            "svn: E165006: Repository has not been enabled to accept revision propchanges;\nask the administrator to create a pre-revprop-change hook\n"
                .into(),
        ));
    }
    let (verdict, output) = match t.stopped {
        Some((result, said)) => (result.to_string(), said),
        None if t.steps.iter().any(|s| s.result == "unknown") => ("unknown".into(), String::new()),
        None => ("pass".into(), String::new()),
    };
    Ok(TryResult { verdict, output, steps: t.steps })
}

// ------------------------------------------------------------------ test notification

#[derive(Debug, Clone, Serialize)]
pub struct NotifyResult {
    pub ok: bool,
    pub error: Option<String>,
}

fn body_of(format: &str, text: &str) -> String {
    let body = match format {
        "wecom" | "dingtalk" => serde_json::json!({ "msgtype": "text", "text": { "content": text } }),
        "feishu" => serde_json::json!({ "msg_type": "text", "content": { "text": text } }),
        _ => serde_json::json!({ "text": text }),
    };
    body.to_string()
}

/// The reason code of an answer (`hook_forms::notify_reason`), None when it was accepted.
fn judge(format: &str, status: &str, body: &str) -> Option<String> {
    if !(status.len() == 3 && status.starts_with('2')) {
        return Some(format!("http:{status}"));
    }
    let key = match format {
        "feishu" => "code",
        "wecom" | "dingtalk" => "errcode",
        _ => return None,
    };
    let code = serde_json::from_str::<serde_json::Value>(body).ok()?.get(key)?.as_i64()?;
    (code != 0).then(|| format!("reply:{code}"))
}

/// Send from a unix machine: the address goes to curl on standard input, never as an argument.
fn send_unix(env: &Env, url: &str, format: &str, body: &str) -> NodeResult<Option<String>> {
    let quoted = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let config = format!(
        "url = \"{}\"\nheader = \"Content-Type: application/json; charset=utf-8\"\ndata-binary = \"{}\"\nproto = \"=http,https\"\n\
max-time = 5\nsilent\ngloboff\nnoproxy = \"127.0.0.1,localhost\"\nwrite-out = \"\\n%{{http_code}}\"\n",
        quoted(url),
        quoted(body)
    );
    let script = "command -v curl >/dev/null 2>&1 || exit 127; exec curl -q --config -";
    let args = vec!["-c".to_string(), script.to_string()];
    let out = env.node.run(Path::new("/bin/sh"), &args, Some(config.as_bytes()), TRY_TIMEOUT, &mut |_| {})?;
    Ok(match out.status {
        0 => {
            let (reply, status) = out.stdout.trim_end().rsplit_once('\n').unwrap_or(("", out.stdout.trim()));
            judge(format, status, reply)
        }
        127 => Some("nocurl".into()),
        28 => Some("timeout".into()),
        n => Some(format!("curl:{n}")),
    })
}

const SEND_PS: &str = "$in = New-Object System.IO.StreamReader([Console]::OpenStandardInput(), (New-Object System.Text.UTF8Encoding($false))); \
$url = $in.ReadLine(); $body = [System.Text.Encoding]::UTF8.GetBytes($in.ReadToEnd()); \
try { [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12; \
$r = Invoke-WebRequest -UseBasicParsing -Method Post -Uri $url -Body $body -ContentType 'application/json; charset=utf-8' -TimeoutSec 5 -MaximumRedirection 0; \
Write-Output ([string][int]$r.StatusCode); Write-Output $r.Content } \
catch { $s = $null; try { $s = [int]$_.Exception.Response.StatusCode } catch { }; \
if ($s) { Write-Output $s } elseif ($_.Exception.Status -eq [Net.WebExceptionStatus]::Timeout) { Write-Output 'timeout' } else { Write-Output 'connect' } }";

fn send_windows(env: &Env, url: &str, format: &str, body: &str) -> NodeResult<Option<String>> {
    let args: Vec<String> = ["-NoProfile", "-NonInteractive", "-Command", SEND_PS].iter().map(|s| s.to_string()).collect();
    let input = format!("{url}\n{body}");
    let out = env.node.run(Path::new("powershell.exe"), &args, Some(input.as_bytes()), TRY_TIMEOUT, &mut |_| {})?;
    let (status, reply) = out.stdout.split_once('\n').unwrap_or((out.stdout.as_str(), ""));
    Ok(match status.trim() {
        "timeout" => Some("timeout".into()),
        "connect" | "" => Some("connect".into()),
        s => judge(format, s, reply.trim()),
    })
}

/// Send a test message from the machine the repository is on.
pub fn notify_test(env: &Env, repo: &str, url: &str) -> NodeResult<NotifyResult> {
    super::repos::require_repo(env, repo)?;
    let url = check_url(url)?;
    let format = scripts::notify_format(&url);
    let body = body_of(format, &tr!("OpenSvn 测试消息：仓库 {repo} 的通知可以送到。", repo));
    let failed = if env.node.platform() == "windows" {
        send_windows(env, &url, format, &body)?
    } else {
        send_unix(env, &url, format, &body)?
    };
    Ok(NotifyResult { ok: failed.is_none(), error: failed.map(|code| notify_reason(&code)) })
}

// ------------------------------------------------------------------ records

#[derive(Debug, Clone, Serialize)]
pub struct LogPage {
    /// Newest first.
    pub lines: Vec<String>,
    pub truncated: bool,
    pub path: String,
}

pub fn log_read(env: &Env, repo: &str, hook: &str, limit: usize) -> NodeResult<LogPage> {
    if !hook_files::STANDARD.contains(&hook) {
        return Err(bad(tr!("不是标准钩子：{hook}", hook)));
    }
    let limit = limit.clamp(1, LOG_LIMIT);
    let dir = super::repos::require_repo(env, repo)?.join(LOG_DIR);
    let file = dir.join(format!("{hook}.log"));
    let read = |path: &Path| -> NodeResult<Vec<String>> {
        if !env.node.exists(path) || env.node.is_dir(path) {
            return Ok(vec![]);
        }
        Ok(env.read_text(path)?.lines().rev().map(str::to_string).collect())
    };
    let mut lines = read(&file)?;
    if lines.len() <= limit {
        lines.extend(read(&dir.join(format!("{hook}.log.1")))?);
    }
    let truncated = lines.len() > limit;
    lines.truncate(limit);
    Ok(LogPage { lines, truncated, path: env.shown(&file) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_judged_by_the_robot_kind() {
        assert_eq!(judge("generic", "200", "no"), None);
        assert_eq!(judge("wecom", "200", "{\"errcode\":0}"), None);
        assert_eq!(judge("wecom", "200", "{\"errcode\":93000}"), Some("reply:93000".into()));
        assert_eq!(judge("feishu", "200", "{\"code\":19001}"), Some("reply:19001".into()));
        assert_eq!(judge("slack", "404", ""), Some("http:404".into()));
        assert_eq!(body_of("slack", "a\"\n"), "{\"text\":\"a\\\"\\n\"}");
        assert!(body_of("feishu", "x").contains("\"msg_type\":\"text\""));
        assert!(body_of("dingtalk", "x").contains("\"msgtype\":\"text\""));
    }

    #[test]
    fn form_texts() {
        assert_eq!(notify_reason("curl:7"), "连不上通知地址（curl 退出码 7）");
    }
}
