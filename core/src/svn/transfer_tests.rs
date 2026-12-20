// Tests of svn::transfer: parsers, tracker mapping, throttling, and end-to-end runs against
// throw-away file:// repositories (skipped when svn is not installed).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::net::NetSession;
use super::operations::{self as ops, CommitProgress};
use super::transfer::*;

fn have(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().is_ok()
}

fn svn(args: &[&str], cwd: &Path) -> String {
    let out = Command::new("svn")
        .arg("--non-interactive")
        .args(args)
        .current_dir(cwd)
        .env("LC_ALL", "en_US.UTF-8")
        .output()
        .unwrap();
    assert!(out.status.success(), "svn {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

struct Fx {
    root: PathBuf,
    url: String,
}

impl Drop for Fx {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Fx {
    fn new() -> Option<Fx> {
        if !have("svn") || !have("svnadmin") {
            eprintln!("skipping: svn / svnadmin not available");
            return None;
        }
        let root = std::env::temp_dir().join(format!(
            "opensvn-xfer-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let repo = root.join("repo");
        assert!(Command::new("svnadmin").arg("create").arg(&repo).output().unwrap().status.success());
        Some(Fx { url: format!("file://{}", repo.to_str().unwrap()), root })
    }

    fn checkout(&self, name: &str) -> String {
        let wc = self.root.join(name);
        svn(&["checkout", &self.url, wc.to_str().unwrap()], &self.root);
        wc.to_str().unwrap().to_string()
    }
}

fn blob(path: &Path, len: usize, seed: u8) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let bytes: Vec<u8> = (0..len).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect();
    std::fs::write(path, bytes).unwrap();
}

fn none() -> NetSession {
    NetSession::none()
}

fn p(phase: &'static str, done: u32, total: u32, line: &str) -> CommitProgress {
    CommitProgress { phase, done, total, line: line.to_string() }
}

fn file(path: &str, action: &'static str, size: Option<u64>) -> PlanFile {
    PlanFile { path: path.into(), action, bin: None, size, dir: false, content: size.is_some() }
}

// ---- throttle ---------------------------------------------------------------------------

#[test]
fn throttle_lets_one_through_per_interval_and_keeps_the_last() {
    let mut t = Throttle::new(Duration::from_millis(50));
    let t0 = Instant::now();
    assert_eq!(t.push(t0, json!(1), false), Some(json!(1)));
    assert_eq!(t.push(t0 + Duration::from_millis(10), json!(2), false), None);
    assert_eq!(t.push(t0 + Duration::from_millis(20), json!(3), false), None);
    // Nothing is due yet, then the held-back newest one is.
    assert_eq!(t.take_due(t0 + Duration::from_millis(30)), None);
    assert_eq!(t.take_due(t0 + Duration::from_millis(60)), Some(json!(3)));
    assert_eq!(t.take_due(t0 + Duration::from_millis(200)), None);
    // A forced event goes out inside the interval and drops what was held.
    assert_eq!(t.push(t0 + Duration::from_millis(70), json!(4), false), None);
    assert_eq!(t.push(t0 + Duration::from_millis(71), json!(5), true), Some(json!(5)));
    assert_eq!(t.take_pending(), None);
    assert_eq!(t.push(t0 + Duration::from_millis(72), json!(6), false), None);
    assert_eq!(t.take_pending(), Some(json!(6)));
}

#[tokio::test]
async fn sink_sends_few_events_and_never_loses_the_last() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut rx) = crate::rpc::Ctx::for_test(dir.path().to_path_buf());
    let sink = Sink::new(&ctx);
    for i in 0..5000u32 {
        sink.send(json!({ "op": "commit", "kind": "progress", "phase": "prepare", "files_done": i }));
    }
    sink.finish(Some(json!({ "op": "commit", "kind": "progress", "phase": "done", "files_done": 5000 })));
    let mut events: Vec<Value> = Vec::new();
    while let Ok(line) = rx.try_recv() {
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["event"], "svn-transfer");
        events.push(v["payload"].clone());
    }
    assert!(events.len() < 100, "{} events", events.len());
    assert_eq!(events.first().unwrap()["files_done"], 0);
    assert_eq!(events.last().unwrap()["phase"], "done");
    // Without a final event the held-back one is sent.
    let sink = Sink::new(&ctx);
    for i in 0..10u32 {
        sink.send(json!({ "phase": "prepare", "files_done": i }));
    }
    sink.finish(None);
    let mut last = Value::Null;
    while let Ok(line) = rx.try_recv() {
        last = serde_json::from_str::<Value>(&line).unwrap()["payload"].clone();
    }
    assert_eq!(last["files_done"], 9);
}

#[tokio::test]
async fn sink_timer_sends_a_held_back_event_while_svn_is_quiet() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut rx) = crate::rpc::Ctx::for_test(dir.path().to_path_buf());
    let sink = Sink::new(&ctx);
    sink.send(json!({ "phase": "transmit", "files_done": 1 }));
    sink.send(json!({ "phase": "transmit", "files_done": 2 }));
    tokio::time::sleep(Duration::from_millis(250)).await;
    let mut seen = Vec::new();
    while let Ok(line) = rx.try_recv() {
        seen.push(serde_json::from_str::<Value>(&line).unwrap()["payload"]["files_done"].as_u64().unwrap());
    }
    assert_eq!(seen, vec![1, 2]);
    sink.finish(None);
}

// ---- parsers ----------------------------------------------------------------------------

#[test]
fn parses_against_revision_and_diff_summary() {
    let xml = "<status><target path=\".\"><against revision=\"42\"/></target></status>";
    assert_eq!(parse_against_revision(xml), Some(42));
    assert_eq!(parse_against_revision("<status/>"), None);

    let diff = r#"<diff><paths>
<path kind="file" item="modified" props="none">a.txt</path>
<path item="modified" props="modified" kind="file">d/c.txt</path>
<path item="none" props="modified" kind="file">d/props.txt</path>
<path item="none" props="modified" kind="dir">d</path>
<path props="none" kind="dir" item="added">e</path>
<path kind="file" item="added" props="none">e/图 1.png</path>
<path kind="file" item="deleted" props="none">b.dat</path>
<path item="none" props="modified" kind="dir">.</path>
</paths></diff>"#;
    let files = parse_diff_summary(diff).unwrap();
    let got: Vec<(&str, &str, bool, bool)> = files.iter().map(|f| (f.path.as_str(), f.action, f.dir, f.content)).collect();
    assert_eq!(
        got,
        vec![
            ("a.txt", "modify", false, true),
            ("d/c.txt", "modify", false, true),
            ("d/props.txt", "modify", false, false),
            ("d", "modify", true, false),
            ("e", "add", true, false),
            ("e/图 1.png", "add", false, true),
            ("b.dat", "delete", false, false),
        ]
    );
}

#[test]
fn parses_list_sizes_for_files_and_folders() {
    let xml = r#"<lists>
<list path="file:///r/a.txt"><entry kind="file"><name>a.txt</name><size>8</size></entry></list>
<list path="file:///r/e"><entry kind="file"><name>q.txt</name><size>2</size></entry></list>
<list path="file:///r/empty"></list>
<list path="file:///r/%E5%9B%BE.png"><entry kind="file"><name>图.png</name><size>99</size></entry></list>
</lists>"#;
    assert_eq!(
        parse_list_sizes(xml).unwrap(),
        vec![Listed::File(8), Listed::Dir, Listed::Dir, Listed::File(99)]
    );
}

#[test]
fn status_line_actions() {
    assert_eq!(line_action("U    a.txt"), "U");
    assert_eq!(line_action("A    dir"), "A");
    assert_eq!(line_action("D    gone"), "D");
    assert_eq!(line_action("G    merged"), "G");
    assert_eq!(line_action("C    c.txt"), "C");
    assert_eq!(line_action(" C   props"), "C");
    assert_eq!(line_action(" U   props"), "U");
    assert_eq!(line_action("E    existed"), "E");
    assert_eq!(line_action("R    replaced"), "R");
    assert_eq!(line_action("   C tree.txt"), "tree-conflict");
}

// ---- trackers ---------------------------------------------------------------------------

#[test]
fn commit_transfer_maps_dots_to_files_in_report_order_and_counts_bytes() {
    let mut props_only = file("d/c.txt", "modify", None);
    props_only.content = false;
    let mut dir = file("e", "add", None);
    dir.dir = true;
    let plan = vec![
        file("a.txt", "modify", Some(10)),
        props_only,
        file("big.bin", "modify", Some(1000)),
        dir,
        file("e/q.txt", "add", Some(5)),
        file("b.dat", "delete", None),
    ];
    let mut t = CommitTransfer::new(Some(plan.clone()), |_| false);
    let ev = t.on_progress(&p("prepare", 1, 6, "a.txt"));
    assert_eq!((ev["phase"].as_str(), ev["index"].as_u64(), ev["path"].as_str()), (Some("prepare"), Some(0), Some("a.txt")));
    assert_eq!(ev["bytes_total"], 1015);
    for (i, f) in ["d/c.txt", "big.bin", "e", "e/q.txt", "b.dat"].iter().enumerate() {
        t.on_progress(&p("prepare", i as u32 + 2, 6, f));
    }
    // 3 files send content (a.txt, big.bin, e/q.txt): the properties-only file gets no dot.
    let ev = t.on_progress(&p("transmit", 0, 3, ""));
    assert_eq!((ev["path"].as_str(), ev["bytes_done"].as_u64(), ev["files_total"].as_u64()), (Some("a.txt"), Some(0), Some(3)));
    let ev = t.on_progress(&p("transmit", 1, 3, ""));
    assert_eq!((ev["path"].as_str(), ev["bytes_done"].as_u64(), ev["index"].as_u64()), (Some("big.bin"), Some(10), Some(2)));
    let ev = t.on_progress(&p("transmit", 2, 3, ""));
    assert_eq!((ev["path"].as_str(), ev["bytes_done"].as_u64()), (Some("e/q.txt"), Some(1010)));
    let ev = t.on_progress(&p("transmit", 3, 3, ""));
    assert_eq!((ev["path"].as_str(), ev["bytes_done"].as_u64()), (Some(""), Some(1015)));
    let ev = t.on_progress(&p("finalize", 0, 0, ""));
    assert_eq!((ev["phase"].as_str(), ev["bytes_done"].as_u64()), (Some("finalize"), Some(1015)));
    let ev = t.done(7);
    assert_eq!((ev["phase"].as_str(), ev["revision"].as_u64(), ev["bytes_done"].as_u64()), (Some("done"), Some(7), Some(1015)));
}

#[test]
fn commit_transfer_without_a_plan_reports_counts_only() {
    let mut t = CommitTransfer::new(None, |p| p.ends_with(".txt"));
    let ev = t.on_progress(&p("prepare", 1, 2, "a.txt"));
    assert!(ev["bytes_total"].is_null() && ev["bytes_done"].is_null() && ev["index"].is_null());
    let ev = t.on_progress(&p("transmit", 0, 1, ""));
    assert_eq!(ev["path"], "a.txt");
    assert!(ev["bytes_done"].is_null());
}

#[test]
fn update_transfer_counts_lines_and_bytes() {
    let plan = UpdatePlan {
        files: vec![file("a.txt", "modify", Some(100)), file("gone.txt", "delete", None), file("n.bin", "add", Some(900))],
        bytes_total: Some(1000),
        target_revision: Some(5),
    };
    let mut t = UpdateTransfer::new("update", Some(plan));
    assert!(t.on_line("Updating '.':").is_none());
    let ev = t.on_line("U    a.txt").unwrap();
    assert_eq!((ev["action"].as_str(), ev["files_done"].as_u64(), ev["bytes_done"].as_u64()), (Some("U"), Some(1), Some(100)));
    let ev = t.on_line("D    gone.txt").unwrap();
    assert_eq!(ev["bytes_done"], 100);
    // More lines than the plan listed: the total grows with them.
    t.on_line("A    n.bin").unwrap();
    let ev = t.on_line("A    surprise.txt").unwrap();
    assert_eq!((ev["files_done"].as_u64(), ev["files_total"].as_u64(), ev["bytes_done"].as_u64()), (Some(4), Some(4), Some(1000)));
    let done = t.done(5, &["x.txt".to_string()]);
    assert_eq!((done["phase"].as_str(), done["revision"].as_u64(), done["bytes_done"].as_u64()), (Some("done"), Some(5), Some(1000)));
    assert_eq!(done["conflicts"], json!(["x.txt"]));

    let mut c = UpdateTransfer::new("checkout", None);
    let ev = c.on_line("A    trunk").unwrap();
    assert!(ev["files_total"].is_null() && ev["bytes_done"].is_null());
    assert_eq!(ev["op"], "checkout");
    assert_eq!(c.done(3, &[])["files_done"], 1);
}

// ---- svn end to end ---------------------------------------------------------------------

#[tokio::test]
async fn commit_transmit_order_matches_the_prepare_order_of_svn_1_14() {
    let Some(fx) = Fx::new() else { return };
    let a = fx.checkout("a");
    let wc = Path::new(&a);
    // Seed a few files so the next commit mixes modify / add / delete / props-only.
    blob(&wc.join("docs/guide.md"), 3_000, 1);
    blob(&wc.join("docs/props.txt"), 40, 2);
    blob(&wc.join("old.dat"), 500, 3);
    blob(&wc.join("src/main.c"), 12_000, 4);
    svn(&["add", "docs", "old.dat", "src"], wc);
    svn(&["commit", "-m", "seed"], wc);
    svn(&["update"], wc);

    blob(&wc.join("src/main.c"), 70_000, 5);
    blob(&wc.join("docs/guide.md"), 3_500, 6);
    svn(&["propset", "svn:eol-style", "native", "docs/props.txt"], wc);
    svn(&["rm", "old.dat"], wc);
    blob(&wc.join("assets/logo.png"), 250_000, 7);
    blob(&wc.join("assets/b.txt"), 1, 8);
    blob(&wc.join("z-last.bin"), 33_333, 9);
    svn(&["add", "assets", "z-last.bin"], wc);
    let files: Vec<String> = ["assets", "assets/b.txt", "assets/logo.png", "docs/guide.md", "docs/props.txt", "old.dat", "src/main.c", "z-last.bin"]
        .iter()
        .map(|s| s.to_string())
        .collect();

    let plan = commit_plan(&a, &files, None).await.expect("plan");
    let by = |p: &str| plan.iter().find(|f| f.path == p).unwrap_or_else(|| panic!("{p} not in plan: {plan:?}"));
    assert_eq!(plan.len(), 8);
    assert_eq!((by("assets").dir, by("assets").size), (true, None));
    assert_eq!((by("assets/logo.png").action, by("assets/logo.png").size), ("add", Some(250_000)));
    assert_eq!(by("assets/logo.png").bin, Some(true));
    assert_eq!((by("docs/guide.md").action, by("docs/guide.md").size), ("modify", Some(3_500)));
    assert_eq!((by("docs/props.txt").content, by("docs/props.txt").size), (false, None));
    assert_eq!((by("old.dat").action, by("old.dat").size), ("delete", None));
    let total: u64 = plan.iter().filter_map(|f| f.size).sum();
    assert_eq!(total, 250_000 + 1 + 3_500 + 70_000 + 33_333);
    assert_eq!(commit_plan_event(&plan)["bytes_total"], total);

    let root = PathBuf::from(&a);
    let mut tracker = CommitTransfer::new(Some(plan.clone()), move |p| root.join(p).is_file());
    let mut events: Vec<Value> = Vec::new();
    let result = ops::commit_with(&a, &files, "mixed", None, &none(), |prog| events.push(tracker.on_progress(&prog)))
        .await
        .unwrap();
    events.push(tracker.done(result.revision));

    // The order of the files that svn said it would send...
    let sending: Vec<String> = events
        .iter()
        .filter(|e| e["phase"] == "prepare")
        .map(|e| e["path"].as_str().unwrap().to_string())
        .filter(|p| plan.iter().any(|f| &f.path == p && f.content))
        .collect();
    assert_eq!(sending, vec!["assets/b.txt", "assets/logo.png", "docs/guide.md", "src/main.c", "z-last.bin"]);
    // ...is the order the dots came in: the path shown at dot k is the (k+1)-th of them.
    let transmit: Vec<&Value> = events.iter().filter(|e| e["phase"] == "transmit").collect();
    assert!(!transmit.is_empty());
    let mut last_done = 0;
    for e in &transmit {
        let done = e["files_done"].as_u64().unwrap() as usize;
        assert!(done >= last_done);
        last_done = done;
        assert_eq!(e["path"].as_str().unwrap(), sending.get(done).map(String::as_str).unwrap_or(""));
        let expected: u64 = sending.iter().take(done).map(|p| plan.iter().find(|f| &f.path == p).unwrap().size.unwrap()).sum();
        assert_eq!(e["bytes_done"].as_u64().unwrap(), expected, "at {done}");
    }
    let fin = events.last().unwrap();
    assert_eq!((fin["phase"].as_str(), fin["revision"].as_u64()), (Some("done"), Some(result.revision)));
    assert_eq!(fin["bytes_done"].as_u64(), Some(total));
    assert_eq!(fin["files_done"], 5);
    assert_eq!(events.iter().filter(|e| e["phase"] == "finalize").count(), 1);
    // Phases come in order.
    let order: Vec<&str> = events.iter().map(|e| e["phase"].as_str().unwrap()).collect();
    let rank = |p: &str| ["prepare", "transmit", "finalize", "done"].iter().position(|x| *x == p).unwrap();
    assert!(order.windows(2).all(|w| rank(w[0]) <= rank(w[1])), "{order:?}");
}

#[tokio::test]
async fn update_plan_and_progress_match_what_svn_brings() {
    let Some(fx) = Fx::new() else { return };
    let a = fx.checkout("a");
    let b = fx.checkout("b");
    let (wa, wb) = (Path::new(&a), Path::new(&b));
    for (i, size) in [100usize, 2_000, 30_000, 400, 5_000, 60].iter().enumerate() {
        blob(&wa.join(format!("src/f{i}.dat")), *size, i as u8);
    }
    svn(&["add", "src"], wa);
    svn(&["commit", "-m", "seed"], wa);
    svn(&["update"], wb);
    // Revision 2: five files change in different ways.
    blob(&wa.join("src/f0.dat"), 111, 50);
    blob(&wa.join("src/f2.dat"), 31_000, 51);
    svn(&["rm", "src/f3.dat"], wa);
    blob(&wa.join("new/图片 1.png"), 7_777, 52);
    blob(&wa.join("new/readme.txt"), 77, 53);
    svn(&["add", "new"], wa);
    svn(&["propset", "svn:eol-style", "native", "src/f5.dat"], wa);
    svn(&["commit", "-m", "five files"], wa);
    // Revision 3: another change, to test an update to an older revision.
    blob(&wa.join("src/f1.dat"), 999, 54);
    svn(&["commit", "-m", "later"], wa);

    // Newest: from `status -u`.
    let plan = update_plan(&b, None, &none()).await.expect("plan");
    assert_eq!(plan.target_revision, Some(3));
    let by = |p: &str| plan.files.iter().find(|f| f.path == p).unwrap_or_else(|| panic!("{p}: {:?}", plan.files));
    assert_eq!((by("src/f0.dat").action, by("src/f0.dat").size), ("modify", Some(111)));
    assert_eq!((by("src/f2.dat").action, by("src/f2.dat").size), ("modify", Some(31_000)));
    assert_eq!((by("src/f1.dat").action, by("src/f1.dat").size), ("modify", Some(999)));
    assert_eq!((by("src/f3.dat").action, by("src/f3.dat").size), ("delete", None));
    assert_eq!((by("new/图片 1.png").action, by("new/图片 1.png").size), ("add", Some(7_777)));
    assert_eq!((by("new").dir, by("new").size), (true, None));
    assert_eq!(by("src/f5.dat").size, None);
    assert_eq!(plan.bytes_total, Some(111 + 31_000 + 999 + 7_777 + 77));
    assert_eq!(update_plan_event(&plan)["target_revision"], 3);

    // To revision 2 only: from `diff --summarize`, f1 is not in it.
    let to2 = update_plan(&b, Some(2), &none()).await.expect("plan r2");
    assert_eq!(to2.target_revision, Some(2));
    assert!(to2.files.iter().all(|f| f.path != "src/f1.dat"));
    // `diff --summarize` cannot tell a property-only change (src/f5.dat, 60 bytes) from a content
    // change, so a revision update may overstate the bytes by such files.
    assert_eq!(to2.bytes_total, Some(111 + 31_000 + 7_777 + 77 + 60));

    // Too little time: the list of files comes without sizes (or not at all), never an error.
    let rushed = update_plan_within(&b, None, &none(), Duration::from_millis(0)).await;
    assert!(rushed.is_none_or(|p| p.bytes_total.is_none()));

    // The update itself, line by line.
    let mut tracker = UpdateTransfer::new("update", Some(plan.clone()));
    let mut events: Vec<Value> = Vec::new();
    let result = ops::update(&b, None, &none(), None, |line| events.extend(tracker.on_line(line))).await.unwrap();
    assert_eq!(result.revision, 3);
    let fetched: Vec<&str> = events.iter().map(|e| e["path"].as_str().unwrap()).collect();
    for f in plan.files.iter().filter(|f| f.path != "src/f5.dat") {
        assert!(fetched.contains(&f.path.as_str()), "{} missing in {fetched:?}", f.path);
    }
    let done = tracker.done(result.revision, &result.conflicts);
    assert_eq!(done["bytes_done"], plan.bytes_total.unwrap());
    assert_eq!(done["files_done"].as_u64().unwrap() as usize, events.len());
    // bytes never go down and never pass the total.
    let bytes: Vec<u64> = events.iter().map(|e| e["bytes_done"].as_u64().unwrap()).collect();
    assert!(bytes.windows(2).all(|w| w[0] <= w[1]) && *bytes.last().unwrap() <= plan.bytes_total.unwrap());
}
