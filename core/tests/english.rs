// The compiled `opensvn-core` in English: text made at the time of an operation, form defaults,
// the exported command log, and hooks installed in Chinese seen afterwards in English.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Lines, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{json, Value};

struct Core {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Lines<BufReader<ChildStdout>>,
    id: u64,
}

impl Core {
    /// Everything it writes stays under `root`.
    fn start(root: &Path, lang: &str) -> Core {
        let home = root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_opensvn-core"))
            .arg("--config-dir")
            .arg(root.join("config"))
            .args(["--lang", lang])
            .env("HOME", &home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start opensvn-core");
        let stdin = child.stdin.take();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut core = Core { child, stdin, lines, id: 0 };
        core.ok(
            "server_node_set",
            json!({ "node": "local", "patch": { "root": root.join("repos"), "backup_dir": root.join("backups") } }),
        );
        core
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let line = json!({ "id": self.id, "method": method, "params": params }).to_string();
        writeln!(self.stdin.as_mut().unwrap(), "{line}").unwrap();
        loop {
            let v: Value = serde_json::from_str(&self.lines.next().unwrap().unwrap()).unwrap();
            if v["id"] == self.id {
                return v;
            }
        }
    }

    fn ok(&mut self, method: &str, params: Value) -> Value {
        let reply = self.call(method, params);
        assert!(reply.get("err").is_none(), "{method}: {reply}");
        reply["ok"].clone()
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        self.stdin = None;
        let _ = self.child.wait();
    }
}

fn have_svn() -> bool {
    Command::new("svnadmin").arg("--version").output().is_ok() && Command::new("svn").arg("--version").output().is_ok()
}

fn has_chinese(value: &Value) -> bool {
    value.to_string().chars().any(|c| matches!(c, '\u{3000}'..='\u{303f}' | '\u{4e00}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}'))
}

/// The log messages of revision 1 of a repository under `root`.
fn first_log(root: &Path, repo: &str) -> String {
    let url = format!("file://{}", root.join("repos").join(repo).display());
    let out = Command::new("svn")
        .args(["log", "--non-interactive", "--xml", "-r", "1", &url])
        .env("HOME", root.join("home"))
        .env("LC_ALL", "en_US.UTF-8")
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn text_made_in_english_has_no_chinese() {
    if !have_svn() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::start(dir.path(), "en");
    core.ok("repo_admin_create", json!({ "node": "local", "name": "demo", "standardLayout": true }));
    assert!(first_log(dir.path(), "demo").contains("OpenSvn: create the standard folders trunk, branches and tags"));

    let repo = json!({ "node": "local", "repo": "demo" });
    let rules = core.ok("hook_rules_get", repo.clone());
    assert_eq!(rules["defaults"]["require_message"]["message"], "Write a commit message (at least 5 characters).");
    assert!(!has_chinese(&rules), "{rules}");
    let message = core.ok("hook_message_get", repo);
    assert_eq!(message["defaults"]["message"], "Committed as revision {rev}.");

    let refused = core.call("repo_admin_create", json!({ "node": "local", "name": "demo" }));
    assert!(!has_chinese(&refused), "{refused}");

    core.call("svn_info", json!({ "path": dir.path() }));
    let log = core.ok("cmdlog_export", json!({ "filter": {}, "format": "text" }));
    assert!(log.as_str().unwrap().starts_with("# OpenSvn command log (passwords masked)\n"), "{log}");
    assert!(!has_chinese(&log), "{log}");
}

#[test]
fn hooks_installed_in_chinese_are_still_recognized_in_english() {
    if !have_svn() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::start(dir.path(), "zh");
    core.ok("repo_admin_create", json!({ "node": "local", "name": "demo", "standardLayout": true }));
    assert!(first_log(dir.path(), "demo").contains("创建标准目录"));

    let repo = json!({ "node": "local", "repo": "demo" });
    let mut rules = core.ok("hook_rules_get", repo.clone())["defaults"].clone();
    rules["require_message"]["enabled"] = true.into();
    core.ok("hook_rules_save", json!({ "node": "local", "repo": "demo", "config": rules }));
    let message = core.ok("hook_message_get", repo.clone())["defaults"].clone();
    core.ok("hook_message_save", json!({ "node": "local", "repo": "demo", "config": message }));

    core.ok("set_lang", json!({ "lang": "en" }));
    let after = core.ok("hook_rules_get", repo.clone());
    assert_eq!(after["installed"], true, "{after}");
    assert_eq!(after["modified"], json!([]));
    // Saved text is the user's own: it does not follow the language.
    assert_eq!(after["config"]["require_message"]["message"], "请写提交说明（至少 5 个字）。");
    let after = core.ok("hook_message_get", repo);
    assert_eq!(after["installed"], true, "{after}");
    assert_eq!(after["modified"], json!([]));
    assert_eq!(after["config"]["message"], "提交成功，版本 {rev}。");
}
