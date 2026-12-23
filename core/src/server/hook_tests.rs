// End-to-end tests of the hook files, the commit rules and the success message: real
// repositories in temp directories and a real svnserve per test (stopped on drop).

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use serde_json::json;

use super::env::test_support::{env_in, free_port};
use super::env::Env;
use super::hook_message::{self, MessageConfig};
use super::hook_rules::{self, RulesConfig};
use super::hooks::{self, HookConfig};
use super::hook_files;
use crate::rpc::Ctx;
use crate::svn::error::ErrorKind;
use crate::svn::net::{Credentials, NetSession};

pub(super) const PASSWORD: &str = "hook-test-pw";

pub(super) fn tool(name: &str) -> String {
    super::tools::find(&super::node::LocalNode::new(), name, false)
        .unwrap_or_else(|| panic!("{name} is needed for these tests"))
        .path
}

pub(super) struct Server {
    pub(super) dir: tempfile::TempDir,
    pub(super) env: Env,
    child: Child,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Repository `proj` with `/trunk`, users root1 / dev1, its own svnserve run with `LC_ALL=locale`.
pub(super) fn server_in(locale: &str) -> Server {
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let env = env_in(dir.path(), port);
    std::fs::create_dir_all(env.root()).unwrap();
    let repo = env.repo_path("proj");
    env.run_tool_ok("svnadmin", &["create", &repo.to_string_lossy()]).unwrap();
    let conf = format!("[general]\nanon-access = none\nauth-access = write\npassword-db = passwd\nrealm = hooks-{port}\n");
    std::fs::write(repo.join("conf/svnserve.conf"), conf).unwrap();
    std::fs::write(repo.join("conf/passwd"), format!("[users]\nroot1 = {PASSWORD}\ndev1 = {PASSWORD}\n")).unwrap();
    // Under another name: tests that look for "the svnserve of this machine" must not find it.
    let program = dir.path().join("hook-test-server");
    std::os::unix::fs::symlink(tool("svnserve"), &program).unwrap();
    let child = Command::new(program)
        .env("LC_ALL", locale)
        .args(["-d", "--foreground", "--listen-host", "127.0.0.1", "--listen-port", &port.to_string(), "-r"])
        .arg(env.root())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..200 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let server = Server { dir, env, child };
    let u = server.url();
    server.ok("root1", &["-m", "seed", "mkdir", &format!("{u}/trunk"), "mkdir", &format!("{u}/branches")]);
    server
}

pub(super) fn server() -> Server {
    server_in("en_US.UTF-8")
}

impl Server {
    pub(super) fn url(&self) -> String {
        format!("svn://127.0.0.1:{}/proj", self.env.cfg.port)
    }

    pub(super) fn hooks(&self) -> PathBuf {
        self.env.repo_path("proj").join("hooks")
    }

    pub(super) fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.hooks().join(name)).unwrap()
    }

    pub(super) fn script(&self, name: &str, text: &str) {
        std::fs::write(self.hooks().join(name), text).unwrap();
        self.env.node.set_executable(&self.hooks().join(name)).unwrap();
    }

    pub(super) fn client(&self, program: &str, user: &str, args: &[&str]) -> (bool, String) {
        let out = Command::new(tool(program))
            .env("LC_ALL", "en_US.UTF-8")
            .args(["--non-interactive", "--no-auth-cache", "--username", user, "--password", PASSWORD])
            .args(args)
            .output()
            .unwrap();
        (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
    }

    pub(super) fn mucc(&self, user: &str, args: &[&str]) -> (bool, String) {
        self.client("svnmucc", user, args)
    }

    pub(super) fn ok(&self, user: &str, args: &[&str]) -> String {
        let (ok, out) = self.mucc(user, args);
        assert!(ok, "{out}");
        out
    }

    /// Commit a new file `trunk/<name>` of `size` bytes with `message`.
    pub(super) fn put(&self, message: &str, name: &str, size: usize) -> (bool, String) {
        let file = self.dir.path().join("payload");
        std::fs::write(&file, "a".repeat(size)).unwrap();
        let target = format!("{}/trunk/{name}", self.url());
        self.mucc("dev1", &["-m", message, "put", &file.to_string_lossy(), &target])
    }

    pub(super) fn youngest(&self) -> u64 {
        self.env.run_tool_ok("svnlook", &["youngest", &self.env.repo_path("proj").to_string_lossy()]).unwrap().trim().parse().unwrap()
    }
}

pub(super) fn net() -> NetSession {
    NetSession::from_credentials(Some(&Credentials { username: "dev1".into(), password: PASSWORD.into(), remember: false }))
}

pub(super) fn guard_config() -> HookConfig {
    HookConfig { admins: vec!["root1".into()], protected: vec!["/trunk".into()], message: "只有管理员可以合并。".into() }
}

fn message_rule(min_chars: u32) -> RulesConfig {
    let mut c = RulesConfig::default();
    c.require_message.enabled = true;
    c.require_message.min_chars = min_chars;
    c.require_message.message = "提交说明太短了，至少 4 个字。".into();
    c
}

fn save_rules(s: &Server, cfg: &RulesConfig) {
    let r = hook_rules::save(&s.env, "proj", cfg, false).unwrap();
    assert!(r.saved && r.status.installed, "{:?}", r.status);
}

pub(super) fn refused(result: &(bool, String), text: &str) {
    assert!(!result.0 && result.1.contains("E165001") && result.1.contains(text), "{}", result.1);
}

pub(super) fn allowed(result: (bool, String)) {
    assert!(result.0, "{}", result.1);
}

// ------------------------------------------------------------------ commit rules

#[test]
fn rule_message_length_counts_characters() {
    let s = server();
    save_rules(&s, &message_rule(4));
    // Three characters, nine bytes; blanks around do not count.
    refused(&s.put("  改一下  ", "a.txt", 1), "提交说明太短了，至少 4 个字。");
    refused(&s.put("", "a.txt", 1), "提交说明太短了");
    allowed(s.put("修改说明", "a.txt", 1));
}

#[test]
fn rule_ticket_format_and_regex() {
    let s = server();
    let mut c = RulesConfig::default();
    c.ticket.enabled = true;
    c.ticket.format = "单号({KEY}-{n})".into();
    c.ticket.message = "请写单号".into();
    save_rules(&s, &c);
    assert_eq!(hook_rules::ticket_pattern(&c.ticket), "单号\\([A-Z][A-Z0-9]*-[0-9]+\\)");
    refused(&s.put("单号(proj-1) 修复", "a.txt", 1), "请写单号");
    allowed(s.put("第一行\n单号(PROJ-12) 修复", "a.txt", 1));

    c.ticket.regex = true;
    c.ticket.format = "^(BUG|需求)#[0-9]+".into();
    save_rules(&s, &c);
    refused(&s.put("修复 BUG#1", "b.txt", 1), "请写单号");
    allowed(s.put("需求#77 完成", "b.txt", 1));

    // A bad expression is refused before anything is written.
    let before = s.read(hook_rules::RULES_CONF);
    for bad in ["(unclosed", "[", "\\d+"] {
        c.ticket.format = bad.into();
        let err = hook_rules::save(&s.env, "proj", &c, false).unwrap_err();
        assert!(err.message.contains("正则表达式无效"), "{}", err.message);
    }
    assert_eq!(s.read(hook_rules::RULES_CONF), before);
}

#[test]
fn rule_file_size() {
    let s = server();
    allowed(s.put("big before the rule", "old-big.bin", 500));
    let mut c = RulesConfig::default();
    c.max_file_size.enabled = true;
    c.max_file_size.max_bytes = 100;
    c.max_file_size.message = "文件太大：".into();
    save_rules(&s, &c);
    refused(&s.put("add", "大文件.bin", 101), "trunk/大文件.bin");
    allowed(s.put("add", "小文件.bin", 100));
    refused(&s.put("change", "小文件.bin", 101), "文件太大：");
    // Deleting is never stopped.
    allowed(s.mucc("dev1", &["-m", "rm", "rm", &format!("{}/trunk/old-big.bin", s.url())]));
}

#[test]
fn rule_forbidden_extensions() {
    let s = server();
    allowed(s.put("before the rule", "old.exe", 1));
    let mut c = RulesConfig::default();
    c.forbidden_extensions.enabled = true;
    c.forbidden_extensions.extensions = vec![".EXE".into(), "*.tar.gz".into()];
    c.forbidden_extensions.message = "不能提交这些类型：".into();
    save_rules(&s, &c);
    assert_eq!(hook_rules::status(&s.env, "proj").unwrap().config.unwrap().forbidden_extensions.extensions, ["exe", "tar.gz"]);
    refused(&s.put("add", "安装包.ExE", 1), "trunk/安装包.ExE");
    refused(&s.put("add", "x.tar.gz", 1), "不能提交这些类型：");
    refused(&s.put("change", "old.exe", 2), "trunk/old.exe");
    allowed(s.put("add", "exe.txt", 1));
    allowed(s.mucc("dev1", &["-m", "rm", "rm", &format!("{}/trunk/old.exe", s.url())]));
}

#[test]
fn guard_and_rules_together_then_removed_one_by_one() {
    let s = server();
    let original = "#!/bin/sh\n# 原来的钩子 \"$x\"\nexit 0\n";
    s.script("pre-commit", original);
    // What an earlier version installed: the merge check alone, with the old chain text.
    let st = hooks::install(&s.env, "proj", &guard_config()).unwrap();
    assert!(st.installed);
    assert_eq!(s.read("pre-commit"), hooks::generate("unix", &guard_config(), "x")[2].content);

    let mut c = message_rule(4);
    c.forbidden_extensions.enabled = true;
    c.forbidden_extensions.extensions = vec!["exe".into()];
    let pv = hook_rules::preview(&s.env, "proj", &c).unwrap();
    assert!(pv.modified.is_empty() && pv.files[2].content.contains("opensvn-merge-guard.sh"));
    save_rules(&s, &c);
    let chain = s.read("pre-commit");
    let (g, r) = (chain.find("opensvn-merge-guard.sh").unwrap(), chain.find("opensvn-commit-rules.sh").unwrap());
    assert!(g < r && r < chain.find("pre-commit.local\" ").unwrap(), "{chain}");
    let st = hooks::status(&s.env, "proj").unwrap();
    assert!(st.installed && st.permission_issues.is_empty());

    // Installing the guard again keeps the rules.
    hooks::install(&s.env, "proj", &guard_config()).unwrap();
    assert_eq!(s.read("pre-commit"), chain);
    assert!(hooks::selftest(&s.env, "proj").unwrap().ok);

    // Every unmet rule is reported at once.
    let both = s.put("短", "x.exe", 1);
    refused(&both, "提交说明太短了");
    assert!(both.1.contains("trunk/x.exe"), "{}", both.1);
    let merge = s.mucc("dev1", &["-m", "合并分支内容", "propset", "svn:mergeinfo", "/branches/b:1", &format!("{}/trunk", s.url())]);
    refused(&merge, "只有管理员可以合并。");

    // Removing the merge check leaves the rules.
    let st = hooks::uninstall(&s.env, "proj").unwrap();
    assert!(!st.installed && st.files.is_empty());
    assert!(hook_rules::status(&s.env, "proj").unwrap().installed);
    refused(&s.put("短", "a.txt", 1), "提交说明太短了");
    let r = hook_rules::remove(&s.env, "proj", false).unwrap();
    assert!(r.saved && !r.status.installed && r.status.files.is_empty());
    assert_eq!(s.read("pre-commit"), original);
    assert!(!s.hooks().join("pre-commit.local").exists());
    allowed(s.put("短", "a.txt", 1));

    // The other order.
    save_rules(&s, &c);
    hooks::install(&s.env, "proj", &guard_config()).unwrap();
    hook_rules::remove(&s.env, "proj", false).unwrap();
    assert!(hooks::status(&s.env, "proj").unwrap().installed);
    assert!(!s.read("pre-commit").contains("commit-rules"));
    hooks::uninstall(&s.env, "proj").unwrap();
    assert_eq!(s.read("pre-commit"), original);
}

#[test]
fn what_the_user_types_stays_inert() {
    let s = server();
    let nasty = "拒绝 $(touch PWNED) `touch PWNED` 'a' \"b\" \\ ;\n第二行 KEY='x'";
    let mut c = message_rule(100);
    c.require_message.message = nasty.into();
    c.ticket.enabled = true;
    c.ticket.format = "'$(touch PWNED)`".into();
    c.ticket.message = nasty.into();
    save_rules(&s, &c);
    let back = hook_rules::status(&s.env, "proj").unwrap().config.unwrap();
    assert_eq!(back, hook_rules::validate(&c).unwrap());
    let out = s.put("x", "a.txt", 1);
    refused(&out, "拒绝 $(touch PWNED) `touch PWNED` 'a' \"b\" \\ ;");
    hook_rules::remove(&s.env, "proj", false).unwrap();
    let r = hook_message::save(&s.env, "proj", &MessageConfig { message: nasty.into() }, false).unwrap();
    assert_eq!(r.status.config.unwrap().message, nasty);
    let out = s.put("x", "a.txt", 1);
    assert!(out.0 && out.1.contains(nasty), "{}", out.1);
    for dir in [s.hooks(), s.env.root(), s.env.repo_path("proj"), PathBuf::from(".")] {
        assert!(!dir.join("PWNED").exists());
    }
}

#[test]
fn disabling_pre_commit_lets_commits_through() {
    let s = server();
    s.script("pre-commit", "#!/bin/sh\nexit 0\n");
    hooks::install(&s.env, "proj", &guard_config()).unwrap();
    save_rules(&s, &message_rule(4));
    // A broken config refuses everything; switching off does not care.
    std::fs::write(s.hooks().join(hook_rules::RULES_CONF), "garbage (").unwrap();
    assert!(!s.put("正常的说明", "a.txt", 1).0);
    hook_files::disable(&s.env, "proj", "pre-commit").unwrap();
    allowed(s.put("短", "a.txt", 1));
    assert!(!hooks::status(&s.env, "proj").unwrap().installed);
    assert!(hooks::status(&s.env, "proj").unwrap().disabled);

    hook_files::enable(&s.env, "proj", "pre-commit").unwrap();
    assert!(!s.put("正常的说明", "b.txt", 1).0);

    // Uninstalling while switched off keeps the repository's own hook switched off.
    hook_files::disable(&s.env, "proj", "pre-commit").unwrap();
    hook_rules::remove(&s.env, "proj", false).unwrap();
    assert!(s.read("pre-commit.disabled").contains("opensvn-merge-guard.sh"));
    hooks::uninstall(&s.env, "proj").unwrap();
    assert_eq!(s.read("pre-commit.disabled"), "#!/bin/sh\nexit 0\n");
    assert!(!s.hooks().join("pre-commit").exists() && !s.hooks().join("pre-commit.local").exists());
    allowed(s.put("短", "c.txt", 1));

    // A target that appeared meanwhile is never overwritten.
    s.script("pre-commit", "#!/bin/sh\nexit 1\n");
    let err = hook_files::enable(&s.env, "proj", "pre-commit").unwrap_err();
    assert_eq!(err.kind, ErrorKind::TargetExists);
    // Switching off again moves the older file aside.
    hook_files::disable(&s.env, "proj", "pre-commit").unwrap();
    assert_eq!(s.read("pre-commit.disabled"), "#!/bin/sh\nexit 1\n");
    allowed(s.put("短", "d.txt", 1));
}

#[test]
fn hand_edited_scripts_need_confirmation() {
    let s = server();
    save_rules(&s, &message_rule(4));
    let mine = s.read(hook_rules::RULES_SH) + "# 我改过\n";
    std::fs::write(s.hooks().join(hook_rules::RULES_SH), &mine).unwrap();
    std::fs::write(s.hooks().join("pre-commit"), s.read("pre-commit") + "# mine\n").unwrap();
    assert_eq!(hook_rules::status(&s.env, "proj").unwrap().modified, [hook_rules::RULES_SH, "pre-commit"]);
    let r = hook_rules::save(&s.env, "proj", &message_rule(2), false).unwrap();
    assert!(!r.saved && r.needs_confirm);
    assert_eq!(s.read(hook_rules::RULES_SH), mine);
    let r = hook_rules::remove(&s.env, "proj", false).unwrap();
    assert!(!r.saved && r.needs_confirm);
    let r = hook_rules::save(&s.env, "proj", &message_rule(2), true).unwrap();
    assert!(r.saved && r.status.modified.is_empty());
    let kept = hook_files::backups(&s.env, "proj", hook_rules::RULES_SH).unwrap();
    assert_eq!(s.read(&kept[0].id), mine);
    assert!(s.read(&hook_files::backups(&s.env, "proj", "pre-commit").unwrap()[0].id).ends_with("# mine\n"));
}

#[test]
fn a_rules_script_that_cannot_run_svnlook_refuses() {
    let s = server();
    save_rules(&s, &message_rule(1));
    let conf = s.read(hook_rules::RULES_CONF).replace(&tool("svnlook"), "/nonexistent/svnlook");
    std::fs::write(s.hooks().join(hook_rules::RULES_CONF), conf).unwrap();
    refused(&s.put("正常的说明", "a.txt", 1), "svnlook 运行失败");
}

#[test]
fn rules_are_validated() {
    assert!(hook_rules::validate(&RulesConfig::default()).is_err());
    let mut c = message_rule(0);
    assert!(hook_rules::validate(&c).is_err());
    c = message_rule(4);
    c.require_message.message = " ".into();
    assert!(hook_rules::validate(&c).is_err());
    c = RulesConfig::default();
    c.forbidden_extensions.enabled = true;
    for bad in ["a b", "x;y", "a/b", "*"] {
        c.forbidden_extensions.extensions = vec![bad.into()];
        assert!(hook_rules::validate(&c).is_err(), "{bad}");
    }
    let partial: RulesConfig = serde_json::from_value(json!({ "ticket": { "enabled": true } })).unwrap();
    assert_eq!(hook_rules::validate(&partial).unwrap().ticket.format, "{KEY}-{n}");
    // The Windows files carry the data in the config only.
    let mut c = message_rule(4);
    c.require_message.message = "it's $(x)".into();
    let conf = hook_rules::windows_conf(&c, "C:\\svnlook.exe");
    assert_eq!(hook_rules::parse_windows_conf(&conf).unwrap().0, c);
    let script = hook_rules::script_text("windows");
    assert!(script.starts_with('\u{feff}') && script.contains("'filesize'") && !script.contains("$(x)"));
    let both = hooks::chain_text("windows", true, true, false);
    assert!(both.find("merge-guard.ps1").unwrap() < both.find("commit-rules.ps1").unwrap());
    assert!(both.contains("pre-commit.local.exe") && hooks::chain_text("windows", true, false, false).contains("merge-guard.ps1"));
    assert!(!hooks::chain_text("windows", false, true, false).contains("merge-guard.ps1"));
    let message = hook_message::generate("windows", &MessageConfig { message: "{rev} $(x)".into() }, "C:\\svnlook.exe");
    assert!(message[0].content.ends_with("exit 86\r\n") && !message[0].content.contains("$(x)"));
    assert!(message[2].content.contains("opensvn-post-message.ps1\" %1 %2 %3"));
}

// ------------------------------------------------------------------ merge check, Chinese paths

#[test]
fn merge_check_protects_a_chinese_directory() {
    let s = server();
    let u = s.url();
    s.ok("root1", &["-m", "d", "mkdir", &format!("{u}/trunk/项目"), "mkdir", &format!("{u}/branches/分支")]);
    let file = s.dir.path().join("payload");
    std::fs::write(&file, "x").unwrap();
    s.ok("root1", &["-m", "f", "put", &file.to_string_lossy(), &format!("{u}/branches/分支/功能.txt")]);
    let mut c = guard_config();
    c.protected = vec!["/trunk/项目".into()];
    hooks::install(&s.env, "proj", &c).unwrap();

    let mergeinfo = ["-m", "m", "propset", "svn:mergeinfo", "/branches/分支:3", &format!("{u}/trunk/项目")];
    refused(&s.mucc("dev1", &mergeinfo), "只有管理员可以合并。");
    let copy = ["-m", "c", "cp", "HEAD", &format!("{u}/branches/分支/功能.txt"), &format!("{u}/trunk/项目/功能.txt")];
    refused(&s.mucc("dev1", &copy), "只有管理员可以合并。");
    // Ordinary work there, and the administrator, go through.
    allowed(s.put("plain", "项目/普通.txt", 1));
    allowed(s.mucc("dev1", &["-m", "mv", "mv", &format!("{u}/trunk/项目/普通.txt"), &format!("{u}/trunk/项目/改名.txt")]));
    allowed(s.mucc("root1", &mergeinfo));
    allowed(s.mucc("root1", &copy));
    assert!(hooks::selftest(&s.env, "proj").unwrap().ok);
}

#[test]
fn merge_check_without_a_utf8_locale_refuses_for_non_ascii_paths() {
    let s = server();
    let u = s.url();
    s.ok("root1", &["-m", "d", "mkdir", &format!("{u}/trunk/项目")]);
    let mut c = guard_config();
    c.protected = vec!["/trunk/项目".into()];
    hooks::install(&s.env, "proj", &c).unwrap();
    // A machine where `locale -a` lists nothing.
    let no_locale = |s: &Server| {
        let text = s.read(hooks::GUARD_SH);
        assert!(text.contains("locale -a"));
        std::fs::write(s.hooks().join(hooks::GUARD_SH), text.replace("locale -a", "true")).unwrap();
    };
    no_locale(&s);
    refused(&s.put("plain", "a.txt", 1), "没有 UTF-8");
    refused(&s.mucc("root1", &["-m", "d", "mkdir", &format!("{u}/trunk/b")]), "没有 UTF-8");
    // With ASCII paths only there is nothing to get wrong.
    hooks::install(&s.env, "proj", &guard_config()).unwrap();
    no_locale(&s);
    allowed(s.put("plain", "a.txt", 1));
}

/// The script earlier releases installed: today's without what was added since.
fn released_guard() -> String {
    let now = hooks::guard_text("unix");
    let start = now.find("# Hooks start without a locale").unwrap();
    let end = start + now[start..].find("esac\n").unwrap() + "esac\n".len();
    format!("{}{}", &now[..start], &now[end..])
}

#[test]
fn a_released_merge_check_is_reported_outdated_and_upgraded() {
    let s = server();
    let u = s.url();
    s.ok("root1", &["-m", "d", "mkdir", &format!("{u}/trunk/项目")]);
    let mut c = guard_config();
    c.protected = vec!["/trunk/项目".into()];
    let st = hooks::install(&s.env, "proj", &c).unwrap();
    assert!(!st.outdated && !st.modified && !st.non_ascii_unprotected);

    s.script(hooks::GUARD_SH, &released_guard());
    let st = hooks::status(&s.env, "proj").unwrap();
    assert!(st.installed && st.outdated && !st.modified && st.non_ascii_unprotected);
    let merge = ["-m", "m", "propset", "svn:mergeinfo", "/branches/b:1", &format!("{u}/trunk/项目")];
    // The old script lets it through: what the warning is about.
    allowed(s.mucc("dev1", &merge));

    let st = hooks::install(&s.env, "proj", st.config.as_ref().unwrap()).unwrap();
    assert!(!st.outdated && !st.non_ascii_unprotected);
    assert_eq!(st.config.unwrap(), c);
    let again = ["-m", "m", "propset", "svn:mergeinfo", "/branches/b:2", &format!("{u}/trunk/项目")];
    refused(&s.mucc("dev1", &again), "只有管理员可以合并。");

    // An ASCII path: outdated, but nothing is open. Edited by hand: not "outdated".
    hooks::install(&s.env, "proj", &guard_config()).unwrap();
    s.script(hooks::GUARD_SH, &released_guard());
    let st = hooks::status(&s.env, "proj").unwrap();
    assert!(st.outdated && !st.non_ascii_unprotected);
    s.script(hooks::GUARD_SH, &(released_guard() + "# mine\n"));
    let st = hooks::status(&s.env, "proj").unwrap();
    assert!(!st.outdated && st.modified);
}

// ------------------------------------------------------------------ success message

#[tokio::test]
async fn success_message_reaches_the_client() {
    let s = server();
    let original = "#!/bin/sh\necho noise\necho noise >&2\n[ ! -f \"$1/fail\" ] || { echo '邮件发送失败' >&2; exit 3; }\nexit 0\n";
    s.script("post-commit", original);
    let cfg = MessageConfig { message: "版本 {rev} 已提交到 {repo}，谢谢 {author}。\n{rev}".into() };
    let pv = hook_message::preview(&s.env, "proj", &cfg).unwrap();
    assert_eq!(pv.sample, "版本 128 已提交到 proj，谢谢 zhou.mh。\n128");
    assert_eq!(pv.existing_post_commit.as_deref(), Some("post-commit"));
    let r = hook_message::save(&s.env, "proj", &cfg, false).unwrap();
    assert!(r.saved && r.status.installed && r.status.permission_issues.is_empty());
    assert_eq!(r.status.chained_original.as_deref(), Some("post-commit.local"));
    let expect = |rev: u64| format!("版本 {rev} 已提交到 proj，谢谢 dev1。\n{rev}");

    // svn commit through the client library.
    let wc = s.dir.path().join("wc");
    let wc_s = wc.to_string_lossy().into_owned();
    let (ok, out) = s.client("svn", "dev1", &["checkout", &format!("{}/trunk", s.url()), &wc_s]);
    assert!(ok, "{out}");
    std::fs::write(wc.join("f.txt"), "1").unwrap();
    s.client("svn", "dev1", &["add", &format!("{wc_s}/f.txt")]);
    let done = crate::svn::operations::commit(&wc_s, &["f.txt".into()], "中文说明", &net(), |_| {}).await.unwrap();
    assert_eq!(done.post_commit.server_message, Some(expect(done.revision)));
    assert_eq!(done.post_commit.post_commit_warning, None);
    let shown = serde_json::to_value(&done).unwrap();
    assert!(shown["server_message"].is_string() && shown.get("post_commit_warning").is_none());

    // Changes made directly on the server.
    let made = crate::repo::edit::mkdir(&net(), &format!("{}/trunk/新目录", s.url()), "新建", false).await.unwrap();
    assert_eq!(made.post_commit.server_message, Some(expect(made.revision)));
    let branch = crate::svn::branches::create(&net(), None, &format!("{}/trunk", s.url()), "HEAD", &format!("{}/branches/b9", s.url()), "分支", false)
        .await
        .unwrap();
    assert_eq!(branch.post_commit.server_message, Some(expect(branch.revision)));

    // The repository's own post-commit fails: its output and code, no message.
    std::fs::write(s.env.repo_path("proj").join("fail"), "").unwrap();
    let made = crate::repo::edit::mkdir(&net(), &format!("{}/trunk/d2", s.url()), "新建", false).await.unwrap();
    assert_eq!(made.post_commit.server_message, None);
    let warning = made.post_commit.post_commit_warning.unwrap();
    assert!(warning.contains("exit code 3") && warning.contains("邮件发送失败"), "{warning}");
    assert_eq!(made.revision, s.youngest());

    // Switched off and on again, then removed: the original is back as it was.
    std::fs::remove_file(s.env.repo_path("proj").join("fail")).unwrap();
    hook_files::disable(&s.env, "proj", "post-commit").unwrap();
    let made = crate::repo::edit::mkdir(&net(), &format!("{}/trunk/d3", s.url()), "新建", false).await.unwrap();
    assert_eq!(made.post_commit, Default::default());
    assert!(hook_message::status(&s.env, "proj").unwrap().disabled);
    hook_files::enable(&s.env, "proj", "post-commit").unwrap();
    assert!(hook_message::status(&s.env, "proj").unwrap().installed);
    let r = hook_message::remove(&s.env, "proj", false).unwrap();
    assert!(r.saved && !r.status.installed && r.status.files.is_empty());
    assert_eq!(s.read("post-commit"), original);
    assert!(!s.hooks().join("post-commit.local").exists());
}

#[test]
fn post_commit_local_is_never_overwritten() {
    let s = server();
    s.script("post-commit", "#!/bin/sh\nexit 0\n");
    s.script("post-commit.local", "mine");
    let cfg = MessageConfig { message: "好".into() };
    assert!(hook_message::save(&s.env, "proj", &cfg, false).is_err());
    assert_eq!(s.read("post-commit.local"), "mine");
    assert!(!s.hooks().join(hook_message::MESSAGE_SH).exists());
    assert!(hook_message::validate(&MessageConfig { message: "字".repeat(501) }).is_err());
    assert!(hook_message::validate(&MessageConfig { message: "字".repeat(500) }).is_ok());
}

/// An svnserve without a UTF-8 locale cannot pass hook output on; svn decides that in the
/// server process, so no script can help. The client says so instead of showing svn's line.
#[tokio::test]
async fn svnserve_in_the_c_locale() {
    let s = server_in("C");
    save_rules(&s, &message_rule(4));
    // Counting still works by characters.
    let out = s.put("改一下", "a.txt", 1);
    refused(&out, "could not be translated");
    allowed(s.put("修改说明", "a.txt", 1));
    hook_message::save(&s.env, "proj", &MessageConfig { message: "提交成功".into() }, false).unwrap();
    let made = crate::repo::edit::mkdir(&net(), &format!("{}/trunk/d", s.url()), "new dir here", false).await.unwrap();
    assert!(made.post_commit.server_message.unwrap().contains("UTF-8"));
    // ASCII arrives as it is.
    hook_message::save(&s.env, "proj", &MessageConfig { message: "r{rev} received".into() }, false).unwrap();
    let made = crate::repo::edit::mkdir(&net(), &format!("{}/trunk/e", s.url()), "new dir here", false).await.unwrap();
    assert_eq!(made.post_commit.server_message, Some(format!("r{} received", made.revision)));
}

// ------------------------------------------------------------------ files

fn local() -> (tempfile::TempDir, Env, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path(), free_port());
    std::fs::create_dir_all(env.root()).unwrap();
    env.run_tool_ok("svnadmin", &["create", &env.repo_path("proj").to_string_lossy()]).unwrap();
    let hooks = env.repo_path("proj").join("hooks");
    (dir, env, hooks)
}

#[test]
fn files_are_listed_read_checked_and_saved() {
    let (dir, env, hooks_dir) = local();
    let list = hook_files::list(&env, "proj").unwrap();
    let standard: Vec<_> = list.files.iter().filter(|f| f.kind == "standard").collect();
    assert_eq!(standard.len(), 9);
    assert!(standard.iter().all(|f| !f.exists && !f.enabled && f.editable && !f.deletable));
    assert!(list.files.iter().any(|f| f.kind == "template" && f.name == "pre-commit.tmpl" && f.text));

    let marker = dir.path().join("EXECUTED");
    let script = format!("#!/bin/sh\ntouch '{}'\nif true; then\n  echo 中文\nfi\n", marker.display());
    let pv = hook_files::preview(&env, "proj", "pre-commit", &script).unwrap();
    assert!(!pv.exists && pv.changed && pv.base_sha256.is_none() && pv.check.ok && pv.check.checkable);
    assert!(pv.diff.contains("+  echo 中文"));
    let broken = "#!/usr/bin/env bash\necho ok\nfi\n";
    let check = hook_files::check(&env, "proj", "pre-commit", broken).unwrap();
    assert!(!check.ok && check.errors.len() == 1, "{check:?}");
    assert_eq!((check.errors[0].line, check.errors[0].source.as_deref()), (Some(3), Some("fi")));
    let python = hook_files::check(&env, "proj", "pre-commit", "#!/usr/bin/python3\n(\n").unwrap();
    assert!(!python.checkable && python.ok && python.reason.unwrap().contains("python3"));
    assert!(!hook_files::check(&env, "proj", "pre-commit", "echo\n").unwrap().checkable);
    assert!(!marker.exists(), "checking never runs the script");

    let saved = hook_files::save(&env, "proj", "pre-commit", broken, None, false).unwrap();
    assert!(!saved.saved && !hooks_dir.join("pre-commit").exists());
    let saved = hook_files::save(&env, "proj", "pre-commit", &script, None, false).unwrap();
    assert!(saved.saved && saved.backup.is_none());
    assert_eq!(env.node.file_mode(&hooks_dir.join("pre-commit")), Some(0o755));
    assert!(!marker.exists());
    // Somebody else changed it, or it appeared meanwhile.
    for base in [None, Some("0000")] {
        let err = hook_files::save(&env, "proj", "pre-commit", "x", base, false).unwrap_err();
        assert_eq!(err.kind, ErrorKind::AuthzChanged);
    }
    let forced = hook_files::save(&env, "proj", "pre-commit", broken, saved.sha256.as_deref(), true).unwrap();
    assert!(forced.saved && !forced.check.ok);
    assert_eq!(std::fs::read_to_string(hooks_dir.join(forced.backup.unwrap())).unwrap(), script);

    // CRLF and BOM survive an edit made with plain line endings.
    std::fs::write(hooks_dir.join("notes.txt"), "\u{feff}a\r\nb\r\n").unwrap();
    let read = hook_files::read(&env, "proj", "notes.txt").unwrap();
    assert_eq!((read.content.as_deref(), read.newline.as_str(), read.bom), (Some("a\nb\n"), "crlf", true));
    assert!(!hook_files::preview(&env, "proj", "notes.txt", "a\nb\n").unwrap().changed);
    hook_files::save(&env, "proj", "notes.txt", "a\nc\n", read.sha256.as_deref(), false).unwrap();
    assert_eq!(std::fs::read(hooks_dir.join("notes.txt")).unwrap(), "\u{feff}a\r\nc\r\n".as_bytes());

    // Binary and large files are shown, not edited.
    std::fs::write(hooks_dir.join("tool.bin"), [0u8, 1, 2]).unwrap();
    std::fs::write(hooks_dir.join("big.log"), "a".repeat(1024 * 1024 + 1)).unwrap();
    std::fs::write(hooks_dir.join("gbk.bat"), [0xd6u8, 0xd0]).unwrap();
    for name in ["tool.bin", "big.log", "gbk.bat"] {
        let read = hook_files::read(&env, "proj", name).unwrap();
        assert!(!read.editable && read.content.is_none() && read.reason.is_some(), "{name}");
        assert!(hook_files::save(&env, "proj", name, "x", read.sha256.as_deref(), false).is_err(), "{name}");
    }
}

#[test]
fn backups_are_pruned_restored_and_deletion_is_limited() {
    let (_dir, env, hooks_dir) = local();
    let mut sha = hook_files::save(&env, "proj", "helper.sh", "0\n", None, false).unwrap().sha256;
    for i in 1..=25 {
        sha = hook_files::save(&env, "proj", "helper.sh", &format!("{i}\n"), sha.as_deref(), false).unwrap().sha256;
    }
    let backups = hook_files::backups(&env, "proj", "helper.sh").unwrap();
    assert_eq!(backups.len(), 20);
    assert_eq!(std::fs::read_to_string(hooks_dir.join(&backups[0].id)).unwrap(), "24\n");
    let oldest = &backups[19].id;
    assert_eq!(std::fs::read_to_string(hooks_dir.join(oldest)).unwrap(), "5\n");
    // Restoring the oldest backs up the current content (which prunes that very one).
    let read = hook_files::restore(&env, "proj", "helper.sh", oldest).unwrap();
    assert_eq!(read.content.as_deref(), Some("5\n"));
    assert_eq!(std::fs::read_to_string(hooks_dir.join(&hook_files::backups(&env, "proj", "helper.sh").unwrap()[0].id)).unwrap(), "25\n");
    assert!(hook_files::restore(&env, "proj", "helper.sh", "pre-commit.tmpl").is_err());

    save_rules_local(&env);
    for name in ["pre-commit", "post-commit", hook_rules::RULES_SH, hook_rules::RULES_CONF] {
        assert!(hook_files::delete(&env, "proj", name).is_err(), "{name}");
    }
    let list = hook_files::list(&env, "proj").unwrap();
    let chain = list.files.iter().find(|f| f.name == "pre-commit").unwrap();
    assert!(chain.opensvn && chain.enabled && chain.kind == "standard" && chain.executable == Some(true));
    let after = hook_files::delete(&env, "proj", "helper.sh").unwrap();
    assert!(!after.files.iter().any(|f| f.name == "helper.sh"));
    let newest = &hook_files::backups(&env, "proj", "helper.sh").unwrap()[0].id;
    assert_eq!(std::fs::read_to_string(hooks_dir.join(newest)).unwrap(), "5\n");
    assert_eq!(hook_files::restore(&env, "proj", "helper.sh", newest).unwrap().content.as_deref(), Some("5\n"));
}

fn save_rules_local(env: &Env) {
    assert!(hook_rules::save(env, "proj", &message_rule(4), false).unwrap().saved);
}

#[test]
fn names_and_links_stay_inside_hooks() {
    let (dir, env, hooks_dir) = local();
    for name in ["../x", "a/b", "a\\b", "..", ".", "", "x\ny", "a..b"] {
        assert_eq!(hook_files::read(&env, "proj", name).unwrap_err().kind, ErrorKind::InvalidName, "{name:?}");
        assert!(hook_files::save(&env, "proj", name, "x", None, false).is_err(), "{name:?}");
    }
    assert!(hook_files::disable(&env, "proj", "helper.sh").is_err());
    let secret = dir.path().join("secret");
    std::fs::write(&secret, "outside").unwrap();
    std::os::unix::fs::symlink(&secret, hooks_dir.join("out")).unwrap();
    std::os::unix::fs::symlink(dir.path().join("nowhere"), hooks_dir.join("dangling")).unwrap();
    std::fs::write(hooks_dir.join("real.sh"), "#!/bin/sh\n").unwrap();
    std::os::unix::fs::symlink("real.sh", hooks_dir.join("inner")).unwrap();
    std::fs::create_dir(hooks_dir.join("sub")).unwrap();
    std::fs::write(hooks_dir.join("bin"), [0u8]).unwrap();
    for name in ["out", "dangling", "sub"] {
        assert!(hook_files::read(&env, "proj", name).is_err(), "{name}");
        assert!(hook_files::save(&env, "proj", name, "x", None, false).is_err(), "{name}");
        assert!(hook_files::delete(&env, "proj", name).is_err(), "{name}");
    }
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "outside");
    // A link inside hooks/ is followed: the link stays, the target changes.
    let read = hook_files::read(&env, "proj", "inner").unwrap();
    hook_files::save(&env, "proj", "inner", "#!/bin/sh\nexit 0\n", read.sha256.as_deref(), false).unwrap();
    assert!(std::fs::symlink_metadata(hooks_dir.join("inner")).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read_to_string(hooks_dir.join("real.sh")).unwrap(), "#!/bin/sh\nexit 0\n");
    // A remote node describes the directory with one shell script: the same answer.
    let by_fs = hook_files::listing_by_fs(&env, &hooks_dir).unwrap();
    let by_shell = hook_files::listing_by_shell(&env, &hooks_dir).unwrap();
    let clean = |v: &[String]| -> Vec<String> {
        // Sizes of directories and links that are not followed are not compared.
        v.iter().filter(|l| !l.starts_with("sub ") && !l.starts_with("out ") && !l.starts_with("dangling ")).cloned().collect()
    };
    assert_eq!(clean(&by_fs), clean(&by_shell));
    for name in ["out link=true out=true", "dangling link=true out=true", "sub link=false out=false dir=true"] {
        assert!(by_shell.iter().any(|l| l.starts_with(name)), "{name}: {by_shell:?}");
    }
}

// ------------------------------------------------------------------ rpc

#[tokio::test]
async fn rpc_methods_of_the_hooks() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, _rx) = Ctx::for_test(dir.path().join("config"));
    let root = dir.path().join("repos");
    std::fs::create_dir_all(&root).unwrap();
    let repo = root.join("proj");
    let out = Command::new(tool("svnadmin")).arg("create").arg(&repo).output().unwrap();
    assert!(out.status.success());
    super::config::set(&ctx.config_dir, "local", &serde_json::from_value(json!({ "root": root.to_string_lossy() })).unwrap()).unwrap();
    let base = json!({ "node": "local", "repo": "proj" });
    let rules = json!({ "require_message": { "enabled": true, "min_chars": 5, "message": "请写说明" } });
    let calls = [
        ("hook_files", json!({})),
        ("hook_file_save", json!({ "name": "helper.sh", "content": "#!/bin/sh\n", "baseSha256": null, "allowErrors": false })),
        ("hook_file_read", json!({ "name": "helper.sh" })),
        ("hook_file_check", json!({ "name": "pre-commit", "content": "#!/bin/sh\nfi\n" })),
        ("hook_file_preview", json!({ "name": "helper.sh", "content": "#!/bin/sh\nexit 0\n" })),
        ("hook_file_backups", json!({ "name": "helper.sh" })),
        ("hook_file_delete", json!({ "name": "helper.sh" })),
        ("hook_rules_get", json!({})),
        ("hook_rules_preview", json!({ "config": rules })),
        ("hook_rules_save", json!({ "config": rules, "confirmOverwrite": false })),
        ("hook_disable", json!({ "name": "pre-commit" })),
        ("hook_enable", json!({ "name": "pre-commit" })),
        ("hook_rules_remove", json!({ "confirmOverwrite": false })),
        ("hook_message_get", json!({})),
        ("hook_message_preview", json!({ "config": { "message": "r{rev}" } })),
        ("hook_message_save", json!({ "config": { "message": "r{rev}" } })),
        ("hook_message_remove", json!({})),
    ];
    for (method, extra) in calls {
        let mut params = base.clone();
        params.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let value = super::api::dispatch(&ctx, method, params).await.unwrap().unwrap_or_else(|e| panic!("{method}: {}", e.message));
        println!("{method} {value}");
    }
    let id = super::api::dispatch(&ctx, "hook_file_backups", json!({ "node": "local", "repo": "proj", "name": "helper.sh" })).await.unwrap().unwrap()[0]["id"].clone();
    let params = json!({ "node": "local", "repo": "proj", "name": "helper.sh", "id": id });
    println!("hook_file_restore {}", super::api::dispatch(&ctx, "hook_file_restore", params).await.unwrap().unwrap());
}

fn svn_ok(server: &Server, args: &[&str]) -> String {
    let (ok, out) = server.client("svn", "root1", args);
    assert!(ok, "{out}");
    out
}

/// Copy the SVN sample onto the hook, executable.
fn put_sample(server: &Server, hook: &str) {
    let dir = server.env.repo_path("proj").join("hooks");
    std::fs::copy(dir.join(format!("{hook}.tmpl")), dir.join(hook)).unwrap();
    server.env.node.set_executable(&dir.join(hook)).unwrap();
}

#[test]
fn every_default_script_lets_work_through() {
    let s = server();
    let dir = s.env.repo_path("proj").join("hooks");
    for hook in hook_files::STANDARD {
        let script = super::hook_defaults::script(s.env.node.platform(), hook);
        assert!(script.contains("# 参数："), "{hook}");
        hook_files::save(&s.env, "proj", hook, &script, None, false).unwrap();
        assert!(dir.join(hook).is_file(), "{hook}");
    }
    let u = s.url();
    let wc = s.dir.path().join("wc");
    svn_ok(&s, &["checkout", &format!("{u}/trunk"), &wc.to_string_lossy()]);
    std::fs::write(wc.join("a.txt"), "a").unwrap();
    let file = wc.join("a.txt").to_string_lossy().into_owned();
    svn_ok(&s, &["add", &file]);
    svn_ok(&s, &["commit", "-m", "add a file", &wc.to_string_lossy()]);
    let out = svn_ok(&s, &["lock", &file]);
    assert!(!out.contains("warning"), "{out}");
    let out = svn_ok(&s, &["unlock", &file]);
    assert!(!out.contains("warning"), "{out}");
    let out = svn_ok(&s, &["propset", "--revprop", "-r", "1", "svn:log", "改过的说明", &u]);
    assert!(!out.contains("warning"), "{out}");
    // History properties other than the message stay as they are.
    let (ok, out) = s.client("svn", "root1", &["propset", "--revprop", "-r", "1", "svn:author", "someone", &u]);
    assert!(!ok && out.contains("pre-revprop-change"), "{out}");
}

/// The state found on a user's computer: all nine hooks created from the samples, then the
/// "message required" rule switched on (by a version that kept the sample pre-commit running).
#[test]
fn one_repair_fixes_every_sample_at_once() {
    let s = server();
    let dir = s.env.repo_path("proj").join("hooks");
    for hook in hook_files::STANDARD {
        put_sample(&s, hook);
    }
    let mut rules = RulesConfig::default();
    rules.require_message.enabled = true;
    rules.require_message.min_chars = 3;
    // OpenSvn now only backs the sample up; put it behind the rules as older versions did.
    hook_rules::save(&s.env, "proj", &rules, false).unwrap();
    assert!(!dir.join("pre-commit.local").exists());
    std::fs::copy(dir.join("pre-commit.tmpl"), dir.join("pre-commit.local")).unwrap();
    s.env.node.set_executable(&dir.join("pre-commit.local")).unwrap();

    let u = s.url();
    let wc = s.dir.path().join("wc");
    svn_ok(&s, &["checkout", &format!("{u}/trunk"), &wc.to_string_lossy()]);
    let file = wc.join("a.txt").to_string_lossy().into_owned();
    std::fs::write(&file, "a").unwrap();
    svn_ok(&s, &["add", &file]);
    let wc = wc.to_string_lossy().into_owned();
    let commit = ["commit", "-m", "要有冲突了", wc.as_str()];
    let (ok, out) = s.client("svn", "root1", &commit);
    assert!(!ok, "{out}");
    let fault = crate::svn::error::hook_fault_of(&out).unwrap_or_else(|| panic!("{out}"));
    // The sample names the program alone or (Linux) by its full path.
    let program = fault.program.as_deref().and_then(|p| std::path::Path::new(p).file_name()?.to_str());
    assert_eq!((fault.script.as_str(), program), ("start-commit", Some("commit-allower.pl")), "{out}");
    assert_eq!(super::locate::hook_repo(&s.env, &u, &fault.path).as_deref(), Some("proj"));
    assert_eq!(super::locate::hook_repo(&s.env, "svn://other.example/proj", &fault.path), None);

    let done = hook_files::use_defaults(&s.env, "proj").unwrap();
    assert!(done.failed.is_empty(), "{:?}", done.failed);
    let mut names = done.replaced.clone();
    names.sort();
    assert_eq!(names, ["post-commit", "post-lock", "post-revprop-change", "post-unlock", "pre-commit.local", "start-commit"]);
    for name in &done.replaced {
        assert!(!hook_files::backups(&s.env, "proj", name).unwrap().is_empty(), "{name}");
        assert!(done.files.files.iter().any(|f| &f.name == name && f.enabled && !f.sample), "{name}");
    }

    let (ok, out) = s.client("svn", "root1", &["commit", "-m", "短", &wc]);
    assert!(!ok && crate::svn::error::hook_name_of(&out).as_deref() == Some("pre-commit"), "{out}");
    assert_eq!(crate::svn::error::hook_fault_of(&out), None, "{out}");
    let out = svn_ok(&s, &commit);
    assert!(!out.contains("arning"), "{out}");
    for args in [&["lock", file.as_str()][..], &["unlock", file.as_str()], &["propset", "--revprop", "-r", "1", "svn:log", "改过的说明", u.as_str()]] {
        let out = svn_ok(&s, args);
        assert!(!out.contains("arning"), "{args:?}: {out}");
    }
}

#[test]
fn an_edited_sample_is_never_replaced_and_a_sample_is_not_chained() {
    let s = server();
    let dir = s.env.repo_path("proj").join("hooks");
    put_sample(&s, "start-commit");
    let edited = std::fs::read_to_string(dir.join("start-commit")).unwrap() + "# mine\n";
    std::fs::write(dir.join("start-commit"), &edited).unwrap();
    assert!(hook_files::use_defaults(&s.env, "proj").unwrap().replaced.is_empty());
    assert_eq!(std::fs::read_to_string(dir.join("start-commit")).unwrap(), edited);

    put_sample(&s, "post-commit");
    let cfg = MessageConfig { message: "提交成功".into() };
    let preview = hook_message::preview(&s.env, "proj", &cfg).unwrap();
    assert!(preview.existing_sample);
    hook_message::save(&s.env, "proj", &cfg, false).unwrap();
    assert!(!dir.join("post-commit.local").exists());
    assert!(!hook_files::backups(&s.env, "proj", "post-commit").unwrap().is_empty());
}
