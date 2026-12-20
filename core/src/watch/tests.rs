// Live-refresh tests against a real throw-away repository. Skipped without svn / svnadmin.
// Watching tests wait at most 3 seconds for an event.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::Value;
use tokio::sync::mpsc::UnboundedReceiver;

use super::*;
use crate::commands;

fn have(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().is_ok()
}

fn svn(args: &[&str], cwd: &Path) {
    let out = Command::new("svn")
        .arg("--non-interactive")
        .args(args)
        .current_dir(cwd)
        .env("LC_ALL", "en_US.UTF-8")
        .output()
        .unwrap();
    assert!(out.status.success(), "svn {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

struct Fx {
    root: PathBuf,
    wc: PathBuf,
    _config: tempfile::TempDir,
    ctx: Ctx,
    rx: UnboundedReceiver<String>,
}

impl Drop for Fx {
    fn drop(&mut self) {
        self.ctx.watch.stop_all();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Fx {
    /// A working copy with a.txt, b.txt and dir/c.txt committed, watched, with its table loaded.
    async fn new() -> Option<Fx> {
        if !have("svn") || !have("svnadmin") {
            eprintln!("skipping: svn / svnadmin not available");
            return None;
        }
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "opensvn-watch-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let repo = root.join("repo");
        assert!(Command::new("svnadmin").arg("create").arg(&repo).status().unwrap().success());
        let wc = root.join("wc");
        let url = format!("file://{}", repo.display());
        svn(&["checkout", &url, wc.to_str().unwrap()], &root);
        std::fs::write(wc.join("a.txt"), "a\n").unwrap();
        std::fs::write(wc.join("b.txt"), "b\n").unwrap();
        std::fs::create_dir(wc.join("dir")).unwrap();
        std::fs::write(wc.join("dir/c.txt"), "c\n").unwrap();
        svn(&["add", "a.txt", "b.txt", "dir"], &wc);
        svn(&["commit", "-m", "init"], &wc);
        let config = tempfile::tempdir().unwrap();
        let (ctx, rx) = Ctx::for_test(config.path().to_path_buf());
        let mut fx = Fx { root, wc, _config: config, ctx, rx };
        let path = fx.path();
        commands::wc_watch(&fx.ctx, path.clone()).unwrap();
        commands::svn_status(&fx.ctx, path).await.unwrap();
        // FSEvents needs a moment before it reports; events from the set-up are dropped.
        tokio::time::sleep(Duration::from_millis(500)).await;
        fx.drain();
        Some(fx)
    }

    fn path(&self) -> String {
        self.wc.to_string_lossy().into_owned()
    }

    fn drain(&mut self) {
        while self.rx.try_recv().is_ok() {}
    }

    /// Collect `wc-status-delta` payloads until `done` accepts the list, or 3 seconds pass.
    async fn deltas_until(&mut self, done: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        let mut seen = Vec::new();
        let end = tokio::time::Instant::now() + Duration::from_secs(3);
        while tokio::time::Instant::now() < end && !done(&seen) {
            if let Ok(Some(line)) = tokio::time::timeout(Duration::from_millis(100), self.rx.recv()).await {
                let v: Value = serde_json::from_str(&line).unwrap();
                if v["event"] == "wc-status-delta" {
                    seen.push(v["payload"].clone());
                }
            }
        }
        seen
    }

    /// Whatever arrives in `ms` milliseconds.
    async fn quiet_deltas(&mut self, ms: u64) -> Vec<Value> {
        let mut seen = Vec::new();
        let end = tokio::time::Instant::now() + Duration::from_millis(ms);
        while tokio::time::Instant::now() < end {
            if let Ok(Some(line)) = tokio::time::timeout(Duration::from_millis(50), self.rx.recv()).await {
                let v: Value = serde_json::from_str(&line).unwrap();
                if v["event"] == "wc-status-delta" {
                    seen.push(v["payload"].clone());
                }
            }
        }
        seen
    }
}

fn upserted(deltas: &[Value], name: &str) -> Option<String> {
    deltas.iter().flat_map(|d| d["upsert"].as_array().unwrap().iter()).find(|s| s["path"] == name).map(|s| s["status_code"].as_str().unwrap().to_string())
}

fn removed(deltas: &[Value], name: &str) -> bool {
    deltas.iter().flat_map(|d| d["remove"].as_array().unwrap().iter()).any(|p| p == name)
}

#[tokio::test(flavor = "multi_thread")]
async fn modify_create_delete_and_revert_reach_the_table() {
    let Some(mut fx) = Fx::new().await else { return };
    std::fs::write(fx.wc.join("a.txt"), "changed\n").unwrap();
    let d = fx.deltas_until(|d| upserted(d, "a.txt").is_some()).await;
    assert_eq!(upserted(&d, "a.txt").as_deref(), Some("modified"));
    assert!(d.iter().all(|x| x["full"] == false && x["path"] == fx.path().as_str()));

    std::fs::write(fx.wc.join("new.txt"), "n\n").unwrap();
    let d = fx.deltas_until(|d| upserted(d, "new.txt").is_some()).await;
    assert_eq!(upserted(&d, "new.txt").as_deref(), Some("unversioned"));

    std::fs::remove_file(fx.wc.join("b.txt")).unwrap();
    let d = fx.deltas_until(|d| upserted(d, "b.txt").is_some()).await;
    assert_eq!(upserted(&d, "b.txt").as_deref(), Some("missing"));

    // Back to the committed content: svn says clean, so it leaves the table.
    std::fs::write(fx.wc.join("a.txt"), "a\n").unwrap();
    let d = fx.deltas_until(|d| removed(d, "a.txt")).await;
    assert!(removed(&d, "a.txt"), "{d:?}");

    // An external `svn revert` changes only the working file and metadata.
    svn(&["revert", "b.txt"], &fx.wc);
    let d = fx.deltas_until(|d| removed(d, "b.txt") || d.iter().any(|x| x["full"] == true)).await;
    let gone = removed(&d, "b.txt") || d.iter().any(|x| x["full"] == true && upserted(std::slice::from_ref(x), "b.txt").is_none());
    assert!(gone, "{d:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn burst_of_changes_is_merged_into_one_delta() {
    let Some(mut fx) = Fx::new().await else { return };
    for i in 0..5 {
        std::fs::write(fx.wc.join("a.txt"), format!("v{i}\n")).unwrap();
        std::fs::write(fx.wc.join("b.txt"), format!("w{i}\n")).unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    let d = fx.deltas_until(|d| upserted(d, "a.txt").is_some() && upserted(d, "b.txt").is_some()).await;
    let more = fx.quiet_deltas(700).await;
    assert_eq!(d.len() + more.len(), 1, "{d:?} {more:?}");
    assert_eq!(d[0]["upsert"].as_array().unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn six_hundred_files_become_one_full_status() {
    let Some(mut fx) = Fx::new().await else { return };
    for i in 0..600 {
        std::fs::write(fx.wc.join(format!("bulk{i}.txt")), "x\n").unwrap();
    }
    let d = fx.deltas_until(|d| d.iter().any(|x| x["full"] == true && x["upsert"].as_array().unwrap().len() >= 600)).await;
    let full = d.iter().find(|x| x["full"] == true).expect("a full status");
    assert_eq!(full["upsert"].as_array().unwrap().len(), 600);
    assert!(full["remove"].as_array().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn removed_directory_and_new_directory_are_handled() {
    let Some(mut fx) = Fx::new().await else { return };
    std::fs::create_dir(fx.wc.join("fresh")).unwrap();
    std::fs::write(fx.wc.join("fresh/f.txt"), "f\n").unwrap();
    let d = fx.deltas_until(|d| upserted(d, "fresh").is_some()).await;
    // svn shows the new directory, not the file inside it.
    assert_eq!(upserted(&d, "fresh").as_deref(), Some("unversioned"));
    assert!(upserted(&d, "fresh/f.txt").is_none());

    std::fs::remove_dir_all(fx.wc.join("dir")).unwrap();
    let d = fx.deltas_until(|d| d.iter().any(|x| x["full"] == true)).await;
    let full = d.iter().find(|x| x["full"] == true).expect("a directory removal gives a full status");
    assert!(full["upsert"].as_array().unwrap().iter().any(|s| s["path"] == "dir" && s["status_code"] == "missing"));
}

#[tokio::test(flavor = "multi_thread")]
async fn external_svn_metadata_change_triggers_full_status() {
    let Some(mut fx) = Fx::new().await else { return };
    // Only `.svn/wc.db` changes here: the file's content stays as it is.
    svn(&["propset", "svn:eol-style", "native", "a.txt"], &fx.wc);
    let d = fx.deltas_until(|d| d.iter().any(|x| x["full"] == true && upserted(std::slice::from_ref(x), "a.txt").is_some())).await;
    assert!(d.iter().any(|x| x["full"] == true && upserted(std::slice::from_ref(x), "a.txt").is_some()), "{d:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn external_change_right_after_our_status_is_not_swallowed() {
    let Some(mut fx) = Fx::new().await else { return };
    // Our own full status has just ended; an external svn call follows at once.
    commands::svn_status(&fx.ctx, fx.path()).await.unwrap();
    svn(&["propset", "svn:eol-style", "native", "b.txt"], &fx.wc);
    let d = fx.deltas_until(|d| d.iter().any(|x| upserted(std::slice::from_ref(x), "b.txt").is_some())).await;
    assert!(upserted(&d, "b.txt").is_some(), "{d:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn idle_after_full_status_does_not_loop() {
    let Some(mut fx) = Fx::new().await else { return };
    svn(&["propset", "svn:eol-style", "native", "a.txt"], &fx.wc);
    let first = fx.deltas_until(|d| d.iter().any(|x| x["full"] == true)).await;
    assert!(first.iter().any(|x| x["full"] == true), "{first:?}");
    // Once idle, our own full status must not trigger another one, again and again.
    let idle = fx.quiet_deltas(3000).await;
    let fulls = idle.iter().filter(|x| x["full"] == true).count();
    assert!(fulls <= 1, "full statuses keep coming: {idle:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn own_write_pauses_then_runs_one_full_status() {
    let Some(mut fx) = Fx::new().await else { return };
    let guard = fx.ctx.watch.begin_write(&fx.path());
    std::fs::write(fx.wc.join("a.txt"), "during\n").unwrap();
    assert!(fx.quiet_deltas(900).await.is_empty(), "no push while our own write runs");
    drop(guard);
    let d = fx.deltas_until(|d| d.iter().any(|x| x["full"] == true)).await;
    let full = d.iter().find(|x| x["full"] == true).expect("a full status after the write");
    assert!(full["upsert"].as_array().unwrap().iter().any(|s| s["path"] == "a.txt"));
    // The full status is written to the disk cache.
    let cached = commands::svn_status_cached(&fx.ctx, fx.path()).unwrap().expect("cache");
    assert!(cached.items.iter().any(|s| s.path == "a.txt"));
}

#[tokio::test(flavor = "multi_thread")]
async fn unwatch_stops_events() {
    let Some(mut fx) = Fx::new().await else { return };
    commands::wc_unwatch(&fx.ctx, fx.path()).unwrap();
    assert!(!fx.ctx.watch.is_watching(&fx.path()));
    std::fs::write(fx.wc.join("a.txt"), "x\n").unwrap();
    assert!(fx.quiet_deltas(900).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn targeted_status_returns_only_asked_items() {
    let Some(fx) = Fx::new().await else { return };
    std::fs::write(fx.wc.join("a.txt"), "changed\n").unwrap();
    std::fs::write(fx.wc.join("b.txt"), "changed\n").unwrap();
    let got = operations::status_targets(&fx.path(), &["a.txt".into(), "dir/c.txt".into(), "gone.txt".into()])
        .await
        .unwrap();
    let names: Vec<_> = got.iter().map(|s| s.path.as_str()).collect();
    assert_eq!(names, ["a.txt"]);
}

fn item(path: &str, code: &str) -> SvnStatus {
    SvnStatus {
        path: path.into(),
        status: code.into(),
        status_code: code.into(),
        prop_status: "none".into(),
        locked: false,
        history: false,
        switched: false,
        changelist: None,
        conflict_files: vec![],
        conflict_kind: None,
        conflict_kinds: vec![],
        size: None,
        kind: Some("file".into()),
        moved_from: None,
        moved_to: None,
    }
}

#[test]
fn merge_overwrites_returned_and_drops_queried_but_missing() {
    let mut table = table_of(&[item("a.txt", "modified"), item("b.txt", "modified"), item("c.txt", "added")]);
    let queried = vec!["a.txt".to_string(), "b.txt".to_string(), "z.txt".to_string()];
    let (upsert, remove) = merge(&mut table, &queried, vec![item("a.txt", "deleted")]);
    assert_eq!(upsert.len(), 1);
    assert_eq!(remove, ["b.txt"]);
    assert_eq!(table["a.txt"].status_code, "deleted");
    assert!(!table.contains_key("b.txt"));
    assert!(table.contains_key("c.txt"), "not asked about, so untouched");
}

#[test]
fn merge_matches_windows_separators() {
    let mut table = table_of(&[item("dir\\x.txt", "modified")]);
    let (_, remove) = merge(&mut table, &["dir/x.txt".to_string()], vec![]);
    assert_eq!(remove, ["dir\\x.txt"]);
}
