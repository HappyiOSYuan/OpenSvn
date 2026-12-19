// Integration tests: drive the compiled `opensvn-core` binary over its stdin/stdout protocol.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use serde_json::{json, Value};

struct Core {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<Value>,
    pending: Vec<Value>,
}

impl Core {
    fn start(config_dir: &Path) -> Core {
        let mut child = Command::new(env!("CARGO_BIN_EXE_opensvn-core"))
            .arg("--config-dir")
            .arg(config_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start opensvn-core");
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let value: Value = serde_json::from_str(&line).expect("every stdout line is JSON");
                if tx.send(value).is_err() {
                    break;
                }
            }
        });
        Core { child, stdin, lines, pending: Vec::new() }
    }

    fn send(&mut self, id: u64, method: &str, params: Value) {
        let line = json!({ "id": id, "method": method, "params": params }).to_string();
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
    }

    /// Next message matching `pred`; others are kept for later.
    fn next(&mut self, pred: impl Fn(&Value) -> bool) -> Value {
        if let Some(i) = self.pending.iter().position(&pred) {
            return self.pending.remove(i);
        }
        loop {
            let v = self.lines.recv_timeout(Duration::from_secs(60)).expect("message in time");
            if pred(&v) {
                return v;
            }
            self.pending.push(v);
        }
    }

    fn reply(&mut self, id: u64) -> Value {
        self.next(|v| v["id"] == id)
    }

    fn call(&mut self, id: u64, method: &str, params: Value) -> Value {
        self.send(id, method, params);
        self.reply(id)
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        self.stdin = None;
        let _ = self.child.wait();
    }
}

fn have_svn() -> bool {
    Command::new("svnadmin").arg("--version").output().is_ok()
        && Command::new("svn").arg("--version").output().is_ok()
}

fn run(args: &[&str], cwd: &Path) {
    let status = Command::new(args[0]).args(&args[1..]).current_dir(cwd).output().unwrap();
    assert!(status.status.success(), "{args:?}: {}", String::from_utf8_lossy(&status.stderr));
}

/// A repository plus one working copy with a file, ready for `svn_status`.
fn working_copy(root: &Path) -> (PathBuf, PathBuf) {
    let repo = root.join("repo");
    let wc = root.join("wc");
    run(&["svnadmin", "create", repo.to_str().unwrap()], root);
    let url = format!("file://{}", repo.display());
    run(&["svn", "checkout", "--non-interactive", &url, wc.to_str().unwrap()], root);
    std::fs::write(wc.join("a.txt"), "hello\n").unwrap();
    run(&["svn", "add", "a.txt"], &wc);
    run(&["svn", "commit", "--non-interactive", "-m", "init", "a.txt"], &wc);
    std::fs::write(wc.join("a.txt"), "hello\nworld\n").unwrap();
    (repo, wc)
}

#[test]
fn unknown_method_and_error_shape() {
    let cfg = tempfile::tempdir().unwrap();
    let mut core = Core::start(cfg.path());
    let r = core.call(1, "no_such_method", json!({}));
    assert_eq!(r["err"]["kind"], "other");
    assert!(r["err"]["message"].as_str().unwrap().contains("unknown method no_such_method"));
    assert!(r.get("ok").is_none());

    let r = core.call(2, "svn_status", json!({ "path": "/definitely/not/here" }));
    assert_eq!(r["id"], 2);
    assert_eq!(r["err"]["kind"], "other");
    assert!(r["err"]["message"].as_str().unwrap().contains("目录不存在"));

    let r = core.call(3, "svn_status", json!({}));
    assert_eq!(r["err"]["kind"], "other");

    let r = core.call(4, "settings_get", Value::Null);
    assert_eq!(r["ok"]["theme"], "system");
    let r = core.call(5, "workspace_list", json!({}));
    assert_eq!(r["ok"], json!([]));
}

#[test]
fn detect_and_app_info() {
    if !have_svn() {
        eprintln!("skipping: svn not installed");
        return;
    }
    let cfg = tempfile::tempdir().unwrap();
    let mut core = Core::start(cfg.path());
    let r = core.call(1, "svn_detect", Value::Null);
    assert_eq!(r["ok"]["kind"], "found", "{r}");
    let r = core.call(2, "app_info", json!({}));
    assert!(r["ok"]["platform"].is_string());
    assert!(r["ok"]["vibrancy"].is_boolean());
    assert_eq!(r["ok"]["svn"]["kind"], "found");
}

#[test]
fn status_and_concurrent_requests() {
    if !have_svn() {
        eprintln!("skipping: svn not installed");
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let (_repo, wc) = working_copy(root.path());
    let cfg = tempfile::tempdir().unwrap();
    let mut core = Core::start(cfg.path());
    let path = wc.to_str().unwrap();

    let r = core.call(1, "svn_status", json!({ "path": path }));
    let list = r["ok"].as_array().unwrap_or_else(|| panic!("{r}"));
    assert!(list.iter().any(|e| e["path"] == "a.txt" && e["status"] == "modified"), "{r}");

    // Two requests in flight at once both come back.
    core.send(10, "svn_info", json!({ "path": path }));
    core.send(11, "svn_status", json!({ "path": path }));
    let a = core.reply(10);
    let b = core.reply(11);
    assert!(a["ok"]["revision"].is_u64(), "{a}");
    assert!(b["ok"].is_array());
}

#[test]
fn update_streams_progress_events() {
    if !have_svn() {
        eprintln!("skipping: svn not installed");
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let (repo, wc) = working_copy(root.path());
    // A second working copy commits a new file, so the first has something to pull.
    let other = root.path().join("other");
    let url = format!("file://{}", repo.display());
    run(&["svn", "checkout", "--non-interactive", &url, other.to_str().unwrap()], root.path());
    std::fs::write(other.join("b.txt"), "new\n").unwrap();
    run(&["svn", "add", "b.txt"], &other);
    run(&["svn", "commit", "--non-interactive", "-m", "second", "b.txt"], &other);

    let cfg = tempfile::tempdir().unwrap();
    let mut core = Core::start(cfg.path());
    let r = core.call(1, "svn_update", json!({ "path": wc.to_str().unwrap(), "credentials": null }));
    assert!(r["ok"]["revision"].as_u64().unwrap() >= 2, "{r}");
    let event = core.next(|v| {
        v["event"] == "svn-progress" && v["payload"]["line"].as_str().is_some_and(|l| l.contains("b.txt"))
    });
    assert_eq!(event["payload"]["op"], "update");
    assert!(event["payload"]["files_done"].as_u64().unwrap() >= 1);
}

#[test]
fn revert_saves_a_snapshot_that_restore_writes_back() {
    if !have_svn() {
        eprintln!("skipping: svn not installed");
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let (_repo, wc) = working_copy(root.path());
    let path = wc.to_str().unwrap();
    let cfg = tempfile::tempdir().unwrap();
    let mut core = Core::start(cfg.path());

    let r = core.call(1, "svn_revert", json!({ "path": path, "files": ["a.txt"] }));
    let id = r["ok"]["snapshot_id"].as_str().expect("snapshot_id").to_string();
    assert_eq!(std::fs::read_to_string(wc.join("a.txt")).unwrap(), "hello\n");

    let r = core.call(2, "snapshot_list", json!({ "path": path }));
    assert_eq!(r["ok"][0]["id"], id.as_str());
    assert_eq!(r["ok"][0]["title"], "还原 1 个文件");
    assert_eq!(r["ok"][0]["files_count"], 1);

    let r = core.call(3, "snapshot_detail", json!({ "path": path, "id": id }));
    assert_eq!(r["ok"]["files"][0]["restore_action"], "write");
    let r = core.call(4, "snapshot_preview", json!({ "path": path, "id": id, "file": "a.txt", "mode": "then" }));
    assert_eq!(r["ok"]["added"], 1);

    let r = core.call(5, "snapshot_restore", json!({ "path": path, "id": id, "files": ["a.txt"], "choices": {} }));
    assert_eq!(r["ok"]["restored"], 1, "{r}");
    assert_eq!(std::fs::read_to_string(wc.join("a.txt")).unwrap(), "hello\nworld\n");

    let r = core.call(6, "snapshot_usage", json!({}));
    assert_eq!(r["ok"]["total_count"], 1);
    let r = core.call(7, "snapshot_delete", json!({ "path": path, "id": id }));
    assert!(r["ok"].is_null() && r.get("err").is_none(), "{r}");
    let r = core.call(8, "snapshot_clear_all", json!({}));
    assert_eq!(r["ok"]["removed"], 0);

    // Locking the snapshot directory makes the next revert fail before it touches anything.
    std::fs::write(cfg.path().join("snapshots"), "x").ok();
    let _ = std::fs::remove_dir_all(cfg.path().join("snapshots"));
    std::fs::write(cfg.path().join("snapshots"), "x").unwrap();
    let r = core.call(9, "svn_revert", json!({ "path": path, "files": ["a.txt"] }));
    assert_eq!(r["err"]["kind"], "snapshot_failed", "{r}");
    let r = core.call(10, "svn_revert", json!({ "path": path, "files": ["a.txt"], "skipSnapshot": true }));
    assert!(r["ok"]["snapshot_id"].is_null(), "{r}");
}

#[test]
fn exits_when_stdin_closes() {
    let cfg = tempfile::tempdir().unwrap();
    let mut core = Core::start(cfg.path());
    core.call(1, "settings_get", json!({}));
    core.stdin = None;
    let start = std::time::Instant::now();
    let status = core.child.wait().unwrap();
    assert!(status.success());
    assert!(start.elapsed() < Duration::from_secs(5));
}
