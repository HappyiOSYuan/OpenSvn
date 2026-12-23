// A core that is killed leaves its svnserve running; the next one has to recognise it, show it as
// its own and stop it, and must never touch a process the record does not describe exactly.
// Every test uses a free port and ends only what it started.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

struct Core {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: std::io::Lines<BufReader<ChildStdout>>,
    id: u64,
}

impl Drop for Core {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Core {
    fn start(config: &Path) -> Core {
        let mut child = Command::new(env!("CARGO_BIN_EXE_opensvn-core"))
            .arg("--config-dir")
            .arg(config)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start opensvn-core");
        let stdin = child.stdin.take();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        Core { child, stdin, lines, id: 0 }
    }

    fn call(&mut self, method: &str) -> Value {
        self.id += 1;
        writeln!(self.stdin.as_mut().unwrap(), "{}", json!({ "id": self.id, "method": method, "params": { "node": "local" } })).unwrap();
        loop {
            let v: Value = serde_json::from_str(&self.lines.next().unwrap().unwrap()).unwrap();
            if v["id"] == self.id {
                return v;
            }
        }
    }

    fn ok(&mut self, method: &str) -> Value {
        let reply = self.call(method);
        assert!(reply.get("err").is_none(), "{method}: {reply}");
        reply["ok"].clone()
    }
}

fn have_svnserve() -> bool {
    Command::new("svnserve").arg("--version").output().is_ok_and(|o| o.status.success())
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn listening(port: u16) -> bool {
    TcpStream::connect(("127.0.0.1", port)).is_ok()
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// A config directory whose local node uses a free port and a root with a space and Chinese in it.
fn config(dir: &Path) -> (std::path::PathBuf, u16) {
    let (config, root, port) = (dir.join("config"), dir.join("版本 库"), free_port());
    std::fs::create_dir_all(&config).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    let node = json!({ "id": "local", "kind": "local", "name": "test", "root": root, "port": port, "backup_dir": dir.join("backups"), "listen": "local" });
    std::fs::write(config.join("server_nodes.json"), json!({ "nodes": [node] }).to_string()).unwrap();
    (config, port)
}

/// Start the server through a core and kill the core without letting it clean up.
fn leave_behind(config: &Path) -> Value {
    let mut core = Core::start(config);
    let status = core.ok("server_start");
    assert_eq!(status["state"], "running", "{status}");
    status
}

fn kill(pid: u64) {
    let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
}

#[test]
fn a_new_core_takes_over_and_stops_the_left_over_server() {
    if !have_svnserve() {
        eprintln!("skipped: svnserve is not on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (config, port) = config(dir.path());
    let pid = leave_behind(&config)["pid"].as_u64().unwrap();
    assert!(listening(port), "the server outlives the killed core");

    let mut core = Core::start(&config);
    let status = core.ok("server_status");
    assert_eq!((status["state"].as_str(), status["pid"].as_u64()), (Some("running"), Some(pid)), "{status}");
    let status = core.ok("server_stop");
    assert_eq!(status["state"], "stopped", "{status}");
    assert!(!listening(port));
    assert!(!config.join("svnserve_process.json").exists());
}

#[test]
fn closing_the_app_stops_a_left_over_server() {
    if !have_svnserve() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (config, port) = config(dir.path());
    leave_behind(&config);
    let mut core = Core::start(&config);
    // Nothing asked about the server: quitting alone has to find it.
    drop(core.stdin.take());
    wait_until("the core exits", || core.child.try_wait().unwrap().is_some());
    wait_until("the server stops", || !listening(port));
}

#[test]
fn a_record_that_names_another_process_is_dropped_and_nothing_is_killed() {
    if !have_svnserve() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (config, port) = config(dir.path());
    let pid = leave_behind(&config)["pid"].as_u64().unwrap();
    let file = config.join("svnserve_process.json");
    let record: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let mut other = Command::new("sleep").arg("30").spawn().unwrap();
    for (key, value) in [("pid", json!(other.id())), ("process_start", json!("Mon Jan  1 00:00:00 2001")), ("root", json!("/elsewhere"))] {
        let mut wrong = record.clone();
        wrong[key] = value;
        std::fs::write(&file, wrong.to_string()).unwrap();
        let mut core = Core::start(&config);
        let status = core.ok("server_status");
        assert_eq!(status["state"], "external", "{key}: {status}");
        assert_eq!(core.call("server_stop")["err"]["kind"], "external_svnserve", "{key}");
        assert!(!file.exists(), "{key}");
        assert!(listening(port), "{key}");
    }
    assert!(other.try_wait().unwrap().is_none(), "the unrelated process was ended");
    let _ = other.kill();
    let _ = other.wait();
    kill(pid);
}

#[test]
fn a_server_without_a_record_stays_external() {
    if !have_svnserve() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (config, port) = config(dir.path());
    let mut external = Command::new("svnserve")
        .args(["-d", "--foreground", "--listen-host", "127.0.0.1", "--listen-port", &port.to_string(), "-r"])
        .arg(dir.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_until("svnserve listens", || listening(port));
    let mut core = Core::start(&config);
    assert_eq!(core.ok("server_status")["state"], "external");
    assert_eq!(core.call("server_stop")["err"]["kind"], "external_svnserve");
    drop(core);
    assert!(external.try_wait().unwrap().is_none());
    let _ = external.kill();
    let _ = external.wait();
}
