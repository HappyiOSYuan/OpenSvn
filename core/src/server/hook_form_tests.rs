// End-to-end tests of the hook forms: real repositories in temp directories, a real svnserve
// per test (on a free port, stopped on drop), the real clients, and a local web server for the
// notifications.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::hook_forms::{self, HookForm};
use super::hook_run::{self, TryInput};
use super::hook_tests::{allowed, refused, server, server_in, Server, PASSWORD};
use super::timeutil::{local_civil, unix_now, weekday_of};
use super::{hook_defaults, hook_files, hook_message, hook_rules, hook_scripts, hooks};

// ------------------------------------------------------------------ helpers

fn access(allowed: &[&str], exceptions: &[&str], message: &str) -> Value {
    json!({ "allowed": allowed, "exceptions": exceptions, "periods": [], "message": message })
}

fn dir_rule(name: &str, path: &str, recursive: bool, mut rule: Value) -> Value {
    let o = rule.as_object_mut().unwrap();
    o.insert("id".into(), json!(""));
    o.insert("enabled".into(), json!(true));
    o.insert("name".into(), json!(name));
    o.insert("path".into(), json!(path));
    o.insert("recursive".into(), json!(recursive));
    rule
}

fn pre_commit(dirs: Vec<Value>) -> Value {
    json!({ "rules": hook_rules::RulesConfig::default(), "guard": null, "dirs": dirs })
}

fn notify(url: &str) -> Value {
    json!({ "enabled": !url.is_empty(), "url": url })
}

fn save(s: &Server, hook: &str, config: Value) {
    let r = hook_forms::save(&s.env, "proj", hook, &config, false).unwrap();
    assert!(r.saved, "{:?}", r.modified);
}

fn remove(s: &Server, hook: &str) {
    assert!(hook_forms::remove(&s.env, "proj", hook, false).unwrap().saved);
}

/// Removing files that were edited by hand asks first.
fn remove_edited(s: &Server, hook: &str) {
    let r = hook_forms::remove(&s.env, "proj", hook, false).unwrap();
    assert!(!r.saved && r.needs_confirm && !r.modified.is_empty(), "{:?}", r.modified);
    assert!(hook_forms::remove(&s.env, "proj", hook, true).unwrap().saved);
}

fn form(s: &Server, hook: &str) -> HookForm {
    hook_forms::get(&s.env, "proj").unwrap().hooks.into_iter().find(|f| f.hook == hook).unwrap()
}

/// Accounts root1, dev1, dev2 and the repository's own authz with `groups`.
fn accounts(s: &Server, groups: &str) {
    let conf = s.env.repo_path("proj").join("conf");
    let passwd = format!("[users]\nroot1 = {PASSWORD}\ndev1 = {PASSWORD}\ndev2 = {PASSWORD}\ndev3 = {PASSWORD}\n");
    std::fs::write(conf.join("passwd"), passwd).unwrap();
    let server = std::fs::read_to_string(conf.join("svnserve.conf")).unwrap();
    if !server.contains("authz-db") {
        std::fs::write(conf.join("svnserve.conf"), format!("{server}authz-db = authz\n")).unwrap();
    }
    std::fs::write(conf.join("authz"), format!("[groups]\n{groups}\n[/]\n* = rw\n")).unwrap();
}

/// `release` holds dev1 through a nested group and an alias stands for dev2.
const GROUPS: &str = "leads = dev1\nrelease = @leads,\n  &second\n\n[aliases]\nsecond = dev2\n";

fn target(s: &Server, path: &str) -> String {
    format!("{}/{}", s.url(), path)
}

/// Add (or overwrite) a file as `user`.
fn put(s: &Server, user: &str, path: &str) -> (bool, String) {
    let file = s.dir.path().join(format!("payload-{user}"));
    std::fs::write(&file, format!("{path} {}", s.youngest())).unwrap();
    s.mucc(user, &["-m", "change", "put", &file.to_string_lossy(), &target(s, path)])
}

fn svn(s: &Server, user: &str, args: &[&str]) -> (bool, String) {
    s.client("svn", user, args)
}

/// Lock and unlock exit with success even when the hook refuses.
fn lock(s: &Server, user: &str, path: &str, more: &[&str]) -> String {
    let url = target(s, path);
    let mut args = vec!["lock", url.as_str()];
    args.extend_from_slice(more);
    svn(s, user, &args).1
}

fn unlock(s: &Server, user: &str, path: &str) -> String {
    svn(s, user, &["unlock", "--force", &target(s, path)]).1
}

fn try_input(op: &str, user: &str, day: u8, time: &str, paths: &[&str]) -> TryInput {
    TryInput {
        op: op.into(),
        user: user.into(),
        day,
        time: time.into(),
        paths: paths.iter().map(|s| s.to_string()).collect(),
        steal: None,
        rev: None,
    }
}

fn verdict(s: &Server, input: TryInput) -> String {
    hook_run::try_op(&s.env, "proj", input).unwrap().verdict
}

fn hook_path(s: &Server, name: &str) -> std::path::PathBuf {
    s.hooks().join(name)
}

fn logs(s: &Server, name: &str) -> String {
    std::fs::read_to_string(s.env.repo_path("proj").join("opensvn-logs").join(name)).unwrap_or_default()
}

fn wait_for<T>(mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "timed out waiting");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A web server on this machine that records the requests; `answer` None: never answers.
struct Web {
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
}

fn web(answer: Option<(u16, &'static str)>) -> Web {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}/hook?key=SECRET-KEY-123", listener.local_addr().unwrap().port());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    std::thread::spawn(move || {
        let mut open = Vec::new();
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut data = Vec::new();
            let mut buf = [0u8; 4096];
            while let Ok(n) = stream.read(&mut buf) {
                                data.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&data);
                let Some((head, body)) = text.split_once("\r\n\r\n") else {
                    if n == 0 {
                        break;
                    }
                    continue;
                };
                let length: usize = head
                    .lines()
                    .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap()))
                    .unwrap_or(0);
                if body.len() >= length || n == 0 {
                    break;
                }
            }
            seen.lock().unwrap().push(String::from_utf8_lossy(&data).into_owned());
            match answer {
                Some((status, body)) => {
                    let _ = write!(stream, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                }
                None => open.push(stream),
            }
        }
    });
    Web { url, requests }
}

impl Web {
    /// The JSON of request number `i`.
    fn body(&self, i: usize) -> Value {
        let request = wait_for(|| self.requests.lock().unwrap().get(i).cloned());
        let body = request.split_once("\r\n\r\n").unwrap().1;
        serde_json::from_str(body).unwrap_or_else(|e| panic!("{e}: {request}"))
    }
}

// ------------------------------------------------------------------ start-commit

#[test]
fn start_commit_accounts_groups_exceptions_and_the_original_script() {
    let s = server();
    accounts(&s, GROUPS);
    s.script("start-commit", "#!/bin/sh\necho \"$2\" >>\"${0%/*}/../ran\"\n");
    assert_eq!(form(&s, "start-commit").state, "custom");
    save(&s, "start-commit", access(&["@release"], &["root1"], "发布期间只有发布组能提交。\nit's \"quoted\" $(id) \\ 100%"));
    let f = form(&s, "start-commit");
    assert_eq!((f.state.as_str(), f.local_script.as_deref()), ("active", Some("start-commit.local")), "{f:?}");
    assert!(f.modified.is_empty() && f.permission_issues.is_empty() && f.error.is_none(), "{f:?}");
    assert_eq!(f.config.unwrap()["allowed"], json!(["@release"]));

    // Nested group, alias, exception; the original script still runs.
    allowed(put(&s, "dev1", "trunk/a"));
    allowed(put(&s, "dev2", "trunk/b"));
    allowed(put(&s, "root1", "trunk/c"));
    assert_eq!(std::fs::read_to_string(s.env.repo_path("proj").join("ran")).unwrap(), "dev1\ndev2\nroot1\n");

    // Changing the group takes effect without saving again.
    accounts(&s, "leads = root1\nrelease = @leads\n");
    let out = put(&s, "dev1", "trunk/a");
    refused(&out, "发布期间只有发布组能提交。\nit's \"quoted\" $(id) \\ 100%");
    assert!(out.1.contains("blocked by start-commit hook (exit code 1) with output:"), "{}", out.1);
    // The trial says what the client says (the same script decides).
    let tried = hook_run::try_op(&s.env, "proj", try_input("commit", "dev1", 1, "10:00", &["/trunk/a"])).unwrap();
    assert_eq!(tried.verdict, "refuse");
    assert_eq!(tried.output.trim_end().split_once("E165001: ").unwrap().1, out.1.trim_end().split_once("E165001: ").unwrap().1);
    assert_eq!(tried.steps[0].result, "refuse");
    assert_eq!(tried.steps[1].result, "skipped", "the original script after it");
    assert_eq!(tried.steps[2].result, "none");
    assert_eq!(verdict(&s, try_input("commit", "root1", 1, "10:00", &[])), "unknown", "the original script is not tried");

    // Switched off and on again.
    hook_files::disable(&s.env, "proj", "start-commit").unwrap();
    assert_eq!(form(&s, "start-commit").state, "disabled");
    allowed(put(&s, "dev1", "trunk/a"));
    hook_files::enable(&s.env, "proj", "start-commit").unwrap();
    refused(&put(&s, "dev1", "trunk/a"), "发布期间");

    // Settings that cannot be read, or are cut short, refuse.
    let conf = s.read("opensvn-start-commit.conf");
    std::fs::write(hook_path(&s, "opensvn-start-commit.conf"), conf.replace("OPENSVN_CONF_END='1'\n", "")).unwrap();
    refused(&put(&s, "root1", "trunk/c"), "设置不完整");
    assert_eq!(form(&s, "start-commit").state, "manual");
    std::fs::remove_file(hook_path(&s, "opensvn-start-commit.conf")).unwrap();
    refused(&put(&s, "root1", "trunk/c"), "设置读不到");
    std::fs::write(hook_path(&s, "opensvn-start-commit.conf"), &conf).unwrap();

    // Without the authz file a rule with a group cannot be judged; without groups it is not read.
    let authz = s.env.repo_path("proj").join("conf/authz");
    let server_conf = s.env.repo_path("proj").join("conf/svnserve.conf");
    let text = std::fs::read_to_string(&server_conf).unwrap();
    std::fs::write(&server_conf, text.replace("authz-db = authz\n", "")).unwrap();
    refused(&put(&s, "dev1", "trunk/a"), "没有设置 authz-db");
    allowed(put(&s, "root1", "trunk/c"));
    std::fs::write(&server_conf, format!("{text}groups-db = groups\n")).unwrap();
    std::fs::write(&authz, "[/]\n* = rw\n").unwrap();
    let tried = hook_run::try_op(&s.env, "proj", try_input("commit", "dev1", 1, "10:00", &[])).unwrap();
    assert_eq!(tried.verdict, "error", "{tried:?}");
    assert!(tried.output.contains("读不到权限文件"), "{}", tried.output);
    assert!(hook_forms::get(&s.env, "proj").unwrap().accounts_error.is_some());
    std::fs::write(s.env.repo_path("proj").join("conf/groups"), "[groups]\nrelease = dev1\n").unwrap();
    allowed(put(&s, "dev1", "trunk/a"));

    // The other layout: the authz file all repositories of the node share.
    std::fs::write(&server_conf, text.replace("authz-db = authz\n", "authz-db = ../../conf/authz\n")).unwrap();
    std::fs::create_dir_all(s.env.conf_dir()).unwrap();
    std::fs::write(s.env.authz_path(), "[groups]\nrelease = dev2\n[/]\n* = rw\n").unwrap();
    allowed(put(&s, "dev2", "trunk/b"));
    refused(&put(&s, "dev1", "trunk/a"), "发布期间");
    assert_eq!(hook_forms::get(&s.env, "proj").unwrap().groups[0].members, ["dev2"]);

    remove(&s, "start-commit");
    assert_eq!(s.read("start-commit"), "#!/bin/sh\necho \"$2\" >>\"${0%/*}/../ran\"\n");
    assert!(!hook_path(&s, "start-commit.local").exists() && !hook_path(&s, "opensvn-start-commit.sh").exists());
    assert_eq!(form(&s, "start-commit").state, "custom");
    allowed(put(&s, "dev2", "trunk/b"));
}

#[test]
fn start_commit_refuses_anonymous_commits() {
    let s = server();
    let conf = s.env.repo_path("proj").join("conf/svnserve.conf");
    let text = std::fs::read_to_string(&conf).unwrap();
    std::fs::write(&conf, text.replace("anon-access = none", "anon-access = write")).unwrap();
    save(&s, "start-commit", access(&["dev1"], &[], "不能匿名提交。"));
    let out = std::process::Command::new(super::tools::find(s.env.node.as_ref(), "svnmucc", false).unwrap().path)
        .args(["--non-interactive", "--no-auth-cache", "-m", "x", "mkdir", &target(&s, "anon")])
        .output()
        .unwrap();
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("不能匿名提交。"), "{out:?}");
    assert_eq!(verdict(&s, try_input("commit", "", 1, "10:00", &[])), "refuse");
}

// ------------------------------------------------------------------ time

#[test]
fn periods_across_midnight_and_the_week() {
    let s = server();
    let mut rule = access(&[], &[], "现在是受限时段。");
    rule["periods"] = json!([{ "days": [1], "start": "18:00", "end": "09:00" }, { "days": [7], "start": "23:00", "end": "01:00" }, { "days": [3], "start": "00:00", "end": "24:00" }]);
    save(&s, "start-commit", rule);
    for (day, time, expected) in [
        (1, "17:59", "pass"),
        (1, "18:00", "refuse"),
        (1, "23:59", "refuse"),
        (2, "00:00", "refuse"),
        (2, "08:59", "refuse"),
        (2, "09:00", "pass"),
        // Monday morning belongs to no period: Monday's starts in the evening.
        (1, "08:00", "pass"),
        (7, "22:59", "pass"),
        (7, "23:00", "refuse"),
        (1, "00:59", "refuse"),
        (1, "01:00", "pass"),
        (3, "00:00", "refuse"),
        (3, "23:59", "refuse"),
        (4, "00:00", "pass"),
    ] {
        assert_eq!(verdict(&s, try_input("commit", "dev1", day, time, &[])), expected, "day {day} {time}");
    }

    // A real commit, with a period that holds the current time and one that does not.
    let c = local_civil(unix_now());
    let today = match weekday_of(&c) {
        0 => 7,
        d => d,
    };
    let mut rule = access(&[], &[], "现在是受限时段。");
    rule["periods"] = json!([{ "days": [today], "start": "00:00", "end": "24:00" }]);
    // Around midnight the day may turn during the test: then the next day is restricted too.
    if c.hour == 23 && c.minute >= 58 {
        rule["periods"][0]["days"] = json!([today, today % 7 + 1]);
    }
    save(&s, "start-commit", rule.clone());
    refused(&put(&s, "dev1", "trunk/a"), "现在是受限时段。");
    // Two and three days away, so that neither the day nor the one before is included.
    rule["periods"] = json!([{ "days": [(today + 2) % 7 + 1], "start": "00:00", "end": "24:00" }]);
    save(&s, "start-commit", rule);
    allowed(put(&s, "dev1", "trunk/a"));
}

// ------------------------------------------------------------------ pre-commit: directory rules

#[test]
fn directory_rules_see_every_change() {
    let s = server();
    accounts(&s, GROUPS);
    let u = |p: &str| target(&s, p);
    s.ok("root1", &["-m", "tree", "mkdir", &u("branches/release"), "mkdir", &u("branches/release/sub"), "mkdir", &u("top")]);
    s.ok("root1", &["-m", "odd", "mkdir", &u("top/%E5%8F%91%20%E5%B8%83"), "mkdir", &u("top/a'b%22c%5Cd")]);
    save(
        &s,
        "pre-commit",
        pre_commit(vec![
            dir_rule("发布分支", "/branches/release/", true, access(&["@release"], &["root1"], "发布分支受保护。")),
            dir_rule("中文目录", "/top/发 布", true, access(&[], &["root1"], "中文目录受保护。")),
            dir_rule("引号目录", "/top/a'b\"c\\d", true, access(&[], &["root1"], "引号目录受保护。")),
            dir_rule("顶层直接子项", "/top", false, access(&[], &["root1", "dev2"], "top 这一层受保护。")),
        ]),
    );
    let f = form(&s, "pre-commit");
    assert_eq!(f.state, "active", "{f:?}");
    assert_eq!(f.config.as_ref().unwrap()["dirs"][0]["path"], "/branches/release");


    let blocked = |result: (bool, String), text: &str| refused(&result, text);
    // Files, folders, properties, deletions; Chinese, spaces, quotes and backslashes.
    blocked(put(&s, "dev3", "branches/release/sub/f"), "发布分支受保护。");
    blocked(svn(&s, "dev3", &["mkdir", "-m", "x", &u("branches/release/new")]), "发布分支受保护。");
    blocked(s.mucc("dev3", &["-m", "x", "propset", "p", "v", &u("branches/release")]), "发布分支受保护。");
    allowed(put(&s, "dev1", "branches/release/sub/f"));
    allowed(put(&s, "root1", "branches/release/g"));
    allowed(put(&s, "dev1", "branches/releaseX"));
    blocked(put(&s, "dev1", "top/%E5%8F%91%20%E5%B8%83/f"), "中文目录受保护。");
    blocked(put(&s, "dev1", "top/a'b%22c%5Cd/f"), "引号目录受保护。");
    // Deleting or replacing a folder above a protected one counts.
    blocked(svn(&s, "dev1", &["rm", "-m", "x", &u("top")]), "中文目录受保护。");
    blocked(s.mucc("dev3", &["-m", "x", "rm", &u("branches")]), "发布分支受保护。");
    let both = svn(&s, "dev3", &["rm", "-m", "x", &u("branches")]);
    blocked(both.clone(), "发布分支受保护。");
    blocked(s.mucc("dev1", &["-m", "x", "rm", &u("top"), "mkdir", &u("top")]), "中文目录受保护。");
    // Only the folder itself and its direct children; all the texts when several refuse.
    blocked(put(&s, "dev1", "top/direct"), "top 这一层受保护。");
    allowed(put(&s, "dev2", "top/direct"));
    s.ok("root1", &["-m", "deeper", "mkdir", &u("top/other"), "mkdir", &u("top/other/deep")]);
    allowed(put(&s, "dev1", "top/other/deep/f"));
    let many = svn(&s, "dev1", &["rm", "-m", "x", &u("top")]).1;
    for text in ["中文目录受保护。", "引号目录受保护。", "top 这一层受保护。"] {
        assert!(many.contains(text), "{many}");
    }

    let tried = hook_run::try_op(&s.env, "proj", try_input("commit", "dev1", 1, "10:00", &["/top/发 布/f", "/top/a'b\"c\\d/f"])).unwrap();
    assert_eq!(tried.verdict, "refuse", "{tried:?}");
    let step = tried.steps.iter().find(|t| t.hook == "pre-commit").unwrap();
    assert_eq!(step.rule.as_deref(), Some("中文目录、引号目录"), "{tried:?}");
    assert!(tried.output.contains("中文目录受保护。\n引号目录受保护。\n"), "{}", tried.output);
    assert_eq!(verdict(&s, try_input("commit", "dev1", 1, "10:00", &["/trunk/x"])), "pass");

    // The group changes: the next commit sees it.
    accounts(&s, "release = dev2\n");
    allowed(put(&s, "dev2", "branches/release/g"));
    blocked(put(&s, "dev1", "branches/release/g"), "发布分支受保护。");

    // Disabled rules stay in the settings and refuse nothing.
    let mut cfg = form(&s, "pre-commit").config.unwrap();
    for r in cfg["dirs"].as_array_mut().unwrap() {
        r["enabled"] = json!(false);
    }
    save(&s, "pre-commit", cfg);
    assert_eq!(form(&s, "pre-commit").state, "no_rule");
    allowed(put(&s, "dev1", "branches/release/g"));
}

/// The chain without directory rules is the one earlier releases wrote; the order with them is
/// merge check, commit rules, directory rules, the original script.
#[test]
fn pre_commit_chain_and_original_script() {
    let s = server();
    accounts(&s, GROUPS);
    let guard = json!({ "admins": ["root1"], "protected": ["/trunk"], "message": "只有管理员可以合并。" });
    let mut rules = hook_rules::RulesConfig::default();
    rules.require_message.enabled = true;
    rules.require_message.min_chars = 4;
    rules.require_message.message = "说明太短。".into();
    s.script("pre-commit", "#!/bin/sh\necho x >>\"${0%/*}/../ran\"\n");
    let dirs = json!([dir_rule("trunk", "/trunk", true, access(&["@release"], &[], "trunk 受保护。"))]);
    save(&s, "pre-commit", json!({ "rules": rules, "guard": guard, "dirs": [] }));
    assert_eq!(s.read("pre-commit"), hooks::chain_text("unix", true, true, false));
    assert!(!s.read("pre-commit").contains("dir-rules"));
    save(&s, "pre-commit", json!({ "rules": rules, "guard": guard, "dirs": dirs }));
    let chain = s.read("pre-commit");
    let at = |needle: &str| chain.find(needle).unwrap_or_else(|| panic!("{needle}: {chain}"));
    assert!(at("opensvn-merge-guard.sh") < at("opensvn-commit-rules.sh"));
    assert!(at("opensvn-commit-rules.sh") < at("opensvn-dir-rules.sh"));
    assert!(at("opensvn-dir-rules.sh") < at("pre-commit.local\" \"$@"));
    let f = form(&s, "pre-commit");
    assert_eq!((f.state.as_str(), f.modified.len()), ("active", 0), "{f:?}");

    let commit = |user: &str, message: &str| s.mucc(user, &["-m", message, "mkdir", &target(&s, &format!("trunk/d{}", s.youngest()))]);
    refused(&commit("dev1", "x"), "说明太短。");
    refused(&commit("root1", "long enough"), "trunk 受保护。");
    allowed(commit("dev1", "long enough"));
    assert_eq!(std::fs::read_to_string(s.env.repo_path("proj").join("ran")).unwrap(), "x\n");

    // The older calls keep the directory rules.
    hook_rules::remove(&s.env, "proj", false).unwrap();
    hooks::uninstall(&s.env, "proj").unwrap();
    assert_eq!(s.read("pre-commit"), hooks::chain_text("unix", false, false, true));
    refused(&commit("root1", "x"), "trunk 受保护。");
    hook_files::disable(&s.env, "proj", "pre-commit").unwrap();
    assert_eq!(form(&s, "pre-commit").state, "disabled");
    hook_files::enable(&s.env, "proj", "pre-commit").unwrap();

    std::fs::write(hook_path(&s, "opensvn-dir-rules.conf"), "OPENSVN_CONF='dir-rules\n").unwrap();
    assert!(!commit("dev1", "long enough").0);
    remove_edited(&s, "pre-commit");
    assert_eq!(s.read("pre-commit"), "#!/bin/sh\necho x >>\"${0%/*}/../ran\"\n");
    assert!(!hook_path(&s, "opensvn-dir-rules.sh").exists() && !hook_path(&s, "pre-commit.local").exists());
}

/// Upgrading a repository set up by 2.11.3: nothing counts as edited, and adding directory
/// rules keeps the rest working.
#[test]
fn settings_of_the_previous_release_stay() {
    let s = server();
    accounts(&s, GROUPS);
    hooks::install(&s.env, "proj", &super::hook_tests::guard_config()).unwrap();
    let mut rules = hook_rules::RulesConfig::default();
    rules.require_message.enabled = true;
    rules.require_message.min_chars = 4;
    rules.require_message.message = "说明太短。".into();
    hook_rules::save(&s.env, "proj", &rules, false).unwrap();
    hook_message::save(&s.env, "proj", &hook_message::MessageConfig { message: "收到版本 {rev}".into() }, false).unwrap();
    for hook in ["pre-commit", "post-commit"] {
        let f = form(&s, hook);
        assert_eq!((f.state.as_str(), f.modified.len()), ("active", 0), "{f:?}");
    }
    let post = form(&s, "post-commit").config.unwrap();
    assert_eq!((post["message_enabled"].clone(), post["message"].clone()), (json!(true), json!("收到版本 {rev}")));
    assert_eq!(post["notify"]["enabled"], json!(false));
    let before = s.read("post-commit");
    save(&s, "post-commit", post);
    assert_eq!(s.read("post-commit"), before, "the same chain, exit code 86 and all");

    let mut cfg = form(&s, "pre-commit").config.unwrap();
    assert_eq!(cfg["guard"]["admins"], json!(["root1"]));
    cfg["dirs"] = json!([dir_rule("分支", "/branches", true, access(&[], &["root1"], "分支受保护。"))]);
    save(&s, "pre-commit", cfg);
    assert!(form(&s, "pre-commit").modified.is_empty());
    refused(&s.put("x", "a", 1), "说明太短。");
    let (ok, out) = s.put("long enough", "a", 1);
    assert!(out.contains("收到版本") && out.contains("exit code 86"), "{ok} {out}");
    refused(&s.mucc("dev1", &["-m", "long enough", "mkdir", &target(&s, "branches/b")]), "分支受保护。");

    // The merge check still works.
    s.ok("root1", &["-m", "long enough", "cp", "HEAD", &target(&s, "trunk"), &target(&s, "branches/feature")]);
    refused(&s.mucc("dev1", &["-m", "long enough", "propset", "svn:mergeinfo", "/branches/feature:1", &target(&s, "trunk")]), "只有管理员可以合并。");
}

#[test]
fn twenty_thousand_files_and_twenty_five_rules_are_quick() {
    let s = server();
    accounts(&s, GROUPS);
    let mut dirs: Vec<Value> = (0..24)
        .map(|i| dir_rule(&format!("r{i}"), &format!("/other/{i}"), i % 2 == 0, access(&["@release"], &[], "no")))
        .collect();
    dirs.push(dir_rule("big", "/trunk/big", true, access(&["@release"], &[], "大目录受保护。")));
    save(&s, "pre-commit", pre_commit(dirs));
    // The script as svn runs it, with an svnlook that answers at once.
    let list: String = (0..20_000).map(|i| format!("A   trunk/big/子目录/file {i}.txt\n")).collect();
    let data = s.dir.path().join("changed");
    std::fs::write(&data, list).unwrap();
    let fake = s.dir.path().join("svnlook");
    std::fs::write(&fake, format!("#!/bin/sh\nif [ \"$1\" = author ]; then echo root1; else cat '{}'; fi\n", data.display())).unwrap();
    s.env.node.set_executable(&fake).unwrap();
    let conf = s.read("opensvn-dir-rules.conf");
    let line = conf.lines().find(|l| l.starts_with("OS_SVNLOOK=")).unwrap().to_string();
    std::fs::write(hook_path(&s, "opensvn-dir-rules.conf"), conf.replace(&line, &format!("OS_SVNLOOK='{}'", fake.display()))).unwrap();
    let started = Instant::now();
    let out = std::process::Command::new(hook_path(&s, "opensvn-dir-rules.sh"))
        .args([s.env.repo_path("proj").to_string_lossy().as_ref(), "1-1"])
        .env_clear()
        .output()
        .unwrap();
    let took = started.elapsed();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stderr), "大目录受保护。\n");
    println!("20000 files, 25 rules: {took:?}");
    assert!(took < Duration::from_secs(3), "{took:?}");
}

// ------------------------------------------------------------------ revision properties

fn set_log(s: &Server, user: &str, rev: u64, text: &str) -> (bool, String) {
    svn(s, user, &["propset", "--revprop", "-r", &rev.to_string(), "svn:log", text, &s.url()])
}

#[test]
fn revision_properties_by_owner_or_list() {
    let s = server();
    accounts(&s, GROUPS);
    allowed(s.put("by dev1", "a", 1));
    let rev = s.youngest();
    // Without the hook svn refuses, and the trial says the same.
    let out = set_log(&s, "dev1", rev, "new");
    let tried = hook_run::try_op(&s.env, "proj", try_input("revprop", "dev1", 1, "10:00", &[])).unwrap();
    assert_eq!(tried.verdict, "refuse");
    assert!(out.1.contains("E165006") && tried.output.contains("E165006"), "{} {}", out.1, tried.output);
    assert_eq!(tried.steps[0].result, "none");

    // An untouched allow-all script of OpenSvn is not kept behind the rules.
    s.script("pre-revprop-change", &hook_defaults::script("unix", "pre-revprop-change"));
    let cfg = |mode: &str, allowed: &[&str]| json!({ "mode": mode, "allowed": allowed, "message": "不能改这条说明。" });
    save(&s, "pre-revprop-change", cfg("own", &[]));
    assert!(!hook_path(&s, "pre-revprop-change.local").exists());
    allowed(set_log(&s, "dev1", rev, "mine"));
    refused(&set_log(&s, "dev2", rev, "theirs"), "不能改这条说明。");
    refused(&set_log(&s, "root1", rev, "theirs"), "不能改这条说明。");
    let out = svn(&s, "dev1", &["propset", "--revprop", "-r", &rev.to_string(), "svn:author", "dev2", &s.url()]);
    refused(&out, "只允许修改提交说明（svn:log），不能改 svn:author。");
    let out = svn(&s, "dev1", &["propdel", "--revprop", "-r", &rev.to_string(), "svn:log", &s.url()]);
    refused(&out, "提交说明不能删除。");

    save(&s, "pre-revprop-change", cfg("listed", &["@release"]));
    allowed(set_log(&s, "dev2", rev, "by a group"));
    refused(&set_log(&s, "root1", rev, "no"), "不能改这条说明。");
    save(&s, "pre-revprop-change", cfg("own_or_listed", &["root1"]));
    allowed(set_log(&s, "dev1", rev, "owner"));
    allowed(set_log(&s, "root1", rev, "listed"));
    refused(&set_log(&s, "dev2", rev, "no"), "不能改这条说明。");
    let mut input = try_input("revprop", "dev1", 1, "10:00", &[]);
    input.rev = Some(rev);
    assert_eq!(verdict(&s, input.clone()), "pass");
    input.user = "dev2".into();
    assert_eq!(verdict(&s, input), "refuse");

    // The original script runs after the rules and still gets the new text.
    s.script("pre-revprop-change.local", "#!/bin/sh\ncat >\"${0%/*}/../seen\"\n");
    accounts(&s, "release = dev2\n");
    save(&s, "pre-revprop-change", cfg("listed", &["@release"]));
    allowed(set_log(&s, "dev2", rev, "第一行\n第二行"));
    assert_eq!(std::fs::read_to_string(s.env.repo_path("proj").join("seen")).unwrap(), "第一行\n第二行");
    hook_files::disable(&s.env, "proj", "pre-revprop-change").unwrap();
    assert!(!set_log(&s, "dev2", rev, "off").0);
    hook_files::enable(&s.env, "proj", "pre-revprop-change").unwrap();
    std::fs::write(hook_path(&s, "opensvn-pre-revprop-change.conf"), "broken\n").unwrap();
    refused(&set_log(&s, "dev2", rev, "x"), "OpenSvn");
    remove_edited(&s, "pre-revprop-change");
    assert_eq!(s.read("pre-revprop-change"), "#!/bin/sh\ncat >\"${0%/*}/../seen\"\n");
}

// ------------------------------------------------------------------ locks

fn pre_lock(allowed: &[&str], paths: &[&str], extensions: &[&str], forbid_steal: bool, except: &[&str]) -> Value {
    json!({
        "allowed": allowed, "paths": paths, "extensions": extensions, "forbid_steal": forbid_steal,
        "steal_exceptions": except, "message": "不能锁定这个文件。"
    })
}

#[test]
fn locking_by_account_path_type_and_takeover() {
    let s = server();
    accounts(&s, GROUPS);
    for f in ["trunk/a.psd", "trunk/b.txt", "trunk/%E8%AE%BE%E8%AE%A1.PSD"] {
        allowed(put(&s, "dev1", f));
    }
    // The original script writes the lock token; OpenSvn must not add anything to it.
    s.script("pre-lock", "#!/bin/sh\nprintf 'opaquelocktoken:mine-%s' \"$3\"\n");
    save(&s, "pre-lock", pre_lock(&["@release"], &["/trunk"], &["*.PSD"], true, &["root1"]));
    let f = form(&s, "pre-lock");
    assert_eq!((f.state.as_str(), f.config.unwrap()["extensions"].clone()), ("active", json!(["psd"])));

    let out = lock(&s, "root1", "trunk/a.psd", &[]);
    assert!(out.contains("W165001: Lock blocked by pre-lock hook (exit code 1) with output:\n不能锁定这个文件。"), "{out}");
    let tried = hook_run::try_op(&s.env, "proj", try_input("lock", "root1", 1, "10:00", &["/trunk/a.psd"])).unwrap();
    assert_eq!((tried.verdict.as_str(), tried.output.as_str()), ("refuse", out.as_str()));
    assert!(lock(&s, "root1", "trunk/%E8%AE%BE%E8%AE%A1.PSD", &[]).contains("不能锁定"));
    assert!(lock(&s, "root1", "trunk/b.txt", &[]).contains("不能锁定"), "not a psd");
    let out = lock(&s, "dev1", "trunk/a.psd", &[]);
    assert!(out.contains("locked by user"), "{out}");
    let shown = s.env.run_tool_ok("svnlook", &["lock", &s.env.repo_path("proj").to_string_lossy(), "/trunk/a.psd"]).unwrap();
    assert!(shown.contains("UUID Token: opaquelocktoken:mine-dev1\n"), "{shown}");

    // Taking a lock over.
    let out = lock(&s, "dev2", "trunk/a.psd", &["--force"]);
    assert!(out.contains("不能锁定这个文件。"), "{out}");
    let mut steal = try_input("lock", "dev2", 1, "10:00", &["/trunk/a.psd"]);
    steal.steal = Some(true);
    assert_eq!(verdict(&s, steal.clone()), "refuse");
    steal.steal = Some(false);
    assert_eq!(verdict(&s, steal), "unknown", "the original script is not tried");
    accounts(&s, "release = dev1, root1\n");
    let out = lock(&s, "root1", "trunk/a.psd", &["--force"]);
    assert!(out.contains("locked by user 'root1'"), "{out}");

    hook_files::disable(&s.env, "proj", "pre-lock").unwrap();
    assert_eq!(form(&s, "pre-lock").state, "disabled");
    hook_files::enable(&s.env, "proj", "pre-lock").unwrap();
    std::fs::remove_file(hook_path(&s, "opensvn-pre-lock.conf")).unwrap();
    assert!(lock(&s, "dev1", "trunk/b.txt", &["--force"]).contains("设置读不到"));
    remove_edited(&s, "pre-lock");
    assert!(s.read("pre-lock").contains("opaquelocktoken:mine-"));
}

#[test]
fn only_the_named_folders_and_file_types_can_be_locked() {
    let s = server();
    accounts(&s, GROUPS);
    for f in ["trunk/a.psd", "trunk/b.txt", "top.psd"] {
        allowed(put(&s, "dev1", f));
    }
    let repo = s.env.repo_path("proj").to_string_lossy().into_owned();
    let check = |user: &str, path: &str, locks: bool| {
        let out = lock(&s, user, path, &[]);
        let held = s.env.run_tool_ok("svnlook", &["lock", &repo, &format!("/{path}")]).unwrap();
        if locks {
            assert!(out.contains("locked by user") && !held.is_empty(), "{user} {path}: {out}");
            svn(&s, user, &["unlock", &target(&s, path)]);
        } else {
            assert!(out.contains("不能锁定这个文件。") && held.is_empty(), "{user} {path}: {out}");
        }
    };

    save(&s, "pre-lock", pre_lock(&[], &["/trunk"], &[], false, &[]));
    assert_eq!(form(&s, "pre-lock").state, "active");
    check("dev1", "trunk/b.txt", true);
    check("dev1", "top.psd", false);

    save(&s, "pre-lock", pre_lock(&[], &[], &["psd"], false, &[]));
    assert_eq!(form(&s, "pre-lock").state, "active");
    check("dev1", "top.psd", true);
    check("dev1", "trunk/b.txt", false);

    save(&s, "pre-lock", pre_lock(&[], &["/trunk"], &["psd"], false, &[]));
    check("dev1", "trunk/a.psd", true);
    check("dev1", "top.psd", false);
    check("dev1", "trunk/b.txt", false);

    // Being on the list does not widen what can be locked.
    save(&s, "pre-lock", pre_lock(&["dev1"], &["/trunk"], &["psd"], false, &[]));
    check("dev1", "trunk/a.psd", true);
    check("dev2", "trunk/a.psd", false);
    check("dev1", "top.psd", false);
    check("dev1", "trunk/b.txt", false);
}

#[test]
fn breaking_somebody_elses_lock() {
    let s = server();
    accounts(&s, GROUPS);
    allowed(put(&s, "dev1", "trunk/a"));
    s.script("pre-unlock", "#!/bin/sh\necho \"$3 $5\" >>\"${0%/*}/../ran\"\n");
    save(&s, "pre-unlock", json!({ "restrict": true, "allowed": ["@leads"], "message": "不能强行解开别人的锁。" }));
    lock(&s, "root1", "trunk/a", &[]);
    let out = unlock(&s, "dev2", "trunk/a");
    assert!(out.contains("W165001: Unlock blocked by pre-unlock hook (exit code 1) with output:\n不能强行解开别人的锁。"), "{out}");
    let tried = hook_run::try_op(&s.env, "proj", try_input("unlock", "dev2", 1, "10:00", &["/trunk/a"])).unwrap();
    assert_eq!((tried.verdict.as_str(), tried.output.as_str()), ("refuse", out.as_str()));
    // Its owner may force it, and so may a listed group; without force the rule is not asked.
    assert!(unlock(&s, "root1", "trunk/a").contains("unlocked"));
    lock(&s, "root1", "trunk/a", &[]);
    assert!(unlock(&s, "dev1", "trunk/a").contains("unlocked"));
    let mut gentle = try_input("unlock", "dev2", 1, "10:00", &["/trunk/a"]);
    gentle.steal = Some(false);
    assert_eq!(verdict(&s, gentle), "unknown");
    accounts(&s, "leads = dev2\n");
    lock(&s, "root1", "trunk/a", &[]);
    assert!(unlock(&s, "dev2", "trunk/a").contains("unlocked"));
    assert!(std::fs::read_to_string(s.env.repo_path("proj").join("ran")).unwrap().contains("dev2 1"));

    lock(&s, "root1", "trunk/a", &[]);
    hook_files::disable(&s.env, "proj", "pre-unlock").unwrap();
    assert_eq!(form(&s, "pre-unlock").state, "disabled");
    hook_files::enable(&s.env, "proj", "pre-unlock").unwrap();
    std::fs::write(hook_path(&s, "opensvn-pre-unlock.conf"), "OPENSVN_CONF=(\n").unwrap();
    assert!(unlock(&s, "dev1", "trunk/a").contains("blocked by pre-unlock"));
    save_over(&s, "pre-unlock", json!({ "restrict": false, "allowed": [], "message": "x" }));
    assert_eq!(form(&s, "pre-unlock").state, "no_rule");
    assert!(unlock(&s, "dev1", "trunk/a").contains("unlocked"));
    remove(&s, "pre-unlock");
    assert!(s.read("pre-unlock").contains("ran"));
}

/// Saving over files that were edited by hand asks first.
fn save_over(s: &Server, hook: &str, config: Value) {
    let r = hook_forms::save(&s.env, "proj", hook, &config, false).unwrap();
    assert!(!r.saved && r.needs_confirm && !r.modified.is_empty(), "{:?}", r.modified);
    assert!(hook_forms::save(&s.env, "proj", hook, &config, true).unwrap().saved);
}

// ------------------------------------------------------------------ after the operation

#[test]
fn records_of_changed_messages_and_locks() {
    let s = server();
    accounts(&s, GROUPS);
    allowed(put(&s, "dev1", "trunk/a"));
    allowed(put(&s, "dev1", "trunk/b"));
    let rev = s.youngest();
    save(&s, "pre-revprop-change", json!({ "mode": "listed", "allowed": ["dev1"], "message": "no" }));
    let keep = |name: &str| format!("#!/bin/sh\necho \"$@\" >>\"${{0%/*}}/../{name}\"\ncat >>\"${{0%/*}}/../{name}\"\n");
    for hook in ["post-revprop-change", "post-lock", "post-unlock"] {
        s.script(hook, &keep(hook));
        save(&s, hook, json!({ "log": true, "notify": notify("") }));
        let f = form(&s, hook);
        assert_eq!((f.state.as_str(), f.modified.len(), f.local_script.clone()), ("active", 0, Some(format!("{hook}.local"))), "{f:?}");
        assert!(f.permission_issues.is_empty(), "{f:?}");
    }
    let repo = |name: &str| std::fs::read_to_string(s.env.repo_path("proj").join(name)).unwrap_or_default();

    allowed(set_log(&s, "dev1", rev, "旧的\t说明\n第二行 \\n"));
    allowed(set_log(&s, "dev1", rev, "新的\n2099-01-01 00:00:00\tforged"));
    let text = wait_for(|| Some(logs(&s, "post-revprop-change.log")).filter(|t| t.lines().count() == 2));
    let line = text.lines().nth(1).unwrap();
    let fields: Vec<&str> = line.split('\t').collect();
    assert_eq!(&fields[1..5], ["dev1", &format!("r{rev}"), "svn:log", "M"], "{line}");
    assert_eq!(fields[5], "旧：旧的\\t说明\\n第二行 \\\\n", "{line}");
    assert_eq!(fields[6], "新：新的\\n2099-01-01 00:00:00\\tforged", "{line}");
    assert!(repo("post-revprop-change").contains("旧的\t说明\n第二行 \\n"), "the original script got the old text");

    let out = svn(&s, "dev1", &["lock", &target(&s, "trunk/a"), &target(&s, "trunk/b")]).1;
    assert!(out.matches("locked by user").count() == 2, "{out}");
    let text = wait_for(|| Some(logs(&s, "post-lock.log")).filter(|t| !t.is_empty()));
    assert!(text.contains("\tdev1\t锁定\t/trunk/a\n") && text.contains("\tdev1\t锁定\t/trunk/b\n"), "{text}");
    wait_for(|| Some(repo("post-lock")).filter(|t| t.contains("/trunk/a\n") && t.contains("/trunk/b")));
    unlock(&s, "dev1", "trunk/a");
    let text = wait_for(|| Some(logs(&s, "post-unlock.log")).filter(|t| !t.is_empty()));
    assert!(text.contains("\t解锁\t/trunk/a\n"), "{text}");
    wait_for(|| Some(repo("post-unlock")).filter(|t| t.ends_with("/trunk/a") || t.ends_with("/trunk/a\n")));

    let page = hook_run::log_read(&s.env, "proj", "post-revprop-change", 1).unwrap();
    assert_eq!((page.lines.len(), page.truncated), (1, true));
    assert!(page.lines[0].contains("forged") && page.path.ends_with("opensvn-logs/post-revprop-change.log"));

    // Over 10 MB: a new file, the old one kept.
    let file = s.env.repo_path("proj").join("opensvn-logs/post-lock.log");
    std::fs::write(&file, "x".repeat(10 * 1024 * 1024 + 1)).unwrap();
    lock(&s, "dev1", "trunk/a", &[]);
    wait_for(|| (logs(&s, "post-lock.log").lines().count() == 1 && logs(&s, "post-lock.log.1").len() > 10 * 1024 * 1024).then_some(()));

    // A record that cannot be written does not stop anything, and the page says so.
    let dir = s.env.repo_path("proj").join("opensvn-logs");
    s.env.node.set_mode(&dir, 0o555).unwrap();
    std::fs::remove_file(dir.join("post-unlock.log")).unwrap_err();
    s.env.node.set_mode(&dir.join("post-unlock.log"), 0o444).unwrap();
    assert!(unlock(&s, "dev1", "trunk/b").contains("unlocked"));
    let f = form(&s, "post-unlock");
    assert_eq!(f.permission_issues, ["opensvn-logs"], "{f:?}");
    s.env.node.set_mode(&dir, 0o755).unwrap();
    assert_eq!(form(&s, "post-unlock").permission_issues, ["opensvn-logs/post-unlock.log"]);

    hook_files::disable(&s.env, "proj", "post-lock").unwrap();
    let before = logs(&s, "post-lock.log");
    lock(&s, "dev1", "trunk/b", &[]);
    assert_eq!(logs(&s, "post-lock.log"), before);
    assert_eq!(form(&s, "post-lock").state, "disabled");
    for hook in ["post-revprop-change", "post-lock", "post-unlock"] {
        save(&s, hook, json!({ "log": false, "notify": notify("") }));
        assert_eq!(form(&s, hook).state, "no_rule");
    }
    remove(&s, "post-lock");
    assert_eq!(s.read("post-lock"), keep("post-lock"));
    // Broken settings: nothing to refuse, and the original script still runs.
    std::fs::write(hook_path(&s, "opensvn-post-unlock.conf"), "broken\n").unwrap();
    save_over(&s, "post-unlock", json!({ "log": true, "notify": notify("") }));
    std::fs::write(hook_path(&s, "opensvn-post-unlock.conf"), "broken\n").unwrap();
    let before = repo("post-unlock");
    lock(&s, "dev1", "trunk/a", &[]);
    assert!(unlock(&s, "dev1", "trunk/a").contains("unlocked"));
    wait_for(|| (repo("post-unlock") != before).then_some(()));
    assert_eq!(form(&s, "post-unlock").state, "manual");
}

#[test]
fn notifications_do_not_delay_and_do_not_leak_the_address() {
    let s = server();
    accounts(&s, GROUPS);
    let ok = web(Some((200, "{\"errcode\":0}")));
    let cfg = |url: &str, message: bool| json!({ "message_enabled": message, "message": "版本 {rev} 收到", "notify": notify(url) });
    save(&s, "post-commit", cfg(&ok.url, true));
    let f = form(&s, "post-commit");
    assert_eq!((f.state.as_str(), f.modified.len()), ("active", 0), "{f:?}");
    assert_eq!(f.config.unwrap()["notify"]["url"], json!(ok.url));
    // The address is in its own private file and nowhere else.
    use std::os::unix::fs::PermissionsExt;
    let url_file = std::fs::metadata(hook_path(&s, "opensvn-post-commit.url")).unwrap();
    assert_eq!(url_file.permissions().mode() & 0o777, 0o600);
    for name in ["post-commit", "opensvn-post-commit.sh", "opensvn-post-commit.conf"] {
        assert!(!s.read(name).contains("SECRET"), "{name}");
    }
    let message = "说明 \"quoted\" \\back\\ $(id)\n第二行\t{rev} \u{1}";
    let (_, out) = s.put("first", "a", 1);
    assert!(out.contains("版本 2 收到") && out.contains("exit code 86"), "{out}");
    let rev = s.youngest();
    assert_eq!(ok.body(0), json!({ "text": format!("仓库 proj 版本 {rev}：dev1 提交了修改\nfirst") }));
    let last = wait_for(|| form(&s, "post-commit").last_notify);
    assert!(last.ok && last.error.is_none() && last.time.len() == 25 && &last.time[22..23] == ":", "{last:?}");

    // JSON escaping of everything a message can hold.
    save(&s, "pre-revprop-change", json!({ "mode": "listed", "allowed": ["dev1"], "message": "no" }));
    save(&s, "post-revprop-change", json!({ "log": false, "notify": notify(&ok.url) }));
    let file = s.dir.path().join("message");
    std::fs::write(&file, message).unwrap();
    allowed(svn(&s, "dev1", &["propset", "--revprop", "-r", &rev.to_string(), "svn:log", "-F", &file.to_string_lossy(), &s.url()]));
    assert_eq!(ok.body(1)["text"].as_str().unwrap(), format!("仓库 proj 版本 {rev}：dev1 修改了 svn:log\n{message}"));

    // The formats of the robots, and a long message cut at a character.
    for (format, pointer) in [("wecom", "/text/content"), ("dingtalk", "/text/content"), ("feishu", "/content/text"), ("slack", "/text")] {
        let conf = s.read("opensvn-post-commit.conf");
        let line = conf.lines().find(|l| l.starts_with("OS_FORMAT=")).unwrap().to_string();
        std::fs::write(hook_path(&s, "opensvn-post-commit.conf"), conf.replace(&line, &format!("OS_FORMAT='{format}'"))).unwrap();
        let n = ok.requests.lock().unwrap().len();
        let long = "长".repeat(900);
        s.put(&long, &format!("f-{format}"), 1);
        let body = ok.body(n);
        let text = body.pointer(pointer).unwrap_or_else(|| panic!("{format}: {body}")).as_str().unwrap();
        assert!(text.ends_with("长长...") && text.len() <= 1803 && !text.contains('\u{fffd}'), "{format}: {}", text.len());
    }
    assert_eq!(ok.body(2)["msgtype"], "text");
    save_over(&s, "post-commit", cfg(&ok.url, true));

    // A robot that says no, one that refuses, one that never answers.
    let wait_fail = |url: &str| {
        let _ = std::fs::remove_file(s.env.repo_path("proj").join("opensvn-logs/post-commit.notify"));
        save_url(&s, url);
        let started = Instant::now();
        let (_, out) = s.put("next", &format!("g{}", s.youngest()), 1);
        let took = started.elapsed();
        assert!(!out.contains("SECRET"), "{out}");
        assert!(took < Duration::from_secs(2), "{took:?}: {out}");
        let last = wait_for(|| form(&s, "post-commit").last_notify);
        assert!(!last.ok && !format!("{last:?}").contains("SECRET"), "{last:?}");
        last.error.unwrap()
    };
    let gone = web(Some((500, "boom SECRET")));
    assert_eq!(wait_fail(&gone.url), "对方返回 HTTP 500");
    let silent = web(None);
    assert_eq!(wait_fail(&silent.url), "连接超时（5 秒）");
    assert!(wait_fail("http://127.0.0.1:1/x?key=SECRET").starts_with("连不上通知地址（curl 退出码 7）"));

    // Test sends from the repository's machine, with the same answers.
    let r = hook_run::notify_test(&s.env, "proj", &ok.url).unwrap();
    assert!(r.ok && r.error.is_none(), "{r:?}");
    let r = hook_run::notify_test(&s.env, "proj", &gone.url).unwrap();
    assert_eq!((r.ok, r.error.as_deref()), (false, Some("对方返回 HTTP 500")));
    for bad in ["ftp://x/SECRET", "http://a b/SECRET", "http://x/\"SECRET", "file:///etc/SECRET", "http://"] {
        let e = hook_run::notify_test(&s.env, "proj", bad).unwrap_err();
        assert!(!e.message.contains("SECRET"), "{}", e.message);
        let e = hook_forms::save(&s.env, "proj", "post-commit", &cfg(bad, true), false).unwrap_err();
        assert!(!e.message.contains("SECRET"), "{}", e.message);
    }

    // The message alone again is the old chain; the notification alone prints nothing.
    save(&s, "post-commit", cfg("", true));
    assert!(!hook_path(&s, "opensvn-post-commit.sh").exists() && !hook_path(&s, "opensvn-post-commit.url").exists());
    assert!(!s.read("post-commit").contains("opensvn-post-commit"));
    let quiet = web(Some((200, "")));
    save(&s, "post-commit", cfg(&quiet.url, false));
    let (ok_commit, out) = s.put("quiet", "q", 1);
    assert!(ok_commit && !out.contains("收到"), "{out}");
    quiet.body(0);
    let cfg_back = form(&s, "post-commit").config.unwrap();
    assert_eq!((cfg_back["message_enabled"].clone(), cfg_back["message"].clone()), (json!(false), json!("版本 {rev} 收到")));

    // The older calls leave the notification in place.
    hook_message::save(&s.env, "proj", &hook_message::MessageConfig { message: "又回来了 {rev}".into() }, false).unwrap();
    assert!(form(&s, "post-commit").modified.is_empty());
    let (_, out) = s.put("both", "r", 1);
    assert!(out.contains("又回来了"), "{out}");
    quiet.body(1);
    hook_message::remove(&s.env, "proj", false).unwrap();
    let f = form(&s, "post-commit");
    assert_eq!((f.state.as_str(), f.modified.len()), ("active", 0), "{f:?}");
    assert!(!hook_message::status(&s.env, "proj").unwrap().installed);
    allowed(s.put("again", "t", 1));
    quiet.body(2);
    remove(&s, "post-commit");
    assert_eq!(form(&s, "post-commit").state, "none");
    for name in ["post-commit", "opensvn-post-commit.url", "opensvn-post-commit.sh"] {
        assert!(!hook_path(&s, name).exists(), "{name}");
    }
}

/// Change only the address of the post-commit notification.
fn save_url(s: &Server, url: &str) {
    std::fs::write(hook_path(s, "opensvn-post-commit.url"), url).unwrap();
}

// ------------------------------------------------------------------ the forms themselves

#[test]
fn states_of_scripts_that_are_not_opensvns() {
    let s = server();
    let forms = hook_forms::get(&s.env, "proj").unwrap();
    assert_eq!(forms.platform, "unix");
    assert_eq!(forms.hooks.len(), 9);
    assert!(forms.hooks.iter().all(|f| f.state == "none" && f.config.is_none() && f.defaults.is_object()), "{forms:?}");
    assert_eq!(forms.users.iter().map(|u| u.name.as_str()).collect::<Vec<_>>(), ["root1", "dev1"]);
    assert_eq!(forms.server_time.len(), 25, "{}", forms.server_time);
    accounts(&s, GROUPS);
    let forms = hook_forms::get(&s.env, "proj").unwrap();
    let members = |n: &str| forms.groups.iter().find(|g| g.name == n).unwrap().members.clone();
    assert_eq!(members("release"), ["dev2", "dev1"]);
    assert!(forms.accounts_error.is_none());

    // Groups that include each other: neither the page nor the script goes round for ever.
    // (svnserve itself refuses to serve such a file.)
    accounts(&s, "loop1 = @loop2, dev1\nloop2 = @loop1\n");
    let forms = hook_forms::get(&s.env, "proj").unwrap();
    assert_eq!(forms.groups.iter().find(|g| g.name == "loop2").unwrap().members, ["dev1"]);
    save(&s, "start-commit", access(&["@loop2"], &[], "no"));
    assert_eq!(verdict(&s, try_input("commit", "dev1", 1, "10:00", &[])), "pass");
    assert_eq!(verdict(&s, try_input("commit", "dev2", 1, "10:00", &[])), "refuse");
    remove(&s, "start-commit");

    std::fs::copy(hook_path(&s, "pre-lock.tmpl"), hook_path(&s, "pre-lock")).unwrap();
    s.script("post-lock", "#!/bin/sh\nif then\n");
    s.script("post-unlock.disabled", "#!/bin/sh\n");
    assert_eq!(form(&s, "pre-lock").state, "sample");
    let f = form(&s, "post-lock");
    assert_eq!((f.state.as_str(), f.error.unwrap().line), ("error", Some(2)));
    assert_eq!(form(&s, "post-unlock").state, "disabled");

    // A syntax error in a script of ours after a hand edit.
    save(&s, "start-commit", access(&["root1"], &[], "no"));
    let entry = s.read("start-commit");
    s.script("start-commit", &format!("{entry}fi\n"));
    let f = form(&s, "start-commit");
    assert_eq!((f.state.as_str(), f.modified.clone()), ("error", vec!["start-commit".to_string()]), "{f:?}");
    s.script("start-commit", &format!("{entry}# mine\n"));
    assert_eq!(form(&s, "start-commit").state, "manual");
    save_over(&s, "start-commit", access(&["root1"], &[], "no"));
    assert!(form(&s, "start-commit").modified.is_empty());
    assert!(hook_files::backups(&s.env, "proj", "start-commit").unwrap().len() == 1);
    let listed = hook_files::list(&s.env, "proj").unwrap();
    assert!(listed.files.iter().any(|f| f.name == "start-commit" && f.opensvn));
    s.env.node.set_mode(&hook_path(&s, "opensvn-start-commit.sh"), 0o644).unwrap();
    assert_eq!(form(&s, "start-commit").permission_issues, ["opensvn-start-commit.sh"]);
}

#[test]
fn bad_input_writes_nothing_and_a_failed_save_is_undone() {
    let s = server();
    let before = listing(&s);
    let mut bad_period = access(&[], &[], "no");
    bad_period["periods"] = json!([{ "days": [1], "start": "10:00", "end": "10:00" }]);
    for (hook, config) in [
        ("start-commit", access(&["a;rm"], &[], "no")),
        ("start-commit", access(&["@a b"], &[], "no")),
        ("start-commit", access(&[], &[], " ")),
        ("start-commit", bad_period),
        ("pre-commit", pre_commit(vec![dir_rule("x", "trunk", true, access(&[], &[], "no"))])),
        ("pre-commit", json!({ "rules": hook_rules::RulesConfig::default(), "guard": { "admins": ["@g"], "protected": ["/trunk"], "message": "m" }, "dirs": [] })),
        ("pre-lock", pre_lock(&[], &["/a/../b"], &[], false, &[])),
        ("pre-lock", pre_lock(&[], &[], &["a b"], false, &[])),
        ("pre-revprop-change", json!({ "mode": "all", "allowed": [], "message": "m" })),
        ("post-lock", json!({ "log": true, "notify": { "enabled": true, "url": "" } })),
        ("nope", json!({})),
    ] {
        assert!(hook_forms::save(&s.env, "proj", hook, &config, false).is_err(), "{hook} {config}");
    }
    assert_eq!(listing(&s), before);

    // The settings file cannot be written: what was already written and moved goes back.
    s.script("start-commit", "#!/bin/sh\nexit 0\n# mine\n");
    std::fs::create_dir(hook_path(&s, "opensvn-start-commit.conf")).unwrap();
    let before = listing(&s);
    assert!(hook_forms::save(&s.env, "proj", "start-commit", &access(&[], &[], "no"), true).is_err());
    assert_eq!(listing(&s), before);
    std::fs::create_dir(hook_path(&s, "opensvn-dir-rules.conf")).unwrap();
    s.script("pre-commit", "#!/bin/sh\n# mine\n");
    let before = listing(&s);
    let guard = json!({ "admins": ["root1"], "protected": ["/trunk"], "message": "m" });
    let cfg = json!({ "rules": hook_rules::RulesConfig::default(), "guard": guard, "dirs": [dir_rule("x", "/", true, access(&[], &[], "no"))] });
    assert!(hook_forms::save(&s.env, "proj", "pre-commit", &cfg, true).is_err());
    assert_eq!(listing(&s), before);
}

/// The files of `hooks/` that are not backups, with their contents.
fn listing(s: &Server) -> Vec<(String, Vec<u8>)> {
    let mut names: Vec<(String, Vec<u8>)> = std::fs::read_dir(s.hooks())
        .unwrap()
        .map(|e| e.unwrap())
        .filter(|e| e.file_type().unwrap().is_file())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap()))
        .filter(|(n, _)| !n.contains(".bak-"))
        .collect();
    names.sort();
    names
}

/// The contents of the backups of `name` in `hooks/`.
fn backups_of(s: &Server, name: &str) -> Vec<String> {
    let prefix = format!("{name}.bak-");
    let names = std::fs::read_dir(s.hooks()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned());
    names.filter(|n| n.starts_with(&prefix)).map(|n| s.read(&n)).collect()
}

const BROKEN: &str = "OPENSVN_CONF='broken\n";

#[test]
fn one_unreadable_part_of_pre_commit_keeps_the_other_two() {
    let guard = json!({ "admins": ["root1"], "protected": ["/trunk"], "message": "只有管理员可以合并。" });
    let mut rules = hook_rules::RulesConfig::default();
    rules.require_message.enabled = true;
    rules.require_message.min_chars = 4;
    rules.require_message.message = "说明太短。".into();
    let dirs = json!([dir_rule("trunk", "/trunk", true, access(&["@release"], &[], "trunk 受保护。"))]);
    let full = json!({ "rules": rules, "guard": guard, "dirs": dirs });
    for (broken, part) in [(hooks::CONF_NAME, "guard"), (hook_rules::RULES_CONF, "rules"), ("opensvn-dir-rules.conf", "dirs")] {
        let s = server();
        accounts(&s, GROUPS);
        save(&s, "pre-commit", full.clone());
        let before = form(&s, "pre-commit").config.unwrap();
        std::fs::write(hook_path(&s, broken), BROKEN).unwrap();

        let f = form(&s, "pre-commit");
        assert_eq!((f.state.as_str(), f.modified.clone()), ("manual", vec![broken.to_string()]), "{f:?}");
        let cfg = f.config.unwrap();
        for other in ["guard", "rules", "dirs"] {
            let expected = if other == part { f.defaults[other].clone() } else { before[other].clone() };
            assert_eq!(cfg[other], expected, "{broken}: {other}");
        }
        // Asks first, then saves.
        save_over(&s, "pre-commit", cfg.clone());
        assert_eq!(backups_of(&s, broken), [BROKEN], "{broken}");
        assert_eq!(form(&s, "pre-commit").state, "active", "{broken}");

        let commit = |user: &str, message: &str| s.mucc(user, &["-m", message, "mkdir", &target(&s, &format!("trunk/d{}", s.youngest()))]);
        if part != "rules" {
            refused(&commit("dev1", "x"), "说明太短。");
        }
        if part != "dirs" {
            refused(&commit("root1", "long enough"), "trunk 受保护。");
        }
        if part != "guard" {
            s.ok("dev1", &["-m", "long enough", "cp", "HEAD", &target(&s, "trunk"), &target(&s, "branches/feature")]);
            refused(&s.mucc("dev1", &["-m", "long enough", "propset", "svn:mergeinfo", "/branches/feature:1", &target(&s, "trunk")]), "只有管理员可以合并。");
        }
    }
}

#[test]
fn one_unreadable_part_of_post_commit_keeps_the_other() {
    let url = "http://127.0.0.1:9/hook";
    let full = json!({ "message_enabled": true, "message": "收到版本 {rev}", "notify": { "enabled": true, "url": url } });
    let conf = super::hook_scripts::conf_name("post-commit");
    for broken in [hook_message::MESSAGE_CONF, conf.as_str()] {
        let s = server();
        save(&s, "post-commit", full.clone());
        std::fs::write(hook_path(&s, broken), BROKEN).unwrap();
        let f = form(&s, "post-commit");
        assert_eq!((f.state.as_str(), f.modified.clone()), ("manual", vec![broken.to_string()]), "{f:?}");
        let cfg = f.config.unwrap();
        assert_eq!(cfg["message_enabled"], json!(true));
        if broken == conf {
            assert_eq!(cfg["message"], json!("收到版本 {rev}"));
            // The address has its own file and is not lost with the settings.
            assert_eq!(cfg["notify"], json!({ "enabled": false, "url": url }));
        } else {
            assert_eq!(cfg["message"], f.defaults["message"]);
            assert_eq!(cfg["notify"], full["notify"]);
        }
        assert!(hook_forms::save(&s.env, "proj", "post-commit", &cfg, true).unwrap().saved);
        assert_eq!(backups_of(&s, broken), [BROKEN], "{broken}");
        assert!(backups_of(&s, &super::hook_scripts::url_name("post-commit")).is_empty());
        assert_eq!(s.read(&super::hook_scripts::url_name("post-commit")).trim(), url);
        assert_eq!(form(&s, "post-commit").state, "active");
        let out = s.put("x", "a", 1).1;
        assert!(out.contains(if broken == conf { "收到版本" } else { "提交成功" }), "{out}");
    }
}

#[test]
fn saving_without_the_merge_check_asks_first() {
    let s = server();
    accounts(&s, GROUPS);
    hooks::install(&s.env, "proj", &super::hook_tests::guard_config()).unwrap();
    let dirs = vec![dir_rule("分支", "/branches", true, access(&[], &["root1"], "分支受保护。"))];
    for disabled in [false, true] {
        if disabled {
            hook_files::disable(&s.env, "proj", "pre-commit").unwrap();
        }
        let before = listing(&s);
        let r = hook_forms::save(&s.env, "proj", "pre-commit", &pre_commit(dirs.clone()), false).unwrap();
        assert!(!r.saved && r.needs_confirm, "disabled: {disabled}");
        assert_eq!(r.modified, [hooks::CONF_NAME]);
        assert_eq!(listing(&s), before);
    }

    // Saving with the check, while switched off, leaves it working.
    let mut cfg = form(&s, "pre-commit").config.unwrap();
    cfg["dirs"] = json!(dirs);
    save(&s, "pre-commit", cfg);
    s.ok("root1", &["-m", "long enough", "cp", "HEAD", &target(&s, "trunk"), &target(&s, "branches/feature")]);
    refused(&s.mucc("dev1", &["-m", "long enough", "propset", "svn:mergeinfo", "/branches/feature:1", &target(&s, "trunk")]), "只有管理员可以合并。");

    assert!(hook_forms::save(&s.env, "proj", "pre-commit", &pre_commit(dirs), true).unwrap().saved);
    assert!(!hook_path(&s, hooks::CONF_NAME).exists() && !s.read("pre-commit").contains("merge-guard"));
}

#[test]
fn without_a_utf8_locale_chinese_rules_refuse() {
    let s = server_in("C");
    save(&s, "pre-commit", pre_commit(vec![dir_rule("中文", "/trunk/中文", true, access(&[], &[], "受保护。"))]));
    let out = s.put("x", "%E4%B8%AD%E6%96%87", 1);
    // The script picks a UTF-8 locale itself, so the path is read and matched (svnserve in the
    // C locale cannot pass the Chinese text on).
    assert!(!out.0 && out.1.contains("blocked by pre-commit"), "{}", out.1);
    save(&s, "pre-lock", pre_lock(&["root1"], &["/trunk/中文"], &[], false, &[]));
    save(&s, "pre-commit", pre_commit(vec![]));
    allowed(s.put("x", "%E4%B8%AD%E6%96%87", 1));
    let out = lock(&s, "dev1", "trunk/%E4%B8%AD%E6%96%87", &[]);
    // Not locked, either way: the script refuses (macOS), or svnserve cannot even start a hook
    // whose argument it cannot convert (Linux).
    let refused_it = out.contains("blocked by pre-lock") || (out.contains("Failed to start") && out.contains("pre-lock' hook"));
    assert!(out.contains("E200009") && refused_it, "svnserve in the C locale must not let it pass: {out}");
    let repo = s.env.repo_path("proj").to_string_lossy().into_owned();
    assert_eq!(s.env.run_tool_ok("svnlook", &["lock", &repo, "/trunk/中文"]).unwrap(), "");
}

#[test]
fn script_texts_keep_their_promises() {
    for hook in hook_files::STANDARD {
        if hook == "pre-commit" {
            continue;
        }
        let win = hook_scripts::check_text("windows", hook);
        assert!(win.starts_with('\u{feff}') && win.contains(&format!("$key = '{hook}'")), "{hook}");
        if hook != "post-commit" {
            let bat = hook_scripts::entry_text("windows", hook);
            assert!(bat.is_ascii() && !bat.replace("\r\n", "").contains('\n'), "{hook}");
        }
    }
}
