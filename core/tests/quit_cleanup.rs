// Closing the app (stdin of the real `opensvn-core` closes) while an import is running: the process
// must not leave before the half made repository is gone.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// A dump file of `n` empty versions: quick to write here, and far too many to load before the test is done.
fn many_versions(n: u32) -> String {
    let mut dump = String::from("SVN-fs-dump-format-version: 2\n\nUUID: 8f3c2a10-4b92-4d7e-9c12-6e40a81d2b05\n\n");
    for r in 0..=n {
        dump.push_str(&format!("Revision-number: {r}\nProp-content-length: 10\nContent-length: 10\n\nPROPS-END\n\n"));
    }
    dump
}

#[test]
fn closing_in_the_middle_of_an_import_removes_the_repository() {
    let have = |tool: &str| Command::new(tool).arg("--version").output().is_ok_and(|o| o.status.success());
    if !have("svnadmin") {
        eprintln!("skipped: svnadmin is not on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (config, root) = (dir.path().join("config"), dir.path().join("repos"));
    std::fs::create_dir_all(&config).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    let node = json!({ "id": "local", "kind": "local", "name": "这台电脑", "root": root, "port": 3690, "backup_dir": dir.path().join("backups") });
    std::fs::write(config.join("server_nodes.json"), json!({ "nodes": [node] }).to_string()).unwrap();
    let file = dir.path().join("big.dump");
    std::fs::write(&file, many_versions(20_000)).unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_opensvn-core"))
        .arg("--config-dir")
        .arg(&config)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start opensvn-core");
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, lines) = channel::<Value>();
    // Read to the end, as the app does while it waits for the backend to leave.
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let _ = tx.send(serde_json::from_str(&line).expect("every stdout line is JSON"));
        }
    });
    let request = json!({ "id": 1, "method": "repo_load", "params": { "node": "local", "repo": "half", "source": "local", "path": file } });
    writeln!(stdin, "{request}").unwrap();
    loop {
        let v = lines.recv_timeout(Duration::from_secs(60)).expect("progress in time");
        assert!(v.get("id").is_none(), "the import ended before it could be interrupted: {v}");
        if v["payload"]["phase"] == "run" && v["payload"]["revision"].as_u64() > Some(20) {
            break;
        }
    }
    // Removing must take clearly longer than the short pause a quit without work has, so that a
    // backend that does not wait for it is caught.
    let junk = root.join("half").join("junk");
    std::fs::create_dir(&junk).unwrap();
    for i in 0..30_000 {
        std::fs::File::create(junk.join(i.to_string())).unwrap();
    }

    drop(stdin);
    let closed = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        assert!(closed.elapsed() < Duration::from_secs(30), "the backend did not exit");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(status.success(), "{status}");
    assert!(!root.join("half").exists(), "a half made repository was left behind");
}
