// The Windows hook scripts, run by the real Windows PowerShell and cmd: the decisions that need
// no Subversion (accounts, groups, time, locks, the settings file) and the records.
#![cfg(windows)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use opensvn_core::server::hook_forms::{validate_check, CheckCfg};
use opensvn_core::server::hook_scripts::{check_text, conf_name, conf_text, entry_text, script_name};
use serde_json::{json, Value};

struct Repo {
    dir: tempfile::TempDir,
}

impl Repo {
    fn new() -> Repo {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("hooks")).unwrap();
        std::fs::create_dir_all(dir.path().join("conf")).unwrap();
        std::fs::write(dir.path().join("conf/svnserve.conf"), "[general]\r\nauthz-db = authz\r\n").unwrap();
        let repo = Repo { dir };
        repo.groups("leads = dev1\r\nrelease = @leads,\r\n  &second\r\n\r\n[aliases]\r\nsecond = dev2");
        repo
    }

    fn groups(&self, groups: &str) {
        std::fs::write(self.dir.path().join("conf/authz"), format!("\u{feff}[groups]\r\n{groups}\r\n")).unwrap();
    }

    fn hook(&self, name: &str) -> PathBuf {
        self.dir.path().join("hooks").join(name)
    }

    /// Write the check script of `hook` with its settings and the entry script.
    fn install(&self, hook: &str, cfg: Value) {
        let cfg = validate_check(CheckCfg::from_value(hook, cfg).unwrap()).unwrap();
        std::fs::write(self.hook(&script_name("windows", hook)), check_text("windows", hook)).unwrap();
        std::fs::write(self.hook(&conf_name(hook)), conf_text("windows", hook, &cfg, "no-svnlook.exe")).unwrap();
        std::fs::write(self.hook(&format!("{hook}.bat")), entry_text("windows", hook)).unwrap();
    }

    /// A trial run of the check: exit code and what it said.
    fn attempt(&self, hook: &str, user: &str, day: u8, time: &str, steal: bool, path: &str) -> (i32, String) {
        let mut command = powershell(&self.hook(&script_name("windows", hook)));
        command.arg("--try");
        run(command, &format!("{user}\n{day}\n{time}\n{}\n\n{path}\n", u8::from(steal)))
    }

    /// The hook as svn runs it.
    fn real(&self, hook: &str, args: &[&str], stdin: &str) -> (i32, String) {
        let mut command = Command::new("cmd.exe");
        command.arg("/c").arg(self.hook(&format!("{hook}.bat"))).arg(self.dir.path()).args(args);
        run(command, stdin)
    }
}

fn powershell(script: &Path) -> Command {
    let mut command = Command::new("powershell.exe");
    command.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]).arg(script);
    command
}

fn run(mut command: Command, stdin: &str) -> (i32, String) {
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    (out.status.code().unwrap(), String::from_utf8_lossy(&out.stderr).trim_end().to_string())
}

fn access(allowed: &[&str], exceptions: &[&str], periods: Value) -> Value {
    json!({ "allowed": allowed, "exceptions": exceptions, "periods": periods, "message": "现在不能提交。" })
}

#[test]
fn start_commit_accounts_groups_and_time() {
    let r = Repo::new();
    r.install("start-commit", access(&["@release"], &["root1"], json!([])));
    for user in ["dev1", "dev2", "root1"] {
        assert_eq!(r.attempt("start-commit", user, 1, "10:00", false, ""), (0, String::new()), "{user}");
    }
    for user in ["dev3", "DEV1", ""] {
        assert_eq!(r.attempt("start-commit", user, 1, "10:00", false, ""), (1, "现在不能提交。".to_string()), "{user}");
    }
    assert_eq!(r.real("start-commit", &["dev3"], ""), (1, "现在不能提交。".to_string()));
    assert_eq!(r.real("start-commit", &["dev1"], "").0, 0);
    // The repository's own script runs after the check.
    std::fs::write(r.hook("start-commit.local.bat"), "@echo off\r\necho mine 1>&2\r\nexit /b 1\r\n").unwrap();
    assert_eq!(r.real("start-commit", &["dev1"], ""), (1, "mine".to_string()));
    // Groups are read when the hook runs.
    r.groups("release = dev3");
    assert_eq!(r.attempt("start-commit", "dev3", 1, "10:00", false, "").0, 0);
    assert_eq!(r.attempt("start-commit", "dev1", 1, "10:00", false, "").0, 1);
    std::fs::remove_file(r.dir.path().join("conf/authz")).unwrap();
    assert_eq!(r.attempt("start-commit", "dev1", 1, "10:00", false, "").0, 2);

    r.install("start-commit", access(&[], &[], json!([{ "days": [1], "start": "18:00", "end": "09:00" }, { "days": [7], "start": "23:00", "end": "24:00" }])));
    for (day, time, code) in [(1, "17:59", 0), (1, "18:00", 1), (2, "08:59", 1), (2, "09:00", 0), (7, "23:00", 1), (7, "22:59", 0), (1, "00:00", 0)] {
        assert_eq!(r.attempt("start-commit", "dev1", day, time, false, "").0, code, "{day} {time}");
    }
}

#[test]
fn locks() {
    let r = Repo::new();
    r.install(
        "pre-lock",
        json!({ "allowed": ["@release"], "paths": ["/trunk"], "extensions": ["psd"], "forbid_steal": true,
                "steal_exceptions": ["root1"], "message": "不能锁定这个文件。" }),
    );
    let lock = |user: &str, steal: bool, path: &str| r.attempt("pre-lock", user, 1, "10:00", steal, path).0;
    assert_eq!(lock("dev1", false, "/trunk/a.PSD"), 0);
    assert_eq!(lock("dev3", false, "/trunk/a.psd"), 1);
    assert_eq!(lock("dev3", false, "/trunk/a.txt"), 1);
    assert_eq!(lock("dev3", false, "/branches/a.psd"), 1);
    assert_eq!(lock("dev1", false, "/trunk/a.txt"), 1);
    assert_eq!(lock("dev1", false, "/branches/a.psd"), 1);
    assert_eq!(lock("dev1", true, "/trunk/a.psd"), 1);
    assert_eq!(r.real("pre-lock", &["/trunk/a.psd", "dev3", "comment", "0"], ""), (1, "不能锁定这个文件。".to_string()));
    assert_eq!(r.real("pre-lock", &["/trunk/a.psd", "dev1", "comment", "0"], "").0, 0);

    r.install("pre-unlock", json!({ "restrict": true, "allowed": ["@leads"], "message": "不能强行解开别人的锁。" }));
    let unlock = |user: &str, force: bool| r.attempt("pre-unlock", user, 1, "10:00", force, "/trunk/a").0;
    assert_eq!(unlock("dev1", true), 0);
    assert_eq!(unlock("dev3", true), 1);
    assert_eq!(unlock("dev3", false), 0);
}

#[test]
fn a_broken_settings_file_refuses() {
    let r = Repo::new();
    r.install("start-commit", access(&["dev1"], &[], json!([])));
    for text in ["{", "{\"hook\":\"start-commit\"}", ""] {
        std::fs::write(r.hook(&conf_name("start-commit")), text).unwrap();
        assert_eq!(r.attempt("start-commit", "dev1", 1, "10:00", false, "").0, 2, "{text}");
        assert_eq!(r.real("start-commit", &["dev1"], "").0, 1, "{text}");
    }
}

#[test]
fn locks_are_recorded_and_the_original_script_gets_the_paths() {
    let r = Repo::new();
    r.install("post-lock", json!({ "log": true, "notify": { "enabled": false, "url": "" } }));
    let seen = r.dir.path().join("seen");
    std::fs::write(r.hook("post-lock.local.bat"), format!("@echo off\r\nmore > \"{}\"\r\n", seen.display())).unwrap();
    assert_eq!(r.real("post-lock", &["dev1"], "/trunk/a\n/trunk/中 文\n").0, 0);
    let log = std::fs::read_to_string(r.dir.path().join("opensvn-logs/post-lock.log")).unwrap();
    assert!(log.contains("\tdev1\t锁定\t/trunk/a\n") && log.contains("\t/trunk/中 文\n"), "{log}");
    assert!(std::fs::read_to_string(seen).unwrap().contains("/trunk/a"));
}
